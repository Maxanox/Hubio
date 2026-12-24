//! État du cœur et traitement des requêtes, sans aucune entrée-sortie réseau
//! (le transport est dans [`crate::server`]).
//!
//! Le traitement d'une requête se fait en trois temps, pour que le verrou du
//! cœur ne soit jamais tenu pendant une entrée-sortie longue (outil, appel de
//! modèle, attente) :
//! 1. [`Core::begin`], sous verrou : décider, réserver, journaliser ;
//! 2. hors verrou, le serveur exécute ce que [`Step`] lui demande ;
//! 3. sous verrou, `Core::finish_*` conclut (résultat, règlement, journal).
//!
//! Aujourd'hui seules l'attente longue ([`Step::Wait`]) et les réponses
//! immédiates ([`Step::Reply`]) existent. `RunTool` et `RunModel` arrivent
//! avec le courtier et `hubio-modeld` (voir `docs/architecture-harness.md`,
//! section 2.5).
//!
//! L'appelant est un [`Peer`], établi par le serveur à partir de la socket
//! (voir [`crate::identity`]). Une méthode de l'utilisateur appelée par un
//! agent est refusée, et inversement ; un agent qui se dit un autre
//! composant est refusé. En mode développement ([`Peer::Declared`]), le
//! cœur croit le champ `component` des requêtes.
//!
//! **Tout changement d'état passe par un événement** ([`Core::emit`]) : il
//! est d'abord écrit au journal de la tâche ([`crate::journal`]), puis
//! appliqué ([`Core::apply`]). Au démarrage, rejouer les journaux avec la même
//! fonction redonne exactement le même état. L'état d'une tâche vivante
//! (`running` ou `suspended`) se déduit : en pause si l'utilisateur l'a mise
//! en pause, sinon suspendue tant qu'une demande attend l'utilisateur, sinon
//! en cours.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use hubio_manifest::{Capability, ComponentId, Manifest};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::audit::AuditLog;
use crate::broker::{Broker, ToolTicket};
use crate::budget::{self, Budget, Dimension, ONE_ACTION};
use crate::identity::Peer;
use crate::journal::{self, Journal, TaskEvent, blob_ref};
use crate::labels::{self, LabelRules};
use crate::models::{ModelTicket, Models};
use crate::policy::{Decision, Policy, Verdict};
use crate::protocol::{
    Audience, HubId, Labels, Outcome, Request, RequestId, RequestState, Resolution, Response, Seq,
    TaskId,
};

/// The audit fields that hold what people and agents wrote.
const AUDIT_TEXTS: [&str; 12] = [
    "description",
    "summary",
    "reason",
    "detail",
    "details",
    "text",
    "content",
    "question",
    "answer",
    "note",
    "message",
    "headline",
];

/// Attente longue la plus longue acceptée (au-delà, le client rappelle).
pub const MAX_WAIT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskState {
    Running,
    /// Attend l'utilisateur ; la raison est dans [`Task::suspended`].
    Suspended,
    Cancelled,
    Done,
    Failed,
}

/// Longest title of a thread, in characters.
pub const TITLE_CHARS: usize = 60;
/// Longest outcome line of a thread, in characters.
pub const OUTCOME_CHARS: usize = 160;
/// Words kept when a title is cut from the description.
const TITLE_WORDS: usize = 6;

/// The first line of a text that says something, without Markdown marks
/// (headings, list bullets, emphasis), on one line and at most `max`
/// characters (an ellipsis marks a cut).
pub fn one_line(text: &str, max: usize) -> String {
    let line = text
        .lines()
        .map(|l| {
            l.trim()
                .trim_start_matches(['#', '>', '-', '*', '+', ' '])
                .replace("**", "")
                .replace("__", "")
                .replace('`', "")
        })
        .find(|l| l.chars().any(char::is_alphanumeric))
        .unwrap_or_default();
    let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= max {
        return line;
    }
    let cut: String = line.chars().take(max.saturating_sub(1)).collect();
    let cut = match cut.rfind(' ') {
        Some(i) if i > max / 2 => cut[..i].to_owned(),
        _ => cut,
    };
    format!("{}…", cut.trim_end_matches([',', ';', ':', ' ']))
}

/// The line that says how a task ended: the first line of its summary
/// that is not a heading (a summary often opens with « ## Done »), or the
/// heading when nothing follows it.
pub fn outcome_line(summary: &str) -> String {
    let body: String = summary
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n");
    let line = one_line(&body, OUTCOME_CHARS);
    if line.is_empty() {
        one_line(summary, OUTCOME_CHARS)
    } else {
        line
    }
}

/// A short title cut from a request, when the orchestrator gave none (older
/// threads, direct requests): its first clause, at most a few words.
pub fn short_title(description: &str) -> String {
    let line = one_line(description, usize::MAX);
    // The first clause: up to a sentence end, a colon or an opening bracket.
    let end = line
        .char_indices()
        .find(|&(i, c)| {
            (c == '(' && i > 0)
                || (matches!(c, '.' | '!' | '?' | ':' | ';')
                    && line[i + c.len_utf8()..].starts_with(' '))
        })
        .map_or(line.len(), |(i, _)| i);
    let clause = line[..end].trim().trim_end_matches(['.', ',', ' ']);
    if clause.is_empty() {
        return one_line(description, TITLE_CHARS);
    }
    let words: Vec<&str> = clause.split_whitespace().collect();
    if words.len() <= TITLE_WORDS {
        return one_line(clause, TITLE_CHARS);
    }
    // Do not end on a small linking word (« pour », « and », « de »…).
    let mut n = TITLE_WORDS;
    while n > 3 && words[n - 1].chars().count() <= 3 {
        n -= 1;
    }
    one_line(&format!("{}…", words[..n].join(" ")), TITLE_CHARS)
}

impl Task {
    /// L'heure du dernier événement de la tâche.
    pub(crate) fn last_ts_ms(&self) -> u64 {
        self.last_ts
    }
}

impl TaskState {
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Cancelled | Self::Done | Self::Failed)
    }
}

/// Pourquoi une tâche attend. D'autres raisons viendront avec la boucle
/// (question à l'utilisateur, plan à approuver).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SuspendReason {
    /// Une demande attend la réponse de l'utilisateur.
    Approval,
    /// L'utilisateur a mis la tâche en pause.
    Paused,
    /// Une limite du budget est atteinte ; `extend_budget` la relance.
    Budget,
}

#[derive(Debug, Clone, Serialize)]
pub struct Task {
    pub id: TaskId,
    /// Vide si le bloc qui la contenait a dépassé la durée de conservation.
    pub description: String,
    /// A short title for thread lists (3 to 6 words): written by the
    /// orchestrator in `task_delegate`, otherwise cut from the description.
    /// The full request stays in `description`.
    pub title: String,
    /// One line on how the task ended: the start of its summary, or why it
    /// failed. Shown under the title in thread lists.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outcome: Option<String>,
    /// What the system adds under its report: work it took back
    /// ([`Core::retracted_note`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taken_back: Option<String>,
    /// The journal event that marked the thread as seen by the user
    /// (`mark_thread_seen`): anything newer in the thread is unread.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seen: Option<Seq>,
    /// Ancienne forme, gardée une version : `limits.actions`.
    pub budget: u32,
    /// Ancienne forme, gardée une version : actions consommées ou réservées.
    pub used: u32,
    /// Limites, par dimension (0 = pas de limite).
    pub limits: Budget,
    /// Consommé et réglé.
    pub spent: Budget,
    /// Promis à des opérations pas encore réglées.
    pub reserved: Budget,
    /// Les adresses que `web_search` et `web_read` ont rendues à cette
    /// tâche. Une tâche non fiable lit sans demander une adresse de cette
    /// liste ; une autre (écrite par l'agent, peut-être sous la dictée
    /// d'une page) pourrait emporter des données : elle demande. En
    /// mémoire seulement : après un redémarrage, l'agent redemande.
    #[serde(skip)]
    pub web_links: std::collections::BTreeSet<String>,
    /// The docs and tables this task made, with the fingerprint of what it
    /// last wrote: reading them back teaches it nothing, so they don't make
    /// it private as long as nobody else changed them. In memory only.
    #[serde(skip)]
    pub own_files: std::collections::BTreeMap<String, String>,
    /// La dimension épuisée, quand la tâche est suspendue faute de budget.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exhausted: Option<Dimension>,
    pub state: TaskState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suspended: Option<SuspendReason>,
    /// L'agent à qui la tâche est confiée, s'il y en a un.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<ComponentId>,
    /// La tâche de l'orchestrateur qui a lancé celle-ci (`task_delegate`) :
    /// c'est alors un « thread ».
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<TaskId>,
    /// Le hub où la tâche travaille (voir [`crate::hubs`]). Ses
    /// threads en héritent à leur création.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hub: Option<HubId>,
    /// La conversation de Hubio où cette demande figure (décision 47) : le
    /// hub où elle a été faite, ou aucun (Hubio Omniscient). Fixée à la
    /// création : ranger la tâche dans un autre hub, ou supprimer son hub,
    /// ne la fait pas changer de conversation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation: Option<HubId>,
    /// Les accords de ce hub qui valent pour l'agent de la tâche,
    /// recopiés par [`Core::sync_hub_grants`].
    #[serde(skip)]
    pub(crate) hub_grants: Vec<Capability>,
    /// Dernier événement du journal de cette tâche.
    pub last: Seq,
    #[serde(skip)]
    pub(crate) paused: bool,
    /// Heure du dernier événement, pour compter la durée en état `running`.
    /// Also shown as the thread's age in lists (`updated_ms`).
    #[serde(rename = "updated_ms")]
    pub(crate) last_ts: u64,
    /// Autorisations « pour cette tâche » données par l'utilisateur.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub grants: Vec<Capability>,
    /// Étiquettes de ce que la tâche a touché. Elles ne font que s'ajouter ;
    /// seul l'utilisateur en lève une (`relabel_task`).
    pub labels: Labels,
    /// Le premier chemin non fiable que la tâche a touché, pour l'expliquer
    /// dans les demandes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub untrusted_from: Option<String>,
    /// Le lieu des appels de modèle de la tâche, fixé au premier appel ; il
    /// ne change que du nuage vers le local.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_location: Option<hubio_protocol::model::Location>,
    /// L'utilisateur a dit si cette tâche privée peut aller dans le nuage
    /// faute de modèle local (carte « Send to … ? », [`CLOUD_PRIVATE`]) :
    /// `Some(true)` l'y laisse aller, `Some(false)` ne redemande plus.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cloud_consent: Option<bool>,
    /// L'accord couvrait-il aussi du contenu non fiable (déjà lu quand
    /// l'utilisateur a dit oui) ? Sinon, en lire après redemande.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub cloud_consent_untrusted: bool,
    /// The hubs this task created, as the user asked: it may put its threads
    /// there without asking again. Forgotten by a restart: it asks, then.
    #[serde(skip)]
    pub made_hubs: Vec<HubId>,
    /// Les outils de la tâche, figés au premier `list_tools` ou `call_tool`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<String>>,
    /// Le plan approuvé en vigueur, s'il y en a un.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan: Option<ApprovedPlan>,
    /// La liste de tâches publiée par l'agent (`todo_write`) : celle qu'il a
    /// écrite en dernier.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub todo: Vec<hubio_protocol::model::TodoItem>,
    /// Every list this reply wrote to, as it left them (see
    /// [`crate::todo_lists`]), the last written at the end.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub todo_lists: Vec<hubio_protocol::model::TodoList>,
    /// The list each `todo_write` call wrote to: a call replayed after a
    /// restart finds its list again instead of starting another.
    #[serde(skip)]
    pub(crate) todo_ops: std::collections::BTreeMap<String, String>,
    /// Les questions posées à l'utilisateur (`ask_user`) et leurs réponses.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub questions: Vec<hubio_protocol::model::Question>,
    /// Une tâche de réveil : créée par le cœur parce que des threads de
    /// l'orchestrateur ont changé d'état (voir [`Core::wake_parent`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wake: Option<hubio_protocol::model::Wake>,
    /// Réveillé, l'orchestrateur a choisi de ne rien dire (`reply_skip`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub silent: bool,
    /// Une suite de thread : le thread (la tâche de départ) que cette
    /// tâche continue avec un nouveau message (voir [`crate::threads`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub follows: Option<TaskId>,
    /// Qui a écrit le message d'une suite de thread.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub written_by: Option<Writer>,
    /// L'agent a renvoyé le message à l'orchestrateur (`thread_redirect`) :
    /// la ligne qu'il a donnée à l'utilisateur.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub redirected: Option<String>,
    /// Le thread où l'orchestrateur a confié ce message renvoyé.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub routed_to: Option<TaskId>,
    /// Pour une tâche lancée par l'orchestrateur après un renvoi : la suite
    /// de thread d'où vient le message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forwarded_from: Option<TaskId>,
    /// Pour une suite écrite par l'orchestrateur : la tâche de l'orchestrateur
    /// qui l'a écrite. Un réveil compte sa profondeur depuis elle.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub via: Option<TaskId>,
    /// Une tâche que le cœur lance de lui-même pour un travail du système,
    /// pas un thread : `home` (Hubio arrange le Home, voir [`crate::home`]).
    /// L'interface ne la montre pas comme un thread.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub purpose: Option<String>,
    /// A routine of the agenda sent this request: its title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub routine: Option<String>,
    /// The connected agent that wrote this routine's request.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub routine_by: Option<ComponentId>,
    /// A message Hubio sent from its conversation in another hub
    /// (`hub_message`, see [`crate::hub_messages`]): the user approved it but
    /// did not type it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<crate::hub_messages::HubMessage>,
}

/// Qui a écrit dans un thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Writer {
    User,
    Orchestrator,
}

/// Un plan approuvé par l'utilisateur : chaque étape couvre un seul appel,
/// à l'identique, une seule fois.
#[derive(Debug, Clone, Serialize)]
pub struct ApprovedPlan {
    pub summary: String,
    pub steps: Vec<hubio_tools::plan::PlanStep>,
    /// Étapes déjà faites (ou décidées).
    pub used: Vec<bool>,
    /// Approuvé avant que la tâche ne lise du contenu non fiable (règle 5 :
    /// le contenu lu ensuite n'a pas pu dicter ces actions).
    pub before_untrusted: bool,
}

impl ApprovedPlan {
    /// L'étape libre qui couvre exactement cet appel.
    pub fn step_for(&self, tool: &str, arguments: &Value) -> Option<usize> {
        (0..self.steps.len()).find(|&i| {
            !self.used[i] && self.steps[i].tool == tool && &self.steps[i].arguments == arguments
        })
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct PendingRequest {
    pub request: RequestId,
    pub task: TaskId,
    pub component: ComponentId,
    /// La capability qui demande l'accord de l'utilisateur (la première,
    /// pour un outil qui en exige plusieurs).
    pub capability: Capability,
    pub reason: String,
    /// Pour un appel d'outil : l'outil, ses arguments et toutes les
    /// capabilities qu'il exige.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arguments: Option<Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub capabilities: Vec<Capability>,
    /// Les étiquettes de la tâche au moment de la demande, et le chemin non
    /// fiable qui les explique, pour les montrer à l'utilisateur.
    pub labels: Labels,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub untrusted_from: Option<String>,
}

/// Pas (appels au modèle) d'une tâche de réveil : Hubio y dit une phrase,
/// ou confie un message, rien de plus. Bornée aussi par Settings › Limits.
pub const WAKE_STEPS: u32 = 5;

/// La capability de la carte « Send to … ? » : une tâche privée, sans modèle
/// local pour la servir, ne va dans le nuage qu'avec cet accord de
/// l'utilisateur, pour elle seule. Aucun agent ne la déclare : seul le cœur
/// la demande.
pub const CLOUD_PRIVATE: &str = "model:cloud:private";
/// Profondeur au plus d'une chaîne de réveils.
pub const MAX_WAKE_DEPTH: u32 = 2;

/// What a wake task starts from ([`Core::start_wake`]).
pub(crate) struct WakeTask {
    pub orchestrator: ComponentId,
    pub description: String,
    pub hub: Option<HubId>,
    pub conversation: Option<HubId>,
    pub wake: hubio_protocol::model::Wake,
    pub labels: Labels,
    pub untrusted_from: Option<String>,
    /// The task the user let go to the cloud, and whether that covered
    /// untrusted content.
    pub consent: Option<(TaskId, bool)>,
    /// The files behind what it is told, when the user let the cloud read
    /// them all ([`Core::cloud_agreed`]).
    pub agreed: Option<crate::models::CloudAgreed>,
}

/// Qui voit quels événements.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Visibility {
    /// L'utilisateur : toutes les tâches.
    All,
    /// Un agent : les tâches qui lui sont confiées.
    Agent(ComponentId),
}

/// Ce qu'attend une attente longue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WaitFor {
    /// `wait_events` : les événements bruts des tâches visibles.
    Events { visible: Visibility, after: Seq },
    /// `task_stream` : le fil d'une tâche.
    Stream {
        task: TaskId,
        after: Seq,
        limit: usize,
    },
    /// `wait_changes`: anything new in the journal, or in a reply being
    /// written.
    Changes { after: Seq, live: u64 },
    /// `connector_wait`: the user's answer to what holds a call.
    Call { task: TaskId, op: String },
    /// `connector_wait`: the end of a thread, or the answer to a message,
    /// that a connected agent started.
    HandedOver { task: TaskId },
}

/// Ce que le serveur doit faire après [`Core::begin`].
#[derive(Debug)]
pub enum Step {
    /// La requête est réglée : renvoyer cette réponse.
    Reply(Response),
    /// Attente longue : relâcher le verrou, attendre un changement (ou
    /// `deadline`), puis rappeler [`Core::poll_wait`].
    Wait { wait: WaitFor, deadline: Instant },
    /// Outil autorisé : l'exécuter hors verrou ([`ToolTicket::run`]), puis
    /// conclure avec [`Core::finish_tool`].
    RunTool(ToolTicket),
    /// Appel de modèle autorisé : l'envoyer à `hubio-modeld` hors verrou
    /// ([`ModelTicket::run`]), puis conclure avec [`Core::finish_model`].
    RunModel(ModelTicket),
    /// Réglage du fournisseur dans le nuage : le demander à `hubio-modeld`
    /// hors verrou ([`SettingsTicket::run`]), puis conclure avec
    /// [`Core::finish_settings`].
    RunSettings(crate::settings::SettingsTicket),
    /// Store : actualiser le catalogue ou télécharger un paquet par
    /// `hubio-stored`, hors verrou ([`crate::store::StoreTicket::run`]), puis
    /// conclure avec [`Core::finish_store`].
    RunStore(crate::store::StoreTicket),
    /// System updates: ask `hubio-updaterd` off-lock
    /// ([`crate::updates::UpdateTicket::run`]). Nothing to conclude.
    RunUpdate(crate::updates::UpdateTicket),
    /// Work on the disk that may be long (a large file, a copy): do it
    /// without the lock, then conclude with what it gives back.
    Work(Work),
}

/// See [`Step::Work`].
pub struct Work(Box<dyn FnOnce() -> Conclusion + Send>);

impl Work {
    pub(crate) fn new(run: impl FnOnce() -> Conclusion + Send + 'static) -> Self {
        Self(Box::new(run))
    }

    pub fn run(self) -> Conclusion {
        (self.0)()
    }
}

impl std::fmt::Debug for Work {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Work")
    }
}

/// What is left to do with the lock once the work is done.
pub type Conclusion = Box<dyn FnOnce(&mut Core) -> Response + Send>;

/// [`Step::Work`] with nothing to conclude: only an answer.
pub(crate) fn work(run: impl FnOnce() -> anyhow::Result<Value> + Send + 'static) -> Step {
    Step::Work(Work::new(move || {
        let answer = run().map_or_else(Response::err, Response::ok);
        Box::new(move |_| answer)
    }))
}

pub struct Core {
    pub(crate) components: BTreeMap<ComponentId, Manifest>,
    /// Le dossier de chaque composant chargé depuis le disque.
    pub(crate) component_dirs: BTreeMap<ComponentId, std::path::PathBuf>,
    /// Le dossier des agents de l'utilisateur (voir `agents.rs`).
    pub(crate) user_agents: Option<std::path::PathBuf>,
    /// Le dossier des apps générées (voir `apps.rs`).
    pub(crate) user_apps: Option<std::path::PathBuf>,
    /// Le dossier des services installés par l'utilisateur (`components.rs`).
    pub(crate) user_services: Option<std::path::PathBuf>,
    /// Les composants désactivés, et le fichier qui les garde.
    pub(crate) disabled: std::collections::BTreeSet<ComponentId>,
    pub(crate) components_state: Option<std::path::PathBuf>,
    /// Les outils de chaque service WASM chargé.
    pub(crate) service_tools: crate::components::ServiceTools,
    /// Le dossier personnel (`--home`), pour installer depuis un dossier.
    pub(crate) home_dir: Option<std::path::PathBuf>,
    /// Comment le shell isolé des agents s'exécute (`--sandbox`).
    pub(crate) sandbox_spec: Option<String>,
    /// Les droits approuvés des apps générées.
    pub(crate) app_grants: crate::apps::AppGrants,
    /// Les données propres des apps (clé-valeur, SQLite) : `appdata.rs`.
    pub(crate) appdata: crate::appdata::AppData,
    /// L'index de recherche des conversations (`index.rs`).
    pub(crate) index: crate::index::SearchIndex,
    /// Combien de temps on garde le texte des conversations.
    pub(crate) history: hubio_protocol::model::History,
    /// Settings › Web search, partagé avec les outils `web_*` (qui le lisent
    /// hors verrou, dans le contexte des outils).
    pub(crate) web: hubio_tools::web::SharedPreferences,
    /// The socket of `hubio-updaterd` (`--updater`).
    pub(crate) updater: Option<std::path::PathBuf>,
    /// The agents that connect from outside (Settings › Connected agents).
    pub(crate) connections: crate::connections::Connections,
    pub(crate) policy: Policy,
    /// Étiquettes des chemins : règles et fichiers écrits par les tâches.
    pub(crate) labels: LabelRules,
    pub(crate) audit: AuditLog,
    pub(crate) journal: Journal,
    pub(crate) tasks: BTreeMap<TaskId, Task>,
    pub(crate) requests: BTreeMap<RequestId, (PendingRequest, RequestState)>,
    /// Les événements de chaque tâche, dans l'ordre.
    pub(crate) events: BTreeMap<TaskId, Vec<TaskEvent>>,
    pub(crate) next_task: TaskId,
    /// Tasks that ended or stopped at a limit since the last look at the
    /// messages between hubs ([`crate::hub_messages`]).
    pub(crate) ended: std::collections::BTreeSet<TaskId>,
    pub(crate) next_request: RequestId,
    pub(crate) seq: Seq,
    /// Demandes dont l'agent a déjà rendu compte (une seule fois chacune).
    pub(crate) reported: std::collections::BTreeSet<RequestId>,
    /// Le courtier : outils, racine des données, opérations connues.
    pub(crate) broker: Broker,
    /// Le moteur des composants WASM, créé au premier composant chargé.
    pub(crate) wasm: Option<hubio_wasm::Runtime>,
    /// Le relais des appels de modèle.
    pub(crate) models: Models,
    pub(crate) store: crate::store::Store,
    /// `<state>/settings.json`, si le cœur a un état sur disque.
    pub(crate) settings_path: Option<std::path::PathBuf>,
    /// Réglages de l'interface (mouvement réduit…), gardés pour elle.
    pub(crate) interface: hubio_protocol::model::InterfacePreferences,
    /// Settings › Appearance.
    pub(crate) appearance: crate::appearance::Kept,
    /// Settings › Shortcuts : les actions changées par l'utilisateur.
    pub(crate) shortcuts: hubio_protocol::shortcuts::ShortcutOverrides,
    /// Les garde-fous des agents (Settings › Limits, décision 31).
    pub(crate) limits: hubio_protocol::model::Limits,
    /// Dépense dans le nuage du jour (jour UTC, millionièmes d'euro).
    pub(crate) cloud_spend: (u64, u64),
    /// Les hubs, et `<state>/hubs.json` qui les garde.
    pub(crate) hubs: crate::hubs::Hubs,
    pub(crate) hubs_path: Option<std::path::PathBuf>,
    /// Ce que l'utilisateur a ouvert dernièrement, et `<state>/recent.json`.
    pub(crate) recent: crate::recent::Recent,
    pub(crate) recent_path: Option<std::path::PathBuf>,
    /// The pages of the hubs' Web tabs, and `<state>/web_pages.json`.
    pub(crate) web_pages: crate::web_pages::WebPages,
    pub(crate) web_pages_path: Option<std::path::PathBuf>,
    /// L'arrangement de la page Home, et `<state>/home.json`.
    pub(crate) home: crate::home::HomeLayout,
    pub(crate) home_path: Option<std::path::PathBuf>,
    pub(crate) agenda: crate::agenda::Agenda,
    pub(crate) boards: crate::board::Boards,
    /// The user's calendars from elsewhere, read only.
    pub(crate) calendars: crate::calendars::Calendars,
    /// The Files page: the trash, what can be undone.
    pub(crate) file_manager: crate::file_manager::FileManager,
    /// Ce que Hubio sait de l'utilisateur (`memory.rs`, `<state>/memory.db`).
    pub(crate) memory: crate::memory::Memory,
    /// Les aperçus donnés par les apps (`app_preview.rs`), et leur fichier.
    pub(crate) app_previews: crate::app_preview::AppPreviews,
    pub(crate) app_contexts: crate::app_context::AppContexts,
    pub(crate) app_previews_path: Option<std::path::PathBuf>,
    /// Les widgets faits par Hubio, sans app (`user_widgets.rs`), et leur fichier.
    pub(crate) user_widgets: crate::user_widgets::UserWidgets,
    pub(crate) user_widgets_path: Option<std::path::PathBuf>,
    /// Pulse : le bus d'activité, en mémoire (`pulse.rs`).
    pub(crate) pulse: crate::pulse::PulseBus,
    /// Settings › Pulse.
    pub(crate) pulse_prefs: crate::pulse::PulsePrefs,
}

/// Corps de l'événement `capability_requested`.
#[derive(Serialize, Deserialize)]
struct Requested {
    request: RequestId,
    component: ComponentId,
    capability: Capability,
    reason: Value,
    state: RequestState,
}

/// Corps de l'événement `request_resolved`.
#[derive(Serialize, Deserialize)]
struct Resolved {
    request: RequestId,
    decision: Resolution,
    state: RequestState,
}

/// A routine makes Hubio work by itself: the user reads each one before it
/// is kept, or changed.
fn writes_routine(pending: &PendingRequest) -> bool {
    pending
        .capabilities
        .iter()
        .chain([&pending.capability])
        .any(|c| c.kind() == "agenda" && c.scope() == "routine")
}
const ROUTINE_EACH_TIME: &str = "a routine is approved each time: choose “once” or “for this task”";

fn is_attach(capability: &Capability) -> bool {
    capability.kind() == "hub" && capability.action() == "attach"
}

pub(crate) fn budget_reason(dim: Dimension) -> String {
    format!("task budget used up ({})", dim.label())
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

impl Core {
    /// Un cœur dont le journal reste en mémoire (tests, cœur embarqué).
    pub fn new(policy: Policy, audit: AuditLog) -> Self {
        Self {
            components: BTreeMap::new(),
            component_dirs: BTreeMap::new(),
            user_agents: None,
            user_apps: None,
            user_services: None,
            disabled: Default::default(),
            components_state: None,
            service_tools: Default::default(),
            home_dir: None,
            sandbox_spec: None,
            app_grants: Default::default(),
            appdata: Default::default(),
            index: Default::default(),
            history: Default::default(),
            web: Default::default(),
            updater: None,
            connections: Default::default(),
            labels: LabelRules::new(policy.labels.clone()),
            policy,
            audit,
            journal: Journal::in_memory(),
            tasks: BTreeMap::new(),
            requests: BTreeMap::new(),
            events: BTreeMap::new(),
            next_task: 1,
            ended: Default::default(),
            next_request: 1,
            seq: 0,
            reported: std::collections::BTreeSet::new(),
            broker: Broker::default(),
            wasm: None,
            models: Models::default(),
            store: Default::default(),
            settings_path: None,
            interface: Default::default(),
            appearance: Default::default(),
            shortcuts: Default::default(),
            limits: Default::default(),
            cloud_spend: (0, 0),
            hubs: Default::default(),
            hubs_path: None,
            recent: Default::default(),
            web_pages: Default::default(),
            web_pages_path: None,
            recent_path: None,
            home: Default::default(),
            home_path: None,
            agenda: Default::default(),
            boards: Default::default(),
            calendars: Default::default(),
            file_manager: Default::default(),
            memory: Default::default(),
            app_previews: Default::default(),
            app_contexts: Default::default(),
            app_previews_path: None,
            user_widgets: Default::default(),
            user_widgets_path: None,
            pulse: Default::default(),
            pulse_prefs: Default::default(),
        }
    }

    /// Ouvre le journal sur disque (`<dir>/tasks`, `<dir>/blobs`) et rejoue
    /// les tâches qu'il contient. À appeler une fois, avant de servir. Rend
    /// le nombre de tâches retrouvées.
    pub fn open_state(
        &mut self,
        dir: impl AsRef<Path>,
        retention: Duration,
    ) -> anyhow::Result<usize> {
        anyhow::ensure!(self.seq == 0, "the journal must be open before any task");
        // Notes became docs: old names and paths move first (once).
        // (hubiod runs it earlier, before loading components, with the
        // user's component folders; here it is then already done.)
        crate::docs_migration::migrate(dir.as_ref(), self.home_dir.as_deref(), &[]);
        self.load_connections(dir.as_ref());
        self.load_components_state(dir.as_ref());
        self.load_hubs(dir.as_ref());
        self.load_recent(dir.as_ref());
        self.load_web_pages(dir.as_ref());
        self.load_home(dir.as_ref());
        self.load_agenda(dir.as_ref());
        self.load_boards(dir.as_ref());
        self.load_calendars(dir.as_ref());
        self.load_file_manager(dir.as_ref());
        self.load_appdata(dir.as_ref());
        self.load_app_previews(dir.as_ref());
        self.load_user_widgets(dir.as_ref());
        let state_dir = dir.as_ref().to_path_buf();
        // Settings › Privacy part de --retention-days, jusqu'à `open_settings`.
        self.history = hubio_protocol::model::History {
            keep_days: if retention == Duration::MAX {
                0
            } else {
                (retention.as_secs() / 86_400).max(1) as u32
            },
        };
        let (journal, replay) = Journal::open(dir, retention)?;
        self.journal = journal;
        self.seq = journal::last_seq(&replay.events);
        for event in replay.events {
            if let Err(e) = self.apply(&event) {
                eprintln!("hubiod: event {} ignored on replay: {e}", event.seq);
                continue;
            }
            self.events.entry(event.task).or_default().push(event);
        }
        // Threads of the agent before notes became docs (the journal keeps
        // its old id): they belong to its new id.
        let old_agent: ComponentId = crate::docs_migration::OLD_AGENT.parse()?;
        let new_agent: ComponentId = crate::docs_migration::NEW_AGENT.parse()?;
        for task in self.tasks.values_mut() {
            if task.agent.as_ref() == Some(&old_agent) {
                task.agent = Some(new_agent.clone());
            }
        }
        self.sync_hub_grants();
        self.load_index(&state_dir, retention);
        // Après le journal, qui crée le dossier d'état (0700).
        self.load_memory(&state_dir);
        self.load_docs(&state_dir);
        Ok(self.tasks.len())
    }

    /// La base des documents (`<état>/docs.db`, décision 50) : branchée aux
    /// outils `doc_read` et `doc_edit`, puis les docs y entrent (celles qui
    /// y sont déjà y sont rapprochées de leur fichier).
    fn load_docs(&mut self, state_dir: &Path) {
        let Some(ctx) = self.broker.ctx.as_ref() else {
            return;
        };
        let store = match hubio_tools::doc_store::DocStore::open(
            Some(state_dir.join("docs.db")),
            self.home_dir.clone(),
        ) {
            Ok(s) => std::sync::Arc::new(s),
            Err(e) => {
                // Sans base, les outils gardent des identifiants d'empreinte.
                eprintln!("hubiod: document store not opened ({e:#}): block ids won't be stable");
                return;
            }
        };
        ctx.set_docs(store);
        let entries = self
            .home_dir
            .as_ref()
            .map(|h| h.join(crate::hubs::DOCS_DIR.trim_start_matches("~/")))
            .and_then(|dir| std::fs::read_dir(dir).ok());
        for entry in entries.into_iter().flatten().flatten() {
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let path = format!("{}/{name}", crate::hubs::DOCS_DIR);
            if !crate::hubs::is_doc_path(&path) || !entry.file_type().is_ok_and(|t| t.is_file()) {
                continue;
            }
            if let Err(e) = hubio_tools::doc::import(ctx, &path) {
                eprintln!("hubiod: doc {path} not imported: {e}");
            }
        }
        // Après l'import (qui retrouve les docs déplacés) : ce dont le
        // fichier n'existe plus quitte la base, et les vieilles versions
        // suivent Settings › Privacy.
        if let Some(store) = ctx.docs()
            && let Err(e) = store.prune(self.history.keep_days)
        {
            eprintln!("hubiod: document store not pruned: {e:#}");
        }
        // Les copies d'avant des agents (undo) suivent la même durée, et ne
        // passent pas 500 Mo.
        if let Some(home) = self.home_dir.as_ref()
            && let Err(e) = hubio_tools::doc::prune_edits(
                home,
                self.history.keep_days,
                hubio_tools::doc::EDITS_MAX_BYTES,
                std::time::SystemTime::now(),
            )
        {
            eprintln!("hubiod: old edit copies not pruned: {e}");
        }
    }

    pub fn register(&mut self, manifest: Manifest) {
        // Ancienne forme (avant la décision 22) : un nom d'outil seul ne
        // donne plus rien. On le signale, sans rien réécrire.
        for c in &manifest.capabilities {
            if c.kind() == "tool" && c.scope() != "*" && !c.scope().contains(['.', '/']) {
                eprintln!(
                    "hubiod: {} declares {c}, which no longer grants the tool: write tool:<component id>/{}:invoke",
                    manifest.id,
                    c.scope()
                );
            }
        }
        self.components.insert(manifest.id.clone(), manifest);
    }

    /// Charge tous les `<id>/hubio.toml` directement sous `dir`. Le dossier
    /// d'un composant porte son identifiant.
    ///
    /// Un composant WASM (`entry = "….wasm"`) est compilé et ses outils
    /// rejoignent le registre du courtier (voir `crates/hubio-wasm`). Un
    /// composant invalide est écarté avec un message : il ne doit pas
    /// empêcher le cœur de démarrer.
    pub fn load_components(&mut self, dir: impl AsRef<Path>) -> anyhow::Result<usize> {
        let mut n = 0;
        let mut entries: Vec<_> = std::fs::read_dir(dir)?.collect::<Result<_, _>>()?;
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let path = entry.path().join("hubio.toml");
            if path.is_file() {
                let manifest = match Manifest::from_path(&path) {
                    Ok(m) => m,
                    Err(e) => {
                        eprintln!("hubiod: {} skipped: {e}", path.display());
                        continue;
                    }
                };
                if entry.file_name().to_str() != Some(manifest.id.as_str()) {
                    eprintln!(
                        "hubiod: {} skipped: the folder must be named after the id ({})",
                        path.display(),
                        manifest.id
                    );
                    continue;
                }
                if hubio_wasm::Runtime::is_wasm(&manifest)
                    && let Err(e) = self.load_wasm(&entry.path(), &manifest)
                {
                    eprintln!("hubiod: component {} skipped: {e:#}", manifest.id);
                    continue;
                }
                self.component_dirs
                    .insert(manifest.id.clone(), entry.path());
                self.register(manifest);
                n += 1;
            }
        }
        Ok(n)
    }

    /// Compile un composant WASM et ajoute ses outils au registre. Tout ou
    /// rien : un outil refusé écarte le composant entier.
    pub(crate) fn load_wasm(&mut self, dir: &Path, manifest: &Manifest) -> anyhow::Result<()> {
        if self.wasm.is_none() {
            self.wasm = Some(hubio_wasm::Runtime::new()?);
        }
        let tools = self.wasm.as_ref().expect("créé").load(dir, manifest)?;
        self.check_tool_names(&manifest.id, &tools)?;
        self.service_tools.insert(manifest.id.clone(), tools);
        self.rebuild_registry();
        Ok(())
    }

    /// Premier temps du traitement, sous verrou. Ne fait aucune entrée-sortie
    /// longue : ce qui en demande est rendu au serveur sous forme de [`Step`].
    pub fn begin(&mut self, peer: &Peer, request: Request) -> Step {
        // Tout ce qui n'est pas une recherche a pu changer l'état : le
        // catalogue est à revoir avant la prochaine (`catalog.rs`).
        if !matches!(
            request,
            Request::Search { .. }
                | Request::OsSearch { .. }
                | Request::OsRelated { .. }
                | Request::OsMap
                | Request::OsTimeline { .. }
        ) {
            self.index.catalog.dirty = true;
        }
        let step = match self.dispatch(peer, request) {
            Ok(step) => step,
            Err(e) => Step::Reply(Response::err(e)),
        };
        self.settle_hub_messages();
        step
    }

    /// Traite une requête de bout en bout, sans relâcher `&mut self`, en
    /// mode développement ([`Peer::Declared`]). Pour les tests et le cœur
    /// embarqué du shell (`--embedded-core`). Les erreurs deviennent des
    /// réponses `ok: false`. Une attente longue rend aussitôt ce qui est là.
    pub fn handle(&mut self, request: Request) -> Response {
        self.handle_as(&Peer::Declared, request)
    }

    /// Comme [`Core::handle`], pour un appelant donné.
    pub fn handle_as(&mut self, peer: &Peer, request: Request) -> Response {
        match self.begin(peer, request) {
            Step::Reply(r) => r,
            Step::Wait { wait, .. } => self.poll_wait(&wait).1,
            Step::RunTool(ticket) => {
                let result = ticket.run();
                self.finish_tool(ticket, result)
            }
            Step::RunModel(ticket) => {
                let result = ticket.run(&|| {});
                self.finish_model(ticket, result)
            }
            Step::RunSettings(ticket) => {
                let outcome = ticket.run();
                self.finish_settings(ticket, outcome)
            }
            Step::RunStore(ticket) => {
                let outcome = ticket.run();
                self.finish_store(ticket, outcome)
            }
            Step::RunUpdate(ticket) => ticket.run(),
            Step::Work(work) => work.run()(self),
        }
    }

    /// Où en est une attente : `(prêt, réponse)`. Si rien n'est prêt, la
    /// réponse est celle à rendre à l'échéance.
    pub fn poll_wait(&self, wait: &WaitFor) -> (bool, Response) {
        match wait {
            WaitFor::Events { visible, after } => {
                let events = self.poll_events(visible, *after);
                (!events.is_empty(), Response::ok(events))
            }
            WaitFor::Stream { task, after, limit } => {
                let (events, last) = self.task_stream(*task, *after, *limit);
                (
                    last > *after,
                    Response::ok(json!({"events": events, "last": last})),
                )
            }
            WaitFor::Changes { after, live } => {
                let rev = self.models.live.rev();
                // Not equal: after a restart of the core, both start again.
                (
                    self.seq != *after || rev != *live,
                    Response::ok(json!({
                        "seq": self.seq,
                        "live": rev,
                        "texts": self.models.live.texts(),
                    })),
                )
            }
            WaitFor::Call { task, op } => {
                let ready = self.call_ready(*task, op);
                (ready, Response::ok(json!({"ready": ready})))
            }
            WaitFor::HandedOver { task } => {
                let ready = self.handed_ready(*task);
                (ready, Response::ok(json!({"ready": ready})))
            }
        }
    }

    /// Le fil d'une tâche après `after`, au plus `limit` événements du
    /// journal traduits. Tout le journal est relu : l'état du fil en dépend.
    fn task_stream(
        &self,
        task: TaskId,
        after: Seq,
        limit: usize,
    ) -> (Vec<hubio_agent_events::Event>, Seq) {
        let source = self
            .events
            .get(&task)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let mut projector = hubio_agent_events::Projector::new();
        let mut out = Vec::new();
        let mut last = after;
        let mut taken = 0;
        for event in source {
            if event.seq > after {
                if taken == limit {
                    break;
                }
                taken += 1;
                last = event.seq;
            }
            let events = projector.push(&self.rendered(event));
            if event.seq > after {
                out.extend(events);
            }
        }
        (out, last)
    }

    /// Les événements après `after` des tâches visibles, contenus déchiffrés.
    pub fn poll_events(&self, visible: &Visibility, after: Seq) -> Vec<TaskEvent> {
        let mut out: Vec<TaskEvent> = self
            .tasks
            .values()
            .filter(|t| match visible {
                Visibility::All => true,
                Visibility::Agent(id) => t.agent.as_ref() == Some(id),
            })
            .filter(|t| t.last > after)
            .flat_map(|t| self.events.get(&t.id).into_iter().flatten())
            .filter(|e| e.seq > after)
            .map(|e| self.rendered(e))
            .collect();
        out.sort_by_key(|e| e.seq);
        out.truncate(1000);
        out
    }

    fn rendered(&self, event: &TaskEvent) -> TaskEvent {
        TaskEvent {
            body: self.journal.render(&event.body),
            ..event.clone()
        }
    }

    fn task_events(&self, task: TaskId, after: Seq, limit: usize) -> Vec<TaskEvent> {
        self.events
            .get(&task)
            .into_iter()
            .flatten()
            .filter(|e| e.seq > after)
            .take(limit)
            .map(|e| self.rendered(e))
            .collect()
    }

    /// Vérifie que l'appelant a le droit d'appeler cette méthode.
    fn check_audience(peer: &Peer, request: &Request) -> anyhow::Result<()> {
        let method = request.method();
        match (request.audience(), peer) {
            (_, Peer::Declared) | (Audience::Any, _) => Ok(()),
            (Audience::User, Peer::User)
            | (Audience::Agent, Peer::Agent(_))
            | (Audience::Connector, Peer::Connector) => Ok(()),
            (Audience::Connector, _) => {
                anyhow::bail!("identity: “{method}” is reserved for hubio-mcpd")
            }
            (_, Peer::Connector) => {
                anyhow::bail!("identity: “{method}” is not for hubio-mcpd")
            }
            (Audience::User, Peer::Agent(id)) => anyhow::bail!(
                "identity: “{method}” is reserved for the user, the caller is agent {id}"
            ),
            (Audience::Agent, Peer::User) => {
                anyhow::bail!("identity: “{method}” is reserved for agents, the caller is the user")
            }
        }
    }

    /// Le composant au nom duquel un agent agit. Hors mode développement, il
    /// vient de la socket ; un `component` déclaré différent est refusé.
    pub(crate) fn caller(
        peer: &Peer,
        declared: Option<ComponentId>,
    ) -> anyhow::Result<ComponentId> {
        match (peer, declared) {
            (Peer::Agent(id), None) => Ok(id.clone()),
            (Peer::Agent(id), Some(declared)) => {
                anyhow::ensure!(
                    &declared == id,
                    "identity: the request claims to be {declared}, the caller is {id}"
                );
                Ok(declared)
            }
            (Peer::Declared, Some(declared)) => Ok(declared),
            (Peer::Declared, None) => {
                anyhow::bail!("declared mode: the “component” field is required")
            }
            (Peer::User, _) => anyhow::bail!("identity: the user is not a component"),
            (Peer::Connector, _) => anyhow::bail!("identity: hubio-mcpd is not a component"),
        }
    }

    /// Nom de l'acteur dans l'audit.
    pub(crate) fn actor(peer: &Peer) -> &str {
        match peer {
            Peer::Agent(id) => id.as_str(),
            Peer::User | Peer::Declared => "user",
            Peer::Connector => "hubio-mcpd",
        }
    }

    /// Adds an entry to the audit log. What people and agents wrote (a
    /// request, a reply, a reason) goes to an encrypted blob that the entry
    /// only names: it is erased with the conversations (Settings › Privacy),
    /// the log keeps who did what, and its chain still verifies.
    pub(crate) fn audit(&mut self, actor: &str, mut event: Value) -> anyhow::Result<()> {
        // The core's own reasons (a refusal, a limit) stay readable, and
        // without a saved journal a blob would not outlive the process.
        let written = !matches!(
            event["type"].as_str(),
            Some("model_denied" | "task_suspended")
        );
        if written && self.journal.is_saved() {
            self.seal_texts(&mut event, false);
        }
        self.audit.record(actor, event)?;
        Ok(())
    }

    /// Replaces the written texts of an audit entry, at any depth, by the
    /// name of their blob. Without its blob (disk full) a text is dropped:
    /// the action must be logged all the same.
    fn seal_texts(&mut self, value: &mut Value, prose: bool) {
        match value {
            Value::String(text) if prose && !text.is_empty() => {
                *value = match self.journal.put_blob(text) {
                    Ok(blob) => journal::blob_ref(&blob),
                    Err(e) => {
                        eprintln!("hubiod: text left out of the audit log: {e:#}");
                        Value::Null
                    }
                };
            }
            Value::Array(items) => {
                for item in items {
                    self.seal_texts(item, prose);
                }
            }
            Value::Object(fields) => {
                for (key, field) in fields {
                    let prose = prose || AUDIT_TEXTS.contains(&key.as_str());
                    self.seal_texts(field, prose);
                }
            }
            _ => {}
        }
    }

    /// An audit entry as the user reads it: with the texts not erased yet.
    pub(crate) fn read_entry(&self, entry: &crate::audit::Entry) -> crate::audit::Entry {
        crate::audit::Entry {
            event: self.journal.render(&entry.event),
            ..entry.clone()
        }
    }

    pub(crate) fn task(&self, task: TaskId) -> anyhow::Result<&Task> {
        self.tasks
            .get(&task)
            .ok_or_else(|| anyhow::anyhow!("unknown task {task}"))
    }

    // ---- Événements ---------------------------------------------------------

    /// Écrit un événement au journal, puis l'applique. Rien ne change si
    /// l'écriture échoue.
    pub(crate) fn emit(&mut self, task: TaskId, kind: &str, body: Value) -> anyhow::Result<Seq> {
        let event = TaskEvent {
            seq: self.seq + 1,
            ts_ms: now_ms(),
            task,
            kind: kind.to_owned(),
            op: None,
            body,
        };
        self.journal.append(&event)?;
        self.seq = event.seq;
        self.apply(&event)?;
        self.pulse_on_event(&event);
        self.index_event(&event);
        self.events.entry(task).or_default().push(event);
        Ok(self.seq)
    }

    /// Applique un événement à l'état. Seule fonction qui change les tâches
    /// et les demandes ; sert en direct et au rejeu.
    fn apply(&mut self, event: &TaskEvent) -> anyhow::Result<()> {
        let id = event.task;
        let body = &event.body;
        if matches!(
            event.kind.as_str(),
            "task_completed" | "task_failed" | "task_cancelled" | "limit_reached"
        ) {
            self.ended.insert(id);
        }
        // La durée compte le temps passé en état `running` depuis l'événement
        // précédent. Calculée sur les heures du journal : le rejeu redonne
        // le même total.
        // Seeing a thread is not activity: its age and running time stay.
        if let Some(task) = self.tasks.get_mut(&id)
            && event.kind != "thread_seen"
        {
            if task.state == TaskState::Running {
                task.spent.wall_ms += event.ts_ms.saturating_sub(task.last_ts);
            }
            task.last_ts = task.last_ts.max(event.ts_ms);
        }
        match event.kind.as_str() {
            "task_created" => {
                let description = self
                    .journal
                    .render(&body["description"])
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                let agent = match &body["agent"] {
                    Value::Null => None,
                    v => Some(serde_json::from_value(v.clone())?),
                };
                let parent: Option<TaskId> = match &body["parent"] {
                    Value::Null => None,
                    v => Some(serde_json::from_value(v.clone())?),
                };
                let hub: Option<HubId> = match &body["hub"] {
                    Value::Null => None,
                    v => Some(serde_json::from_value(v.clone())?),
                };
                // Absent des anciens journaux : le hub de la création.
                let conversation: Option<HubId> = match body.get("conversation") {
                    None => hub.clone(),
                    Some(Value::Null) => None,
                    Some(v) => Some(serde_json::from_value(v.clone())?),
                };
                let limits: Budget = match body.get("limits") {
                    Some(limits) => serde_json::from_value(limits.clone())?,
                    None => Budget {
                        actions: serde_json::from_value(body["budget"].clone())?,
                        ..Budget::default()
                    },
                };
                // What the text it starts from had touched (the task that
                // wrote it): in the same event, so that a task never exists
                // without them. Absent from older journals.
                let labels: Labels = match body.get("labels") {
                    None | Some(Value::Null) => Labels::default(),
                    Some(l) => serde_json::from_value(l.clone())?,
                };
                let untrusted_from = body["untrusted_from"].as_str().map(str::to_owned);
                let title = body
                    .get("title")
                    .and_then(Value::as_str)
                    .map(|t| one_line(t, TITLE_CHARS))
                    .filter(|t| !t.is_empty())
                    .unwrap_or_else(|| {
                        short_title(&crate::app_context::without_viewing(&description))
                    });
                let routine = body
                    .get("routine")
                    .and_then(|r| self.journal.render(r).as_str().map(str::to_owned));
                let routine_by = body["routine_by"].as_str().and_then(|a| a.parse().ok());
                self.tasks.insert(
                    id,
                    Task {
                        id,
                        description,
                        title,
                        outcome: None,
                        taken_back: None,
                        seen: None,
                        budget: limits.actions,
                        used: 0,
                        limits,
                        spent: Budget::default(),
                        reserved: Budget::default(),
                        web_links: Default::default(),
                        own_files: Default::default(),
                        exhausted: None,
                        last_ts: event.ts_ms,
                        state: TaskState::Running,
                        suspended: None,
                        agent,
                        parent,
                        hub,
                        conversation,
                        hub_grants: Vec::new(),
                        last: event.seq,
                        paused: false,
                        grants: Vec::new(),
                        labels,
                        untrusted_from,
                        model_location: None,
                        cloud_consent: None,
                        cloud_consent_untrusted: false,
                        made_hubs: Vec::new(),
                        tools: None,
                        todo: Vec::new(),
                        todo_lists: Vec::new(),
                        todo_ops: Default::default(),
                        questions: Vec::new(),
                        wake: serde_json::from_value(body["wake"].clone()).unwrap_or(None),
                        silent: false,
                        plan: None,
                        follows: serde_json::from_value(body["follows"].clone()).unwrap_or(None),
                        written_by: serde_json::from_value(body["written_by"].clone())
                            .unwrap_or(None),
                        redirected: None,
                        routed_to: None,
                        forwarded_from: serde_json::from_value(body["forwarded_from"].clone())
                            .unwrap_or(None),
                        via: serde_json::from_value(body["via"].clone()).unwrap_or(None),
                        purpose: serde_json::from_value(body["purpose"].clone()).unwrap_or(None),
                        routine,
                        routine_by,
                        message: serde_json::from_value(body["message"].clone()).unwrap_or(None),
                    },
                );
                self.next_task = self.next_task.max(id + 1);
                self.sync_task_grants(id);
            }
            "hub_changed" => {
                self.task_mut(id)?.hub = match &body["hub"] {
                    Value::Null => None,
                    v => Some(serde_json::from_value(v.clone())?),
                };
                self.sync_task_grants(id);
            }
            "capability_requested" => {
                let r: Requested = serde_json::from_value(body.clone())?;
                let reason = self
                    .journal
                    .render(&r.reason)
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                if matches!(r.state, RequestState::Allowed { .. }) {
                    let task = self.task_mut(id)?;
                    task.reserved = budget::add(&task.reserved, &ONE_ACTION);
                }
                self.next_request = self.next_request.max(r.request + 1);
                let pending = PendingRequest {
                    request: r.request,
                    task: id,
                    component: r.component,
                    capability: r.capability,
                    reason,
                    tool: None,
                    arguments: None,
                    capabilities: Vec::new(),
                    labels: self.task(id)?.labels,
                    untrusted_from: self.task(id)?.untrusted_from.clone(),
                };
                self.requests.insert(r.request, (pending, r.state));
            }
            "request_resolved" => {
                let r: Resolved = serde_json::from_value(body.clone())?;
                let granted = self
                    .requests
                    .get(&r.request)
                    .map(|(p, _)| {
                        if p.capabilities.is_empty() {
                            vec![p.capability.clone()]
                        } else {
                            p.capabilities.clone()
                        }
                    })
                    .ok_or_else(|| anyhow::anyhow!("unknown request {}", r.request))?;
                // Seule la carte du cœur (pas un appel d'outil) porte l'accord.
                let cloud_private = self.requests.get(&r.request).is_some_and(|(p, _)| {
                    p.tool.is_none() && p.capability.to_string() == CLOUD_PRIVATE
                });
                let said_untrusted = self
                    .requests
                    .get(&r.request)
                    .is_some_and(|(p, _)| p.labels.untrusted);
                // Un accord pour le nuage n'est pas une action : rien à réserver.
                if matches!(r.state, RequestState::Allowed { .. }) && !cloud_private {
                    let task = self.task_mut(id)?;
                    task.reserved = budget::add(&task.reserved, &ONE_ACTION);
                    // « Pour ce hub » n'est gardé que par le hub :
                    // le révoquer, l'archiver ou en sortir la tâche le retire.
                    if r.decision == Resolution::ForTask {
                        for capability in granted {
                            if !task.grants.contains(&capability) {
                                task.grants.push(capability);
                            }
                        }
                    }
                }
                // La carte « Send to … ? » d'une tâche privée sans modèle
                // local : la réponse vaut pour toute la tâche.
                if cloud_private {
                    let task = self.task_mut(id)?;
                    if r.decision == Resolution::Deny {
                        task.cloud_consent = Some(false);
                    } else if matches!(r.state, RequestState::Allowed { .. }) {
                        task.cloud_consent = Some(true);
                        // As much as the card said, not what was read since.
                        task.cloud_consent_untrusted = said_untrusted;
                    }
                }
                if let Some((_, state)) = self.requests.get_mut(&r.request) {
                    *state = r.state;
                }
            }
            "action_reported" => {
                // Règlement : l'action réservée devient consommée.
                let request: RequestId = serde_json::from_value(body["request"].clone())?;
                if self.reported.insert(request) {
                    let task = self.task_mut(id)?;
                    task.reserved = budget::sub(&task.reserved, &ONE_ACTION);
                    task.spent = budget::add(&task.spent, &ONE_ACTION);
                }
            }
            "limit_reached" => {
                self.task_mut(id)?.exhausted =
                    Some(serde_json::from_value(body["dimension"].clone())?);
            }
            "budget_extended" => {
                let extra: Budget = serde_json::from_value(body["extra"].clone())?;
                let task = self.task_mut(id)?;
                task.limits = budget::extend(&task.limits, &extra);
                task.exhausted = None;
            }
            // Le rappel de la conversation d'un hub (`hub_history`) :
            // la tâche prend les étiquettes des réponses rappelées.
            // Accord hérité (réveil ou suite d'un thread que l'utilisateur
            // a laissé aller dans le nuage).
            "cloud_consent" => {
                let untrusted = body["untrusted"].as_bool().unwrap_or(false);
                let task = self.task_mut(id)?;
                task.cloud_consent = Some(true);
                task.cloud_consent_untrusted = untrusted;
            }
            "labels_added" => {
                let add: Labels = serde_json::from_value(body["add"].clone())?;
                let task = self.task_mut(id)?;
                task.labels = task.labels.union(add);
            }
            "label_removed" => {
                let remove: Labels = serde_json::from_value(body["remove"].clone())?;
                let task = self.task_mut(id)?;
                task.labels = task.labels.minus(remove);
                if !task.labels.untrusted {
                    task.untrusted_from = None;
                }
            }
            "question_asked" => {
                let request: RequestId = serde_json::from_value(body["request"].clone())?;
                self.next_request = self.next_request.max(request + 1);
                // Bloc effacé (durée de conservation) : la question n'est plus montrée.
                if let Some(q) = self
                    .journal
                    .render(&body["question"])
                    .as_str()
                    .and_then(|s| serde_json::from_str::<hubio_protocol::model::Question>(s).ok())
                {
                    self.task_mut(id)?.questions.push(q);
                }
            }
            "question_answered" => {
                let request: RequestId = serde_json::from_value(body["request"].clone())?;
                let choice: u32 = serde_json::from_value(body["choice"].clone())?;
                if let Some(q) = self
                    .task_mut(id)?
                    .questions
                    .iter_mut()
                    .find(|q| q.request == request)
                {
                    q.choice = Some(choice);
                }
            }
            "message_answered" => {
                let answer = self
                    .journal
                    .render(&body["answer"])
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                let labels = serde_json::from_value(body["labels"].clone()).unwrap_or_default();
                if let Some(m) = &mut self.task_mut(id)?.message {
                    m.answer = Some(answer);
                    m.answer_labels = labels;
                }
                // The answer is not work of the task: neither its age nor its
                // place in the lists moves.
                return Ok(());
            }
            "reply_skipped" => self.task_mut(id)?.silent = true,
            "thread_redirected" => {
                let note = self
                    .journal
                    .render(&body["note"])
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                self.task_mut(id)?.redirected = Some(note);
            }
            "redirect_routed" => {
                self.task_mut(id)?.routed_to = serde_json::from_value(body["to"].clone())?;
            }
            "todo_updated" => {
                self.apply_todo(event)?;
            }
            "suspended" => self.task_mut(id)?.paused = true,
            "resumed" => self.task_mut(id)?.paused = false,
            "task_completed" => {
                let summary = self.journal.render(&body["summary"]);
                let taken_back = body.get("taken_back").map(|b| self.journal.render(b));
                let task = self.task_mut(id)?;
                task.state = TaskState::Done;
                task.taken_back = taken_back.and_then(|n| n.as_str().map(str::to_owned));
                task.outcome = summary.as_str().map(outcome_line).filter(|s| !s.is_empty());
                // A connected agent has left: a card still open would let the
                // user approve something nobody comes back for.
                if self.is_connected_work(self.task(id)?) {
                    for (pending, state) in self.requests.values_mut() {
                        if pending.task == id && matches!(state, RequestState::Pending { .. }) {
                            *state = RequestState::Denied {
                                request: pending.request,
                                reason: "the work is over".into(),
                            };
                        }
                    }
                }
            }
            // Seeing a thread is not activity: it moves neither `last` (hub
            // lists sort on it) nor the age, so no `refresh` either.
            "thread_seen" => {
                self.task_mut(id)?.seen = Some(event.seq);
                return Ok(());
            }
            "task_cancelled" | "task_failed" => {
                if let Some(reason) = body.get("reason").and_then(Value::as_str) {
                    let line = one_line(reason, OUTCOME_CHARS);
                    if !line.is_empty() {
                        self.task_mut(id)?.outcome = Some(line);
                    }
                }
                self.task_mut(id)?.state = if event.kind == "task_failed" {
                    TaskState::Failed
                } else {
                    TaskState::Cancelled
                };
                for (pending, state) in self.requests.values_mut() {
                    if pending.task == id && matches!(state, RequestState::Pending { .. }) {
                        *state = RequestState::Denied {
                            request: pending.request,
                            reason: "task stopped".into(),
                        };
                    }
                }
            }
            "model_called" | "model_returned" | "model_fallback" => self.apply_models(event)?,
            "loop_started" | "tool_called" | "tool_started" | "tool_returned" | "undone" => {
                self.apply_broker(event)?;
            }
            // Événements qui ne changent pas l'état.
            _ => {}
        }
        self.refresh(id, event.seq);
        Ok(())
    }

    pub(crate) fn task_mut(&mut self, task: TaskId) -> anyhow::Result<&mut Task> {
        self.tasks
            .get_mut(&task)
            .ok_or_else(|| anyhow::anyhow!("unknown task {task}"))
    }

    /// Recalcule l'état d'une tâche vivante d'après ses demandes et sa pause.
    fn refresh(&mut self, id: TaskId, seq: Seq) {
        let waiting = self
            .requests
            .values()
            .any(|(p, s)| p.task == id && matches!(s, RequestState::Pending { .. }));
        let Some(task) = self.tasks.get_mut(&id) else {
            return;
        };
        // Une question sans réponse fait attendre la tâche comme un accord.
        let waiting = waiting || task.questions.iter().any(|q| q.choice.is_none());
        task.last = task.last.max(seq);
        task.budget = task.limits.actions;
        task.used = task.spent.actions.saturating_add(task.reserved.actions);
        if task.state.is_terminal() {
            task.suspended = None;
            return;
        }
        task.suspended = if task.paused {
            Some(SuspendReason::Paused)
        } else if task.exhausted.is_some() {
            Some(SuspendReason::Budget)
        } else if waiting {
            Some(SuspendReason::Approval)
        } else {
            None
        };
        task.state = if task.suspended.is_some() {
            TaskState::Suspended
        } else {
            TaskState::Running
        };
    }

    // ---- Requêtes -----------------------------------------------------------

    fn dispatch(&mut self, peer: &Peer, request: Request) -> anyhow::Result<Step> {
        Self::check_audience(peer, &request)?;
        Ok(Step::Reply(match request {
            Request::Ping => {
                Response::ok(json!({"pong": true, "version": env!("CARGO_PKG_VERSION")}))
            }
            Request::Whoami => Response::ok(peer),
            // Les composants en service : un composant désactivé n'apparaît
            // que dans `components_overview`.
            Request::ListComponents => Response::ok(
                self.components
                    .values()
                    .filter(|m| self.is_enabled(&m.id))
                    .collect::<Vec<_>>(),
            ),
            Request::CreateTask {
                description,
                budget,
                agent,
                hub,
                quotes,
            } => {
                anyhow::ensure!(
                    !description.trim().is_empty(),
                    "the task has no description"
                );
                if let Some(c) = &hub {
                    anyhow::ensure!(
                        !self.hub(c)?.archived,
                        "hub {c} is archived: bring it back first"
                    );
                }
                if let Some(agent) = &agent {
                    let manifest = self
                        .components
                        .get(agent)
                        .ok_or_else(|| anyhow::anyhow!("unknown component {agent}"))?;
                    anyhow::ensure!(
                        manifest.kind == hubio_manifest::Kind::Agent,
                        "{agent} is not an agent"
                    );
                    anyhow::ensure!(
                        self.is_enabled(agent),
                        "{agent} is disabled: turn it back on from the Components page"
                    );
                    anyhow::ensure!(
                        !self.is_connected(agent),
                        "{agent} works from its own app: give it the task there"
                    );
                }
                let (labels, untrusted_from) = self.quoted_labels(&quotes)?;
                let id = self.next_task;
                // Le budget d'une réponse (Settings › Limits) ; un budget
                // donné (outils, essais) passe encore.
                let limits = budget.map_or_else(|| self.reply_budget(), Budget::from);
                let hash = self.journal.put_blob(&description)?;
                self.emit(
                    id,
                    "task_created",
                    json!({"description": blob_ref(&hash), "budget": limits.actions, "limits": limits, "agent": agent, "hub": hub,
                           "labels": labels, "untrusted_from": untrusted_from}),
                )?;
                self.audit(Self::actor(peer), json!({"type": "task_created", "task": id, "description": description, "budget": limits.actions, "limits": limits, "agent": agent, "hub": hub}))?;
                Response::ok(self.task(id)?)
            }
            Request::CancelTask { task } => {
                if !self.task(task)?.state.is_terminal() {
                    self.emit(task, "task_cancelled", json!({}))?;
                    self.audit(
                        Self::actor(peer),
                        json!({"type": "task_cancelled", "task": task}),
                    )?;
                }
                Response::ok(self.task(task)?)
            }
            Request::RelabelTask {
                task,
                remove,
                reason,
            } => {
                let t = self.task(task)?;
                anyhow::ensure!(!t.state.is_terminal(), "task {task} is finished");
                anyhow::ensure!(!reason.trim().is_empty(), "a reason is required");
                let remove = remove.minus(remove.minus(t.labels));
                if !remove.is_empty() {
                    let blob = self.journal.put_blob(&reason)?;
                    self.emit(
                        task,
                        "label_removed",
                        json!({"remove": remove, "reason": blob_ref(&blob)}),
                    )?;
                    self.audit(
                        Self::actor(peer),
                        json!({"type": "label_removed", "task": task, "remove": remove, "reason": reason}),
                    )?;
                }
                Response::ok(self.task(task)?)
            }
            Request::UndoTask { task, op } => {
                let actor = Self::actor(peer).to_owned();
                Response::ok(self.undo_task(&actor, task, op.as_deref())?)
            }
            Request::ListChanges { thread } => {
                self.task(thread)?;
                Response::ok(self.list_changes(thread))
            }
            Request::PauseTask { task } => {
                let t = self.task(task)?;
                anyhow::ensure!(!t.state.is_terminal(), "task {task} is finished");
                if !t.paused {
                    self.emit(task, "suspended", json!({"reason": "paused"}))?;
                    self.audit(
                        Self::actor(peer),
                        json!({"type": "task_suspended", "task": task, "reason": "paused"}),
                    )?;
                }
                Response::ok(self.task(task)?)
            }
            Request::ResumeTask { task } => {
                let t = self.task(task)?;
                anyhow::ensure!(!t.state.is_terminal(), "task {task} is finished");
                if t.paused {
                    self.emit(task, "resumed", json!({"reason": "paused"}))?;
                    self.audit(
                        Self::actor(peer),
                        json!({"type": "task_resumed", "task": task}),
                    )?;
                }
                Response::ok(self.task(task)?)
            }
            Request::ContinueTask { task } => {
                let t = self.task(task)?;
                anyhow::ensure!(!t.state.is_terminal(), "task {task} is finished");
                anyhow::ensure!(
                    t.exhausted.is_some(),
                    "task {task} hasn't reached its limits"
                );
                // Une réponse de plus sur chaque dimension limitée : ce qui
                // dépasse déjà la limite (une veille pendant la réponse peut
                // compter des heures), plus le budget d'une réponse
                // (Settings › Limits) ou, sans réglage, la limite encore une
                // fois.
                let reply = self.reply_budget();
                let over = budget::sub(&budget::add(&t.spent, &t.reserved), &t.limits);
                let more = |r: u64, l: u64, o: u64| if r == 0 { l } else { r }.saturating_add(o);
                let extra = Budget {
                    turns: more(reply.turns.into(), t.limits.turns.into(), over.turns.into())
                        .try_into()
                        .unwrap_or(u32::MAX),
                    wall_ms: more(reply.wall_ms, t.limits.wall_ms, over.wall_ms),
                    actions: more(
                        reply.actions.into(),
                        t.limits.actions.into(),
                        over.actions.into(),
                    )
                    .try_into()
                    .unwrap_or(u32::MAX),
                    tokens: t.limits.tokens.saturating_add(over.tokens),
                    cost_micro: t.limits.cost_micro.saturating_add(over.cost_micro),
                };
                self.emit(task, "budget_extended", json!({"extra": extra}))?;
                self.audit(
                    Self::actor(peer),
                    json!({"type": "task_continued", "task": task, "extra": extra}),
                )?;
                Response::ok(self.task(task)?)
            }
            Request::ListThreads => Response::ok(self.list_threads()),
            Request::ThreadActivity { thread, limit } => {
                Response::ok(self.thread_activity(thread, limit)?)
            }
            Request::ExtendBudget { task, extra } => {
                anyhow::ensure!(
                    !self.task(task)?.state.is_terminal(),
                    "task {task} is finished"
                );
                self.emit(task, "budget_extended", json!({"extra": extra}))?;
                self.audit(
                    Self::actor(peer),
                    json!({"type": "budget_extended", "task": task, "extra": extra}),
                )?;
                Response::ok(self.task(task)?)
            }
            Request::CompleteTask {
                component,
                task,
                summary,
            } => {
                let component = Self::caller(peer, component)?;
                let t = self.task(task)?;
                anyhow::ensure!(
                    t.agent.as_ref() == Some(&component),
                    "task {task} is not assigned to {component}"
                );
                anyhow::ensure!(!t.state.is_terminal(), "task {task} is no longer running");
                // The system adds what a report may leave out: changes made
                // for it, then undone. They are not there.
                let note = self.retracted_note(task);
                let summary = match &note {
                    Some(note) => format!("{}\n\n{note}", summary.trim_end()),
                    None => summary,
                };
                let hash = self.journal.put_blob(&summary)?;
                let mut body = json!({"summary": blob_ref(&hash)});
                if let Some(note) = note {
                    body["taken_back"] = blob_ref(&self.journal.put_blob(&note)?);
                }
                self.emit(task, "task_completed", body)?;
                self.audit(
                    component.as_str(),
                    json!({"type": "task_completed", "task": task, "summary": summary}),
                )?;
                self.wake_parent(task, hubio_protocol::model::WakeReason::Done, &summary);
                Response::ok(self.task(task)?)
            }
            Request::FailTask {
                component,
                task,
                reason,
            } => {
                let component = Self::caller(peer, component)?;
                let t = self.task(task)?;
                anyhow::ensure!(
                    t.agent.as_ref() == Some(&component),
                    "task {task} is not assigned to {component}"
                );
                anyhow::ensure!(!t.state.is_terminal(), "task {task} is no longer running");
                let reason: String = reason.chars().take(400).collect();
                self.emit(task, "task_failed", json!({"reason": reason}))?;
                self.audit(
                    component.as_str(),
                    json!({"type": "task_failed", "task": task, "reason": reason}),
                )?;
                self.wake_parent(task, hubio_protocol::model::WakeReason::Failed, &reason);
                Response::ok(self.task(task)?)
            }
            Request::ListTasks => Response::ok(self.tasks.values().collect::<Vec<_>>()),
            Request::WriteToThread { thread, text } => {
                let id = self.write_to_thread(
                    Self::actor(peer),
                    thread,
                    &text,
                    Writer::User,
                    None,
                    None,
                )?;
                Response::ok(self.task(id)?)
            }
            Request::MarkThreadSeen { thread } => {
                let root = self.thread_root(thread)?;
                // Nothing new since the last time: no event (opening a
                // thread again and again does not grow the journal).
                let newest = self.thread_turns(root).iter().map(|t| t.last).max();
                if self
                    .task(root)?
                    .seen
                    .is_none_or(|s| newest.is_some_and(|n| n > s))
                {
                    self.emit(root, "thread_seen", json!({}))?;
                }
                Response::ok(self.task(root)?)
            }
            Request::HubHistory { component, task } => {
                let component = Self::caller(peer, component)?;
                Response::ok(self.hub_history(&component, task)?)
            }
            Request::AgentStyle { component, task } => {
                let component = Self::caller(peer, component)?;
                // Its own task only: another's would be labelled.
                let task = task.filter(|t| {
                    self.tasks
                        .get(t)
                        .is_some_and(|t| t.agent.as_ref() == Some(&component))
                });
                Response::ok(json!({"style": self.task_style(&component, task)?}))
            }
            Request::MyTasks { component } => {
                let component = Self::caller(peer, component)?;
                Response::ok(
                    self.tasks
                        .values()
                        .filter(|t| t.agent.as_ref() == Some(&component))
                        .collect::<Vec<_>>(),
                )
            }
            Request::TaskJournal {
                component,
                task,
                after,
                limit,
            } => {
                let component = Self::caller(peer, component)?;
                anyhow::ensure!(
                    self.task(task)?.agent.as_ref() == Some(&component),
                    "task {task} is not assigned to {component}"
                );
                Response::ok(self.task_events(task, after, limit))
            }
            Request::TaskEvents { task, after, limit } => {
                self.task(task)?;
                Response::ok(self.task_events(task, after, limit))
            }
            Request::WaitEvents {
                component,
                after,
                timeout_ms,
            } => {
                let visible = match peer {
                    Peer::User => Visibility::All,
                    Peer::Declared if component.is_none() => Visibility::All,
                    _ => Visibility::Agent(Self::caller(peer, component)?),
                };
                let events = self.poll_events(&visible, after);
                if events.is_empty() && timeout_ms > 0 {
                    let wait = Duration::from_millis(timeout_ms.into()).min(MAX_WAIT);
                    return Ok(Step::Wait {
                        wait: WaitFor::Events { visible, after },
                        deadline: Instant::now() + wait,
                    });
                }
                Response::ok(events)
            }
            Request::WaitChanges {
                after,
                live,
                timeout_ms,
            } => {
                let wait = WaitFor::Changes { after, live };
                let (ready, response) = self.poll_wait(&wait);
                if !ready && timeout_ms > 0 {
                    let timeout = Duration::from_millis(timeout_ms.into()).min(MAX_WAIT);
                    return Ok(Step::Wait {
                        wait,
                        deadline: Instant::now() + timeout,
                    });
                }
                response
            }
            Request::TaskStream {
                task,
                after,
                limit,
                timeout_ms,
            } => {
                self.task(task)?;
                let wait = WaitFor::Stream { task, after, limit };
                let (ready, response) = self.poll_wait(&wait);
                if !ready && timeout_ms > 0 {
                    let timeout = Duration::from_millis(timeout_ms.into()).min(MAX_WAIT);
                    return Ok(Step::Wait {
                        wait,
                        deadline: Instant::now() + timeout,
                    });
                }
                response
            }
            Request::ListTools { component, task } => {
                let component = Self::caller(peer, component)?;
                Response::ok(self.list_tools(&component, task)?)
            }
            Request::CallTool {
                component,
                task,
                op,
                name,
                arguments,
                reason,
            } => {
                let component = Self::caller(peer, component)?;
                self.ensure_enabled(&component)?;
                return self.call_tool(&component, task, op, name, arguments, reason);
            }
            Request::AppTool {
                app,
                name,
                arguments,
                hub,
            } => return self.app_tool(&app, &name, arguments, hub.as_deref()),
            Request::InvokeModel { component, request } => {
                let component = Self::caller(peer, component)?;
                self.ensure_enabled(&component)?;
                return self.invoke_model(&component, request);
            }
            Request::GetSettings => return Ok(self.get_settings()),
            Request::GetSafety => return Ok(Step::Reply(self.get_safety())),
            Request::SetSafety {
                profile,
                lift_red,
                overrides,
                rules,
                labels,
                model_sources,
                confirm_red,
            } => {
                let change = crate::safety::Change {
                    profile,
                    lift_red,
                    overrides,
                };
                let exceptions =
                    crate::settings::ExceptionsChange::parse(rules, labels, model_sources)?;
                return Ok(Step::Reply(self.set_safety(
                    Self::actor(peer),
                    &change,
                    &exceptions,
                    confirm_red,
                )?));
            }
            Request::StoreRefresh => return self.store_refresh(peer),
            Request::StoreInstall { id } => return self.store_install(peer, &id),
            Request::SetSettings {
                models,
                interface,
                cloud,
                limits,
                history,
                web,
                shortcuts,
            } => {
                return self.set_settings(
                    Self::actor(peer),
                    models,
                    interface,
                    cloud,
                    limits,
                    history,
                    web,
                    shortcuts,
                );
            }
            Request::Search { query, limit } => Response::ok(self.search(&query, limit)?),
            Request::OsSearch {
                query,
                kinds,
                hub,
                limit,
            } => Response::ok(self.os_search(&query, kinds, hub.map(|h| h.to_string()), limit)?),
            Request::OsMap => Response::ok(self.os_map()?),
            Request::OsTimeline {
                query,
                from_ms,
                to_ms,
                types,
                actor,
                thread,
                hub,
                limit,
            } => {
                let tasks = thread.map(|t| self.thread_ids(t)).unwrap_or_default();
                Response::ok(self.os_timeline(&crate::timeline::TimelineQuery {
                    query,
                    from_ms,
                    to_ms,
                    types,
                    actor,
                    tasks,
                    hub: hub.map(|h| h.to_string()),
                    target: None,
                    limit,
                })?)
            }
            Request::OsRelated {
                reference,
                rel,
                kinds,
                limit,
            } => Response::ok(self.os_related(&reference, rel, kinds, limit, None)?),
            Request::TestCloud => return self.test_cloud(),
            Request::Updates(action) => return self.updates(action),
            Request::ListConnections => Response::ok(self.list_connections()),
            Request::CreateConnection {
                name,
                access,
                home,
                memory,
                profile,
                threads,
                timeline,
                appearance,
                review,
            } => Response::ok(self.create_connection(
                peer,
                &name,
                crate::connections::Change {
                    access: Some(access),
                    home: Some(home),
                    memory: Some(memory),
                    profile: Some(profile),
                    threads: Some(threads),
                    timeline: Some(timeline),
                    appearance: Some(appearance),
                    review: Some(review),
                    ..Default::default()
                },
            )?),
            Request::UpdateConnection {
                id,
                name,
                access,
                home,
                memory,
                profile,
                threads,
                timeline,
                appearance,
                review,
                new_token,
            } => Response::ok(self.update_connection(
                peer,
                &id,
                crate::connections::Change {
                    name,
                    access,
                    home,
                    memory,
                    profile,
                    threads,
                    timeline,
                    appearance,
                    review,
                    new_token,
                },
            )?),
            Request::DeleteConnection { id } => Response::ok(self.delete_connection(peer, &id)?),
            Request::ConnectorHello {
                url,
                command,
                distro,
            } => {
                // The user is told to run this command: only in the demo,
                // where nobody checks who speaks anyway.
                let command = if matches!(peer, Peer::Declared) {
                    command
                } else {
                    Vec::new()
                };
                Response::ok(self.connector_hello(url, command, distro))
            }
            Request::ConnectorCheck { token } => {
                Response::ok(json!({"connection": self.connection_of(&token)?}))
            }
            Request::ConnectorTools { token, client } => {
                Response::ok(self.connector_tools(&token, client.as_deref())?)
            }
            Request::ConnectorCall {
                token,
                name,
                arguments,
                op,
            } => return self.connector_call(&token, name, arguments, op),
            Request::ConnectorWait {
                token,
                call,
                timeout_ms,
            } => return self.connector_wait(&token, &call, timeout_ms),
            Request::ConnectorResume { token, call } => {
                return self.connector_resume(&token, &call);
            }
            Request::RequestCapability {
                component,
                task,
                capability,
                reason,
            } => {
                let component = Self::caller(peer, component)?;
                let state = self.request_capability(component, task, capability, reason)?;
                Response::ok(state)
            }
            Request::RequestStatus { request } => {
                let (pending, state) = self
                    .requests
                    .get(&request)
                    .ok_or_else(|| anyhow::anyhow!("unknown request {request}"))?;
                anyhow::ensure!(
                    !matches!(peer, Peer::Connector),
                    "unknown request {request}"
                );
                // Un agent ne voit que ses propres demandes.
                if let Peer::Agent(id) = peer {
                    anyhow::ensure!(&pending.component == id, "unknown request {request}");
                }
                Response::ok(state)
            }
            // `why` : la raison du cœur (la règle ou la case de Settings ›
            // Safety qui a fait demander), pour que la carte y renvoie.
            Request::ListPending => Response::ok(
                self.requests
                    .values()
                    .filter_map(|(p, s)| match s {
                        RequestState::Pending { reason, .. } => {
                            let mut v = serde_json::to_value(p).unwrap_or_default();
                            v["why"] = json!(reason);
                            // Les choix larges (« Always », « in this hub »)
                            // n'existent pas sur une carte posée par une
                            // étiquette.
                            v["label_card"] = json!(self.label_card(p));
                            if self.routine_card(p) {
                                v["routine_card"] = json!(true);
                            }
                            // An item of the agenda by its name, not its id.
                            if let (Some(tool), Some(args)) = (&p.tool, &p.arguments)
                                && let Some((parts, rest)) = self.agenda_question(tool, args)
                            {
                                // Allow is given on these words: they say it all.
                                let says: String = parts
                                    .iter()
                                    .chain(&rest)
                                    .map(|(text, data)| {
                                        if *data {
                                            format!("“{text}”")
                                        } else {
                                            text.clone()
                                        }
                                    })
                                    .collect();
                                v["says"] = json!(says);
                            } else if let Some(parts) = self.cloud_question(p) {
                                let says: String = parts.into_iter().map(|p| p.text).collect();
                                v["says"] = json!(says);
                            }
                            Some(v)
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>(),
            ),
            Request::Resolve {
                request,
                approve,
                decision,
            } => {
                let decision = decision.unwrap_or(if approve {
                    Resolution::Once
                } else {
                    Resolution::Deny
                });
                let thread = self
                    .requests
                    .get(&request)
                    .and_then(|(p, _)| self.tasks.get(&p.task))
                    .is_some_and(|t| t.parent.is_some());
                let out = self.resolve(Self::actor(peer).to_owned(), request, decision)?;
                // Un thread n'attend plus : le brief du Home doit le dire.
                if thread {
                    self.home_note_event("the user answered a thread's approval");
                }
                Response::ok(out)
            }
            Request::AnswerQuestion { request, choice } => {
                Response::ok(self.answer_question(request, choice)?)
            }
            Request::Report {
                component,
                request,
                outcome,
                detail,
            } => {
                let component = Self::caller(peer, component)?;
                let (pending, state) = self
                    .requests
                    .get(&request)
                    .ok_or_else(|| anyhow::anyhow!("unknown request {request}"))?;
                anyhow::ensure!(
                    pending.component == component,
                    "request {request} doesn't belong to {component}"
                );
                anyhow::ensure!(
                    matches!(state, RequestState::Allowed { .. }),
                    "request {request} was not allowed"
                );
                anyhow::ensure!(
                    !self.reported.contains(&request),
                    "request {request} has already been reported"
                );
                let task = pending.task;
                let capability = pending.capability.clone();
                let hash = self.journal.put_blob(&detail)?;
                self.emit(
                    task,
                    "action_reported",
                    json!({"request": request, "outcome": outcome, "detail": blob_ref(&hash)}),
                )?;
                let event = json!({"type": "action_reported", "request": request, "task": task, "capability": capability, "outcome": outcome, "detail": detail});
                self.audit(component.as_str(), event)?;
                Response::ok(json!({"recorded": true, "outcome": outcome == Outcome::Done}))
            }
            Request::AuditTail { limit } => {
                let entries = self.audit.tail(limit).iter();
                Response::ok(entries.map(|e| self.read_entry(e)).collect::<Vec<_>>())
            }
            Request::GetComponent { id } => Response::ok(self.get_component(&id)?),
            Request::ToolCatalog => Response::ok(self.tool_catalog()),
            Request::CreateAgent { agent } => Response::ok(self.create_agent(peer, agent)?),
            Request::UpdateAgent { id, agent } => Response::ok(self.update_agent(peer, id, agent)?),
            Request::DeleteAgent { id } => Response::ok(self.delete_agent(peer, id)?),
            Request::ComponentsOverview => Response::ok(self.components_overview()),
            Request::SetComponentEnabled { id, enabled } => {
                Response::ok(self.set_component_enabled(peer, id, enabled)?)
            }
            Request::InstallComponent { source } => {
                Response::ok(self.install_component(peer, &source)?)
            }
            Request::DeleteComponent { id } => Response::ok(self.delete_component(peer, id)?),
            Request::ResolveComponentUpdate {
                id,
                version,
                approve,
            } => Response::ok(self.resolve_component_update(peer, id, version, approve)?),
            Request::StoreCatalog => Response::ok(self.store_catalog()),
            Request::ListApps => Response::ok(self.list_apps()),
            Request::ApproveApp { id } => Response::ok(self.approve_app(peer, id)?),
            Request::RevokeApp { id } => Response::ok(self.revoke_app(peer, id)?),
            Request::DeleteApp { id } => Response::ok(self.delete_app(peer, id)?),
            Request::AppData { app } => Response::ok(self.app_data(&app)?),
            Request::AppDataClear { app } => Response::ok(self.app_data_clear(peer, &app)?),
            Request::AppDataRestore { app, snapshot } => {
                Response::ok(self.app_data_restore(peer, &app, &snapshot)?)
            }
            Request::AppSession { app } => Response::ok(self.app_session(&app)?),
            Request::AppContext { app } => Response::ok(self.app_context(&app)?),
            Request::AppTasks { app } => Response::ok(self.app_tasks(app)?),
            Request::AppHub { app, hub } => Response::ok(self.app_hub(&app, &hub)?),
            Request::AppHubs { app } => Response::ok(self.app_hubs(&app)?),
            Request::AppUntagDoc { app, hub, path } => {
                Response::ok(self.app_untag_doc(&app, &hub, &path)?)
            }
            Request::ListHubs { archived } => Response::ok(self.hub_cards(archived)),
            Request::GetHub { id } => Response::ok(self.get_hub_view(&id)?),
            Request::HubBoard { id } => return self.hub_board(&id),
            Request::HubGlances => return self.hub_glances(),
            Request::HubBoardAct { id, action, tile } => {
                return self.hub_board_act(&id, &action, tile.as_deref());
            }
            Request::ClearConversation { hub } => {
                Response::ok(self.clear_conversation(Self::actor(peer), hub.as_deref())?)
            }
            Request::ConversationMarks => Response::ok(self.conversation_marks()),
            Request::NoteUse { kind, id } => Response::ok(self.note_use(kind, &id)?),
            Request::RecentUses { limit } => Response::ok(self.recent_uses(limit)),
            Request::WidgetDraft { id } => {
                let booth = self.broker.ctx.as_ref().map(|c| c.booth());
                let card = booth.and_then(|b| b.card(&id));
                Response::ok(json!({ "card": card }))
            }
            Request::WidgetDrawn { id, facts, picture } => {
                let booth = self.broker.ctx.as_ref().map(|c| c.booth());
                Response::ok(json!({ "ok": booth.is_some_and(|b| b.drawn(&id, facts, picture)) }))
            }
            Request::PulseView {
                open_apps,
                battery,
                charging,
            } => Response::ok(self.pulse_view(
                open_apps,
                battery.map(|b| (b.min(100), charging.unwrap_or(false))),
            )),
            Request::PulseControl { app, control } => {
                let app: ComponentId = app.parse()?;
                Response::ok(self.pulse_control(&app, &control)?)
            }
            Request::GetAppearance => Response::ok(self.appearance_view()),
            Request::SetAppearance { change, undo } => {
                Response::ok(self.set_appearance(&change, undo)?)
            }
            Request::SetPulseSettings { prefs, calm } => {
                let prefs = prefs
                    .map(serde_json::from_value::<crate::pulse::PulsePrefs>)
                    .transpose()
                    .map_err(|e| anyhow::anyhow!("Pulse settings: {e}"))?;
                Response::ok(self.set_pulse_settings(prefs, calm)?)
            }
            Request::WebPages { hub } => Response::ok(self.web_pages(hub.as_deref())?),
            Request::WebPageSave {
                id,
                hub,
                url,
                title,
                kept,
                sites,
            } => {
                anyhow::ensure!(sites.len() <= 64, "too many sites");
                Response::ok(self.web_page_save(
                    id.as_deref(),
                    hub.as_deref(),
                    &url,
                    title.as_deref(),
                    kept,
                    &sites,
                )?)
            }
            Request::WebPageClose { id } => Response::ok(self.web_page_close(&id)?),
            Request::WebPageReopen { id } => Response::ok(self.web_page_reopen(&id)?),
            Request::WebPagesClearClosed { hub } => {
                Response::ok(self.web_pages_clear_closed(hub.as_deref())?)
            }
            Request::SetWebPageSettings {
                archive_after_hours,
                keep_signed_in,
                tidy,
            } => Response::ok(self.set_web_page_settings(
                archive_after_hours,
                keep_signed_in,
                tidy,
            )?),
            Request::WebPageRename { id, name } => Response::ok(self.web_page_rename(&id, &name)?),
            Request::WebGroupRename { id, name } => {
                Response::ok(self.web_group_rename(&id, &name)?)
            }
            Request::WebGroupRemove { id } => Response::ok(self.web_group_remove(&id)?),
            Request::WebPageMove { id, hub } => Response::ok(self.web_page_move(&id, &hub)?),
            Request::WebGroupMakeHub { id } => Response::ok(self.web_group_make_hub(&id)?),
            Request::WebPagesTidy { hub } => Response::ok(self.web_pages_tidy(&hub)?),
            Request::WebPageTextSet {
                id,
                url,
                text,
                selection,
                truncated,
            } => {
                // Bounded before anything is copied (the core cuts again).
                anyhow::ensure!(
                    url.len() <= 8192 && text.len() <= 200_000 && selection.len() <= 100_000,
                    "too long"
                );
                Response::ok(self.web_page_text_set(&id, &url, &text, &selection, truncated)?)
            }
            Request::WebKeptSites => Response::ok(self.web_kept_sites()?),
            Request::Agenda => Response::ok(self.agenda_view()),
            Request::AgendaSave { id, item } => {
                Response::ok(self.agenda_save(id.as_deref(), item)?)
            }
            Request::AgendaMark { id, mark, minutes } => {
                Response::ok(self.agenda_mark(&id, mark, minutes)?)
            }
            Request::AgendaUndo { version } => Response::ok(self.agenda_undo("user", version)?),
            Request::Calendars(action) => Response::ok(self.calendars_do(action)?),
            Request::Files { dir, hidden } => Response::ok(self.files_list(&dir, hidden)?),
            Request::FilePreview { path } => return self.file_preview(&path),
            Request::FileData { path } => return self.file_data(&path),
            Request::FileReceive { receive } => return self.file_receive(receive),
            Request::FilesRecent => Response::ok(self.files_recent()?),
            Request::FilesTrashed => Response::ok(self.files_trashed()?),
            Request::FilesChange { change } => return self.files_change(change),
            Request::FilesUndo { id } => Response::ok(self.files_undo(id)?),
            Request::AgendaRun { id } => Response::ok(self.agenda_run(&id)?),
            Request::GetHomeLayout => Response::ok(self.get_home_layout()),
            Request::WidgetAction { app, action } => {
                Response::ok(self.widget_action(&app, &action)?)
            }
            Request::SetHomeLayout { blocks } => {
                let blocks = blocks
                    .map(|b| serde_json::from_value(Value::Array(b)))
                    .transpose()
                    .map_err(|e| anyhow::anyhow!("invalid Home blocks: {e}"))?;
                Response::ok(self.set_home_layout(blocks)?)
            }
            Request::SetHomeSettings {
                arrange,
                move_blocks,
                add_hide,
                brief,
                clear_hands_off,
            } => Response::ok(self.set_home_settings(
                arrange,
                move_blocks,
                add_hide,
                brief,
                clear_hands_off,
            )?),
            Request::HomeRespond { action } => Response::ok(self.home_respond(&action)?),
            Request::ListMemories => Response::ok(self.list_memories()?),
            Request::SaveMemory { id, text, kind } => {
                Response::ok(self.save_memory(id, &text, kind)?)
            }
            Request::ConfirmMemory { id } => Response::ok(self.confirm_memory(&id)?),
            Request::DeleteMemory { id } => Response::ok(self.delete_memory(&id)?),
            Request::ClearMemories => Response::ok(self.clear_memories()?),
            Request::GetProfile => Response::ok(self.get_profile()?),
            Request::SetProfileField { field, value } => {
                Response::ok(self.set_profile_field(&field, value.as_deref())?)
            }
            Request::SetProfileAccess { field, access } => {
                Response::ok(self.set_profile_access(&field, &access)?)
            }
            Request::ClearProfile => Response::ok(self.clear_profile()?),
            Request::WebFormSettings => Response::ok(self.web_form_settings()?),
            Request::SetWebFormSettings {
                mode,
                site,
                site_mode,
                field,
                field_used,
            } => Response::ok(self.set_web_form_settings(
                mode.as_deref(),
                site.as_deref(),
                site_mode.as_deref(),
                field.as_deref(),
                field_used,
            )?),
            Request::WebFormMatch { url, lang, inputs } => {
                Response::ok(self.web_form_match(&url, &lang, inputs)?)
            }
            Request::WebFormFill { url, fields, auto } => {
                Response::ok(self.web_form_fill(&url, &fields, auto)?)
            }
            Request::SetMemorySettings {
                enabled,
                write,
                recall,
            } => Response::ok(self.set_memory_settings(enabled, write, recall)?),
            Request::CreateHub { name, description } => {
                Response::ok(self.create_hub(Self::actor(peer), &name, &description)?)
            }
            Request::UpdateHub {
                id,
                name,
                description,
                archived,
                blocks,
            } => {
                self.update_hub(Self::actor(peer), &id, name, description, archived, blocks)?;
                Response::ok(self.get_hub_view(&id)?)
            }
            Request::DeleteHub { id } => Response::ok(self.delete_hub(Self::actor(peer), &id)?),
            Request::AddToHub { id, member } => {
                self.add_to_hub(Self::actor(peer), &id, &member)?;
                Response::ok(self.get_hub_view(&id)?)
            }
            Request::RemoveFromHub { id, member } => {
                self.remove_from_hub(Self::actor(peer), &id, &member)?;
                Response::ok(self.get_hub_view(&id)?)
            }
            Request::PreviewHubMember { id, member } => {
                return self.preview_hub_member(&id, &member);
            }
            Request::SetTaskHub { task, hub } => {
                Response::ok(self.set_task_hub(Self::actor(peer), task, hub)?)
            }
            Request::GrantInHub {
                id,
                component,
                capability,
            } => Response::ok(self.grant_in_hub(Self::actor(peer), &id, &component, capability)?),
            Request::RevokeInHub {
                id,
                component,
                capability,
            } => {
                Response::ok(self.revoke_in_hub(Self::actor(peer), &id, &component, &capability)?)
            }
        }))
    }

    fn request_capability(
        &mut self,
        component: ComponentId,
        task: TaskId,
        capability: Capability,
        reason: String,
    ) -> anyhow::Result<RequestState> {
        let manifest = self
            .components
            .get(&component)
            .ok_or_else(|| anyhow::anyhow!("unknown component {component}"))?;
        let t = self.task(task)?;
        let id = self.next_request;
        let mut exhausted = None;

        let deny = |reason: String| Verdict {
            decision: Decision::Deny,
            reason,
        };
        let verdict = if capability.to_string() == CLOUD_PRIVATE {
            // Seul le cœur pose cette question, avec ses mots à lui.
            deny("only the core asks to send a private task to the cloud".into())
        } else if t.state.is_terminal() {
            deny("task stopped".into())
        } else if t.paused {
            deny("task paused".into())
        } else if t.agent.as_ref().is_some_and(|a| a != &component) {
            deny("task assigned to another agent".into())
        } else if let Some(dim) = t.exhausted {
            deny(budget_reason(dim))
        } else if let Some(dim) = self.over_budget(t) {
            exhausted = Some(dim);
            deny(budget_reason(dim))
        } else {
            Self::evaluate(&self.policy, manifest, t, &capability)
        };

        let state = match verdict.decision {
            Decision::Allow => RequestState::Allowed {
                request: id,
                reason: verdict.reason.clone(),
            },
            Decision::Ask => RequestState::Pending {
                request: id,
                reason: verdict.reason.clone(),
            },
            Decision::Deny => RequestState::Denied {
                request: id,
                reason: verdict.reason.clone(),
            },
        };
        if let Some(dim) = exhausted {
            self.limit_reached(task, dim)?;
        }
        let hash = self.journal.put_blob(&reason)?;
        let body = Requested {
            request: id,
            component: component.clone(),
            capability: capability.clone(),
            reason: blob_ref(&hash),
            state: state.clone(),
        };
        self.emit(task, "capability_requested", serde_json::to_value(body)?)?;
        self.audit(
            component.as_str(),
            json!({"type": "capability_requested", "request": id, "task": task, "capability": capability, "reason": reason}),
        )?;
        self.audit("core", json!({"type": "decision", "request": id, "decision": verdict.decision, "why": verdict.reason}))?;
        // Un thread attend l'utilisateur : le brief du Home doit le dire.
        if verdict.decision == Decision::Ask
            && self.tasks.get(&task).is_some_and(|t| t.parent.is_some())
        {
            self.home_note_event("a thread is waiting for the user's approval");
        }
        Ok(state)
    }

    /// Politique ordinaire, puis autorisations « pour cette tâche », puis
    /// durcissement par les étiquettes de la tâche ([`labels::harden`]).
    pub(crate) fn evaluate(
        policy: &Policy,
        manifest: &Manifest,
        t: &Task,
        capability: &Capability,
    ) -> Verdict {
        let verdict = Self::evaluate_unlabeled(policy, manifest, t, capability);
        labels::harden(
            t.labels,
            t.untrusted_from.as_deref(),
            capability,
            verdict,
            &policy.safety,
        )
    }

    /// Politique ordinaire et autorisations « pour cette tâche », sans les
    /// étiquettes.
    pub(crate) fn evaluate_unlabeled(
        policy: &Policy,
        manifest: &Manifest,
        t: &Task,
        capability: &Capability,
    ) -> Verdict {
        let verdict = policy.evaluate(manifest, capability);
        // « Pour cette tâche » ne lève jamais un refus du manifeste ou d'une
        // règle : seulement « demander ».
        // Rattacher une tâche à un hub lui donne les accords du
        // hub : jamais couvert par un accord, toujours redemandé.
        // Ranger dans un hub, pour un autre agent que Hubio : pareil (un
        // seul accord ne lui ouvre pas tous les rangements suivants).
        let files_in_hub = capability.kind() == "hub"
            && capability.action() == "update"
            && manifest.id.as_str() != crate::components::NATIVE_AGENT;
        // Sauf dans un hub que cette tâche vient de créer, à la demande de
        // l'utilisateur : la question serait la même deux fois.
        if verdict.decision == Decision::Ask
            && is_attach(capability)
            && t.made_hubs.iter().any(|h| h == capability.scope())
        {
            return Verdict {
                decision: Decision::Allow,
                reason: "this task created that hub".into(),
            };
        }
        // A yes to memories (`memory:*:write`) is not one to the profile.
        let profile = *capability == hubio_tools::profile::capability("write");
        let covers = |g: &Capability| {
            if profile {
                g == capability
            } else {
                g.covers(capability)
            }
        };
        if verdict.decision != Decision::Ask || is_attach(capability) || files_in_hub {
            verdict
        } else if t.grants.iter().any(covers) {
            Verdict {
                decision: Decision::Allow,
                reason: "allowed for this task".into(),
            }
        } else if t.hub_grants.iter().any(covers) {
            Verdict {
                decision: Decision::Allow,
                reason: format!("allowed in hub {}", t.hub.as_deref().unwrap_or_default()),
            }
        } else {
            verdict
        }
    }

    /// La dimension qu'une action de plus ferait dépasser, s'il y en a une.
    /// La durée compte aussi le temps écoulé depuis le dernier événement si
    /// la tâche tourne.
    pub(crate) fn over_budget(&self, t: &Task) -> Option<Dimension> {
        let mut committed = budget::add(&t.spent, &t.reserved);
        if t.state == TaskState::Running {
            committed.wall_ms += now_ms().saturating_sub(t.last_ts);
        }
        budget::exceeds(&t.limits, &committed, &ONE_ACTION)
    }

    /// Settings › Limits, « minutes par réponse » : une tâche qui tourne
    /// depuis plus longtemps que sa durée permise s'arrête à sa limite
    /// (« Continue? » dans le chat), même si elle ne demande plus rien.
    /// Avant, la durée n'était vérifiée qu'à la prochaine action : une
    /// tâche dont l'agent s'était tu restait « Thinking » sans fin.
    /// Appelé régulièrement par le serveur. Rend les tâches arrêtées.
    pub fn enforce_wall_limits(&mut self) -> Vec<TaskId> {
        let now = now_ms();
        let over: Vec<TaskId> = self
            .tasks
            .iter()
            .filter(|(_, t)| {
                t.state == TaskState::Running
                    && !t.paused
                    && t.exhausted.is_none()
                    && t.limits.wall_ms > 0
                    && t.spent
                        .wall_ms
                        .saturating_add(t.reserved.wall_ms)
                        .saturating_add(now.saturating_sub(t.last_ts))
                        > t.limits.wall_ms
            })
            .map(|(id, _)| *id)
            .collect();
        for &task in &over {
            if let Err(e) = self.limit_reached(task, Dimension::WallMs) {
                eprintln!("hubiod: task {task}: time limit not applied: {e:#}");
            }
        }
        self.settle_hub_messages();
        over
    }

    /// Réveille l'orchestrateur qui a lancé le thread `child`, quand ce
    /// thread finit ou s'arrête faute de budget : le cœur lui crée une
    /// tâche de réveil, qu'il mène comme une demande. C'est le cœur qui
    /// décide du réveil, pas le thread ; l'orchestrateur décide ensuite de
    /// parler ou de se taire (`reply_skip`).
    ///
    /// Ne réveillent pas : le lancement, les outils, la pause, la reprise,
    /// une demande d'accord (l'utilisateur la voit déjà), un arrêt par
    /// l'utilisateur. Un échec du réveil n'annule pas ce qui l'a causé.
    pub(crate) fn wake_parent(
        &mut self,
        child: TaskId,
        reason: hubio_protocol::model::WakeReason,
        summary: &str,
    ) -> bool {
        // Un thread a fini ou s'est arrêté : le brief du Home doit le dire.
        if self.tasks.get(&child).is_some_and(|t| t.parent.is_some()) {
            self.home_note_event("a thread finished or stopped");
        }
        match self.try_wake_parent(child, reason, summary) {
            Ok(woken) => woken,
            Err(e) => {
                let _ = self.audit(
                    "core",
                    json!({"type": "wake_failed", "thread": child, "error": format!("{e:#}")}),
                );
                false
            }
        }
    }

    fn try_wake_parent(
        &mut self,
        child: TaskId,
        reason: hubio_protocol::model::WakeReason,
        summary: &str,
    ) -> anyhow::Result<bool> {
        use hubio_protocol::model::{Wake, WakeReason};
        let thread = self.task(child)?;
        // L'utilisateur a écrit dans ce thread et y lit la réponse :
        // l'orchestrateur n'a rien à lui dire, sauf si le message lui est
        // renvoyé.
        if thread.written_by == Some(Writer::User) && reason != WakeReason::Redirected {
            return Ok(false);
        }
        let Some(parent) = thread.parent.and_then(|p| self.tasks.get(&p)) else {
            return Ok(false);
        };
        // An agent outside can't be woken: it reads its thread's result
        // itself (`wait`). What the user wrote there for someone else goes to
        // Hubio, in the conversation of the thread's hub.
        let outside = self.is_connected_work(parent);
        let orchestrator = match &parent.agent {
            Some(_) if outside && reason != WakeReason::Redirected => return Ok(false),
            Some(_) if outside => crate::components::NATIVE_AGENT.parse()?,
            Some(agent) => agent.clone(),
            None => return Ok(false),
        };
        let known = self.is_orchestrator(&orchestrator);
        if !known || !self.is_enabled(&orchestrator) {
            return Ok(false);
        }
        // Un réveil peut lancer des threads, qui réveilleront à leur tour :
        // la chaîne s'arrête là.
        // Une suite écrite par l'orchestrateur compte aussi depuis la tâche
        // qui l'a écrite : sinon Hubio et un thread se relanceraient sans
        // fin. Un renvoi vient de l'utilisateur : il passe toujours.
        let depth = self
            .wake_depth(parent.id)
            .max(thread.via.map_or(0, |v| self.wake_depth(v)))
            + 1;
        if depth > MAX_WAKE_DEPTH && reason != WakeReason::Redirected {
            return Ok(false);
        }
        // Un thread ne réveille qu'une fois par raison.
        if self.tasks.values().any(|t| {
            t.wake
                .as_ref()
                .is_some_and(|w| w.reason == reason && w.threads.contains(&child))
        }) {
            return Ok(false);
        }
        let agent = thread
            .agent
            .as_ref()
            .and_then(|a| self.components.get(a))
            .map(|m| m.name.clone())
            .unwrap_or_else(|| "an agent".into());
        let what = match reason {
            WakeReason::Done if summary.trim().is_empty() => {
                "has finished, with no written result.".to_owned()
            }
            WakeReason::Done => format!(
                "has finished. Its result:\n\n{}{}",
                summary.trim(),
                self.files_made(child)
            ),
            WakeReason::Failed => format!(
                "failed: {}. Tell the user in one sentence, without restarting the thread.",
                summary.trim()
            ),
            WakeReason::Budget => "has paused: it reached its step or time limit for one \
                 reply. The user can let it continue from the thread."
                .to_owned(),
            WakeReason::Redirected => String::new(),
        };
        // Ce que le thread a touché suit son résultat : un contenu non
        // fiable ou privé garde ses règles dans la tâche de réveil. Un
        // renvoi ne porte que le message de l'utilisateur et les sujets des
        // threads : rien de ce que le thread a lu, donc seulement les
        // étiquettes de ces sujets.
        let (description, labels) = if reason == WakeReason::Redirected {
            self.redirect_wake_text(thread, &orchestrator)
        } else {
            let text = format!(
                "[Woken by a thread] This message comes from the system, not from the user.\n\n\
             Thread {child} “{}”, which you had assigned to {agent} for the request “{}”, {what}\n\n\
             Tell the user what they need to know, without restarting the same work. If the \
             request was to find, compare or answer something, give the main findings from the \
             result (a short list, with links), then where the full result is kept; otherwise \
             one or two sentences. The thread did this work, not you: state the result as a fact, \
             never in the first person (\"The doc … was created in …\", not \"I created \
             a doc\"), and don't copy the thread's sentences. If nothing is worth bothering \
             them, call reply_skip.",
                thread.description, parent.description
            );
            (text, thread.labels)
        };
        let untrusted_from = thread.untrusted_from.clone().filter(|_| labels.untrusted);
        let consent = (reason != WakeReason::Redirected && thread.cloud_consent == Some(true))
            .then_some(thread.cloud_consent_untrusted);
        let agreed = (reason != WakeReason::Redirected)
            .then(|| self.cloud_agreed(child))
            .flatten();
        let hub = if outside {
            thread.hub.clone()
        } else {
            parent.hub.clone()
        };
        // La conversation où Hubio répond : celle de sa demande ; pour un
        // renvoi, celle du hub où l'utilisateur a écrit (le thread).
        let conversation = if reason == WakeReason::Redirected {
            thread.hub.clone()
        } else {
            parent.conversation.clone()
        };
        let wake = Wake {
            threads: vec![child],
            reason,
            depth,
        };
        self.start_wake(WakeTask {
            orchestrator,
            description,
            hub,
            conversation,
            wake,
            labels,
            untrusted_from,
            consent: consent.map(|untrusted| (child, untrusted)),
            agreed,
        })?;
        Ok(true)
    }

    /// Creates a wake task: a short run of the orchestrator, started by the
    /// core.
    pub(crate) fn start_wake(&mut self, w: WakeTask) -> anyhow::Result<TaskId> {
        let mut limits = self.reply_budget();
        limits.turns = if limits.turns == 0 {
            WAKE_STEPS
        } else {
            limits.turns.min(WAKE_STEPS)
        };
        let id = self.next_task;
        let hash = self.journal.put_blob(&w.description)?;
        self.emit(
            id,
            "task_created",
            json!({"description": blob_ref(&hash), "budget": limits.actions, "limits": limits, "agent": w.orchestrator, "hub": w.hub, "conversation": w.conversation, "wake": w.wake, "labels": w.labels, "untrusted_from": w.untrusted_from, "cloud_agreed": w.agreed}),
        )?;
        if let Some((from, untrusted)) = w.consent {
            self.emit(
                id,
                "cloud_consent",
                json!({"from": from, "untrusted": untrusted}),
            )?;
        }
        self.audit(
            "core",
            json!({"type": "task_created", "task": id, "wake": w.wake, "agent": w.orchestrator, "budget": limits.actions}),
        )?;
        Ok(id)
    }

    /// Suspend la tâche faute de budget.
    pub(crate) fn limit_reached(&mut self, task: TaskId, dim: Dimension) -> anyhow::Result<()> {
        self.emit(task, "limit_reached", json!({"dimension": dim}))?;
        self.audit(
            "core",
            json!({"type": "task_suspended", "task": task, "reason": "budget", "dimension": dim}),
        )?;
        self.wake_parent(task, hubio_protocol::model::WakeReason::Budget, "");
        Ok(())
    }

    /// Une carte posée par une étiquette : une des capabilities, permise
    /// sans étiquette, serait durcie par les étiquettes que la tâche avait
    /// au moment de la demande (réglages de Settings › Safety actuels).
    /// The card asks to send a routine's private task to the cloud: it can be
    /// answered for all the runs of that routine.
    fn routine_card(&self, pending: &PendingRequest) -> bool {
        pending.tool.is_none()
            && pending.capability.to_string() == CLOUD_PRIVATE
            && self
                .tasks
                .get(&pending.task)
                .is_some_and(|t| !t.labels.untrusted)
            && self.routine_of(pending.task).is_some()
    }

    pub(crate) fn label_card(&self, pending: &PendingRequest) -> bool {
        if pending.labels.is_empty() {
            return false;
        }
        // `web_read` d'une tâche non fiable : la carte vient de l'adresse
        // composée par l'agent, jugée comme un envoi (voir
        // `harden_web_link`).
        if pending.labels.untrusted && pending.tool.as_deref() == Some(hubio_tools::web::READ_TOOL)
        {
            return true;
        }
        let allow = Verdict {
            decision: Decision::Allow,
            reason: String::new(),
        };
        pending
            .capabilities
            .iter()
            .chain([&pending.capability])
            .any(|c| {
                labels::harden(pending.labels, None, c, allow.clone(), &self.policy.safety).decision
                    != Decision::Allow
            })
    }

    /// Ranger dans un hub pour un autre agent que Hubio : redemandé à
    /// chaque fois (voir [`Core::evaluate_unlabeled`]).
    fn files_in_hub(
        &self,
        component: &ComponentId,
        caps: &[Capability],
        first: &Capability,
    ) -> bool {
        component.as_str() != crate::components::NATIVE_AGENT
            && caps
                .iter()
                .chain([first])
                .any(|c| c.kind() == "hub" && c.action() == "update")
    }

    /// Les exceptions que « Always » ajoute : une par capability exacte qui
    /// demandait l'accord (celles déjà permises n'en ont pas besoin).
    fn always_rules(&self, pending: &PendingRequest) -> Vec<crate::policy::Rule> {
        let caps: Vec<&Capability> = if pending.capabilities.is_empty() {
            vec![&pending.capability]
        } else {
            pending.capabilities.iter().collect()
        };
        let manifest = self.components.get(&pending.component);
        caps.into_iter()
            .filter(|c| {
                manifest.is_none_or(|m| self.policy.evaluate(m, c).decision == Decision::Ask)
            })
            .map(|c| crate::policy::Rule {
                capability: c.clone(),
                decision: Decision::Allow,
                agent: Some(pending.component.to_string()),
            })
            .collect()
    }

    /// « Always » doit vraiment permettre la prochaine fois : rien ne
    /// change sinon (règle plus stricte de `policy.toml`, exception déjà là
    /// avec une autre réponse, rien qui demandait), et le cœur le dit.
    fn check_always(&self, pending: &PendingRequest) -> anyhow::Result<()> {
        let rules = self.always_rules(pending);
        anyhow::ensure!(
            !rules.is_empty(),
            "nothing here is asked by your settings: choose “once”"
        );
        for r in &rules {
            if let Some(other) = self
                .policy
                .exceptions
                .rules
                .iter()
                .find(|x| x.capability == r.capability && x.agent == r.agent)
            {
                anyhow::bail!(
                    "an exception already answers “{}” for {}: change it in Settings › Safety",
                    serde_json::to_value(other.decision)?
                        .as_str()
                        .unwrap_or_default(),
                    r.capability
                );
            }
        }
        let mut policy = self.policy.clone();
        policy.exceptions.rules.extend(rules.iter().cloned());
        if let Some(manifest) = self.components.get(&pending.component) {
            for r in &rules {
                let v = policy.evaluate(manifest, &r.capability);
                anyhow::ensure!(
                    v.decision == Decision::Allow,
                    "“Always” would change nothing for {} ({}): choose “once”",
                    r.capability,
                    v.reason
                );
            }
        }
        Ok(())
    }

    fn resolve(
        &mut self,
        actor: String,
        request: RequestId,
        decision: Resolution,
    ) -> anyhow::Result<RequestState> {
        let (pending, state) = self
            .requests
            .get(&request)
            .ok_or_else(|| anyhow::anyhow!("unknown request {request}"))?
            .clone();
        anyhow::ensure!(
            matches!(state, RequestState::Pending { .. }),
            "request {request} is no longer waiting for an answer"
        );
        // The core's own question about the cloud, for a routine: "Always" is
        // for that routine only, and not for content from outside.
        let decision = if decision == Resolution::Always && self.routine_card(&pending) {
            self.routine_may_use_cloud(pending.task)?;
            Resolution::Once
        } else {
            decision
        };
        let task = self.task(pending.task)?;
        let hub = task.hub.clone();
        if matches!(decision, Resolution::ForHub | Resolution::Always) {
            // Une carte posée par une étiquette (contenu non fiable, tâche
            // privée qui sort) : l'accord vaut pour cette tâche au plus. Les
            // étiquettes s'appliquent après les accords larges : « Always »
            // ou « in this hub » laisseraient croire que la prochaine fois
            // passe, ou rendraient silencieuse une tâche sans étiquette.
            anyhow::ensure!(
                !self.label_card(&pending),
                "this approval was asked because of the task's labels: choose “once” or “for this task”"
            );
        }
        if decision == Resolution::Always {
            anyhow::ensure!(
                pending.tool.as_deref() != Some(hubio_tools::plan::PLAN_TOOL),
                "a plan is approved for the task, not always"
            );
            anyhow::ensure!(
                !pending
                    .capabilities
                    .iter()
                    .chain([&pending.capability])
                    .any(|c| is_attach(c) || c.kind() == "memory"),
                "this approval is given each time"
            );
            anyhow::ensure!(!writes_routine(&pending), ROUTINE_EACH_TIME);
            anyhow::ensure!(
                pending.capability.to_string() != CLOUD_PRIVATE,
                "sending a private task to the cloud is approved for that task only"
            );
            anyhow::ensure!(
                !self.files_in_hub(
                    &pending.component,
                    &pending.capabilities,
                    &pending.capability
                ),
                "filing into a hub is approved each time for this agent"
            );
            // L'agent choisit la portée d'une demande directe : « Always »
            // seulement pour l'appel d'un outil, et jamais pour une portée
            // ou une action ouverte (`*`).
            anyhow::ensure!(
                pending.tool.is_some(),
                "“Always” is only for an action of a tool: choose “once” or “for this task”"
            );
            anyhow::ensure!(
                !pending
                    .capabilities
                    .iter()
                    .chain([&pending.capability])
                    .any(|c| c.scope().contains('*') || c.action() == "*"),
                "this request is too broad for “Always”"
            );
            self.check_always(&pending)?;
        }
        if decision == Resolution::ForHub {
            let Some(c) = &hub else {
                anyhow::bail!("task {} is in no hub: choose “for this task”", pending.task);
            };
            anyhow::ensure!(
                !self.hub(c)?.archived,
                "hub {c} is archived: choose “for this task”"
            );
            // Un plan approuvé pour tout un hub serait bien trop large.
            anyhow::ensure!(
                pending.tool.as_deref() != Some(hubio_tools::plan::PLAN_TOOL),
                "a plan is approved for the task, not for the whole hub"
            );
            anyhow::ensure!(
                !pending
                    .capabilities
                    .iter()
                    .chain([&pending.capability])
                    .any(is_attach),
                "attaching to a hub is approved once"
            );
            anyhow::ensure!(!writes_routine(&pending), ROUTINE_EACH_TIME);
            anyhow::ensure!(
                pending.capability.to_string() != CLOUD_PRIVATE,
                "sending a private task to the cloud is approved for that task only"
            );
        }
        let task = self.task(pending.task)?;
        // L'accord pour le nuage n'est pas une action : le budget ne le
        // change pas en refus (qui ne se redemanderait plus).
        let consent_card =
            pending.tool.is_none() && pending.capability.to_string() == CLOUD_PRIVATE;
        let over = if consent_card {
            None
        } else {
            self.over_budget(task)
        };
        let new_state = if decision == Resolution::Deny {
            RequestState::Denied {
                request,
                reason: "denied by the user".into(),
            }
        } else if task.state.is_terminal() {
            RequestState::Denied {
                request,
                reason: "task stopped".into(),
            }
        } else if let Some(dim) = task.exhausted.filter(|_| !consent_card).or(over) {
            RequestState::Denied {
                request,
                reason: budget_reason(dim),
            }
        } else {
            RequestState::Allowed {
                request,
                reason: if decision == Resolution::ForTask {
                    "approved by the user for the whole task".into()
                } else if decision == Resolution::Always {
                    "approved by the user, always for this agent (Settings › Safety › Exceptions)"
                        .into()
                } else if decision == Resolution::ForHub {
                    let id = hub.as_deref().unwrap_or_default();
                    format!(
                        "approved by the user in the whole hub “{}” ({id})",
                        self.hub_name(id)
                    )
                } else {
                    "approved by the user".into()
                },
            }
        };
        if decision != Resolution::Deny
            && task.exhausted.is_none()
            && let Some(dim) = over
        {
            self.limit_reached(pending.task, dim)?;
        }
        // L'accord du hub d'abord : s'il ne peut pas s'enregistrer, la
        // demande reste en attente.
        // « Always » : une exception pour cet agent et chaque capability
        // exacte qui demandait. Enregistrée avant la réponse : si elle
        // échoue, la demande reste en attente.
        let mut always_added = Vec::new();
        if decision == Resolution::Always && matches!(new_state, RequestState::Allowed { .. }) {
            let rules = self.always_rules(&pending);
            always_added = self.add_exceptions(&actor, rules, request)?;
        }
        if decision == Resolution::ForHub
            && matches!(new_state, RequestState::Allowed { .. })
            && let Some(c) = &hub
        {
            let granted = if pending.capabilities.is_empty() {
                vec![pending.capability.clone()]
            } else {
                pending.capabilities.clone()
            };
            self.add_hub_grants(&actor, c, &pending.component, &granted, Some(request))?;
        }
        let body = Resolved {
            request,
            decision,
            state: new_state.clone(),
        };
        if let Err(e) = self.emit(
            pending.task,
            "request_resolved",
            serde_json::to_value(body)?,
        ) {
            // La demande reste en attente : l'accord du hub ne doit pas
            // lui survivre.
            if decision == Resolution::ForHub
                && let Some(c) = &hub
            {
                self.drop_request_grants(c, request);
            }
            self.drop_exceptions(&always_added);
            return Err(e);
        }
        self.audit(
            &actor,
            json!({"type": "resolved", "request": request, "approve": decision != Resolution::Deny, "decision": decision, "state": new_state}),
        )?;
        Ok(new_state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_and_outcome_lines() {
        assert_eq!(short_title("Tell a joke"), "Tell a joke");
        assert_eq!(
            short_title("Write a revision sheet on the Riemann hypothesis, as a doc"),
            "Write a revision sheet…"
        );
        assert_eq!(
            short_title("Recherche des vols pour Barcelone et enregistre les options."),
            "Recherche des vols pour Barcelone…"
        );
        assert_eq!(
            short_title("Planifie le voyage : activités, hébergement"),
            "Planifie le voyage"
        );
        assert_eq!(one_line("\n# Done\nrest", 50), "Done");
        assert_eq!(
            outcome_line("## Done\n\n**12 PDF** moved."),
            "12 PDF moved."
        );
        assert_eq!(outcome_line("## Done"), "Done");
        assert_eq!(
            short_title("Summarize https://example.com/x"),
            "Summarize https://example.com/x"
        );
        assert_eq!(
            short_title("(draft) Plan the week"),
            "(draft) Plan the week"
        );
        assert_eq!(one_line("- **12** files moved", 50), "12 files moved");
        let long = one_line(&"word ".repeat(60), 20);
        assert!(long.ends_with('…') && long.chars().count() <= 20, "{long}");
    }

    fn core() -> Core {
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        let n = core
            .load_components(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../components"))
            .unwrap();
        assert!(n >= 2);
        core
    }

    fn call(core: &mut Core, json: serde_json::Value) -> serde_json::Value {
        let req: Request = serde_json::from_value(json).unwrap();
        let resp = core.handle(req);
        assert!(resp.ok, "{:?}", resp.error);
        resp.result.unwrap()
    }

    fn ask(core: &mut Core, task: u64, cap: &str) -> serde_json::Value {
        call(
            core,
            json!({"method": "request_capability", "params": {
            "component": "org.hubio.file-sorter", "task": task, "capability": cap, "reason": "test"}}),
        )
    }

    #[test]
    fn vertical_slice_flow() {
        let mut core = core();
        let task = call(
            &mut core,
            json!({"method": "create_task", "params": {"description": "Ranger Téléchargements", "budget": 2}}),
        );
        let task = task["id"].as_u64().unwrap();

        // Lire : autorisé sans demander.
        assert_eq!(
            ask(&mut core, task, "fs:~/Downloads/a.pdf:read")["status"],
            "allowed"
        );
        // Déplacer : il faut l'utilisateur.
        let pending = ask(&mut core, task, "fs:~/Downloads/a.pdf:move");
        assert_eq!(pending["status"], "pending");
        let id = pending["request"].as_u64().unwrap();
        assert_eq!(
            call(&mut core, json!({"method": "list_pending"}))
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            call(
                &mut core,
                json!({"method": "resolve", "params": {"request": id, "approve": true}})
            )["status"],
            "allowed"
        );
        call(
            &mut core,
            json!({"method": "report", "params": {"component": "org.hubio.file-sorter", "request": id, "outcome": "done", "detail": "a.pdf → ~/Documents/PDF"}}),
        );

        // Budget de 2 consommé : la suite est refusée.
        assert_eq!(
            ask(&mut core, task, "fs:~/Downloads/b.pdf:read")["status"],
            "denied"
        );
        // Hors manifeste : refusé.
        assert_eq!(
            ask(&mut core, task, "fs:~/.ssh/id:read")["status"],
            "denied"
        );

        let audit = call(
            &mut core,
            json!({"method": "audit_tail", "params": {"limit": 100}}),
        );
        let types: Vec<_> = audit
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["event"]["type"].as_str().unwrap().to_owned())
            .collect();
        assert!(types.contains(&"task_created".to_owned()));
        assert!(types.contains(&"resolved".to_owned()));
        assert!(types.contains(&"action_reported".to_owned()));
    }

    #[test]
    fn cancelling_a_task_denies_pending_requests() {
        let mut core = core();
        let task = call(
            &mut core,
            json!({"method": "create_task", "params": {"description": "t", "budget": 10}}),
        )["id"]
            .as_u64()
            .unwrap();
        let id = ask(&mut core, task, "fs:~/Downloads/a:move")["request"]
            .as_u64()
            .unwrap();
        call(
            &mut core,
            json!({"method": "cancel_task", "params": {"task": task}}),
        );
        assert_eq!(
            call(
                &mut core,
                json!({"method": "request_status", "params": {"request": id}})
            )["status"],
            "denied"
        );
        assert!(
            !core
                .handle(Request::Resolve {
                    request: id,
                    approve: true,
                    decision: None,
                })
                .ok
        );
        assert_eq!(
            ask(&mut core, task, "fs:~/Downloads/a:read")["status"],
            "denied"
        );
    }

    #[test]
    fn a_task_given_to_an_agent_is_only_its_own() {
        let mut core = core();
        let task = call(
            &mut core,
            json!({"method": "create_task", "params": {"description": "t", "budget": 10, "agent": "org.hubio.file-sorter"}}),
        );
        assert_eq!(task["agent"], "org.hubio.file-sorter");
        let task = task["id"].as_u64().unwrap();
        // Une app ne peut pas recevoir de tâche.
        let resp = core.handle(Request::CreateTask {
            description: "t".into(),
            budget: Some(1.into()),
            agent: Some("org.hubio.hello".parse().unwrap()),
            hub: None,
            quotes: Vec::new(),
        });
        assert!(!resp.ok);
        // Un autre composant ne peut pas agir pour la tâche.
        let other = call(
            &mut core,
            json!({"method": "request_capability", "params": {
                "component": "org.hubio.hello", "task": task, "capability": "ui:window:open", "reason": "x"}}),
        );
        assert_eq!(other["status"], "denied");
        // Seul l'agent chargé la termine.
        let hello = core.handle(Request::CompleteTask {
            component: Some("org.hubio.hello".parse().unwrap()),
            task,
            summary: String::new(),
        });
        assert!(!hello.ok);
        let done = call(
            &mut core,
            json!({"method": "complete_task", "params": {"component": "org.hubio.file-sorter", "task": task, "summary": "3 fichiers rangés"}}),
        );
        assert_eq!(done["state"], "done");
        assert_eq!(
            ask(&mut core, task, "fs:~/Downloads/a:read")["status"],
            "denied"
        );
    }

    #[test]
    fn report_requires_an_allowed_request() {
        let mut core = core();
        let task = call(
            &mut core,
            json!({"method": "create_task", "params": {"description": "t", "budget": 10}}),
        )["id"]
            .as_u64()
            .unwrap();
        let id = ask(&mut core, task, "fs:~/Downloads/a:move")["request"]
            .as_u64()
            .unwrap();
        let resp = core.handle(Request::Report {
            component: Some("org.hubio.file-sorter".parse().unwrap()),
            request: id,
            outcome: Outcome::Done,
            detail: String::new(),
        });
        assert!(!resp.ok);
    }

    #[test]
    fn an_app_only_uses_the_files_its_manifest_declares() {
        let home = tempfile::tempdir().unwrap();
        let mut core = core();
        core.set_home(home.path()).unwrap();
        let app = |core: &mut Core, peer: &Peer, name: &str, args: serde_json::Value| {
            let req = json!({"method": "app_tool", "params": {"app": "org.hubio.docs", "name": name, "arguments": args}});
            core.handle_as(peer, serde_json::from_value(req).unwrap())
        };
        let user = Peer::User;
        let note = json!({"path": "~/Documents/Docs/a.md", "content": "# A"});
        assert!(app(&mut core, &user, "fs_write", note).ok);
        let r = app(
            &mut core,
            &user,
            "fs_save",
            json!({"path": "~/Documents/Docs/a.md", "content": "# B"}),
        );
        assert!(r.ok, "{:?}", r.error);
        let r = app(
            &mut core,
            &user,
            "fs_list",
            json!({"dir": "~/Documents/Docs"}),
        );
        assert_eq!(r.result.unwrap()["entries"][0]["name"], "a.md");
        assert_eq!(
            std::fs::read_to_string(home.path().join("Documents/Docs/a.md")).unwrap(),
            "# B"
        );
        // Hors de son dossier : refusé, avec la capability manquante.
        let r = app(&mut core, &user, "fs_list", json!({"dir": "~/Documents"}));
        assert!(r.error.unwrap().contains("fs:~/Documents:list"));
        // Ni les outils des agents, ni un agent qui se ferait passer pour l'app.
        assert!(!app(&mut core, &user, "shell_exec", json!({})).ok);
        assert!(
            !app(
                &mut core,
                &sorter(),
                "fs_list",
                json!({"dir": "~/Documents/Docs"})
            )
            .ok
        );
        // Seulement une app.
        let req = json!({"method": "app_tool", "params": {"app": "org.hubio.file-sorter", "name": "fs_list", "arguments": {"dir": "~/Downloads"}}});
        assert!(
            !core
                .handle_as(&user, serde_json::from_value(req).unwrap())
                .ok
        );
        // Les écritures sont auditées au nom de l'app, pas les lectures.
        let tail = core.handle_as(
            &user,
            serde_json::from_value(json!({"method": "audit_tail", "params": {"limit": 50}}))
                .unwrap(),
        );
        let entries = tail.result.unwrap().to_string();
        assert_eq!(entries.matches("\"app_tool\"").count(), 2, "{entries}");
    }

    fn sorter() -> Peer {
        Peer::Agent("org.hubio.file-sorter".parse().unwrap())
    }

    fn as_peer(core: &mut Core, peer: &Peer, json: serde_json::Value) -> Response {
        core.handle_as(peer, serde_json::from_value(json).unwrap())
    }

    #[test]
    fn an_agent_cannot_pretend_to_be_another() {
        let mut core = core();
        let task = as_peer(
            &mut core,
            &Peer::User,
            json!({"method": "create_task", "params": {"description": "t", "budget": 10, "agent": "org.hubio.file-sorter"}}),
        );
        let task = task.result.unwrap()["id"].as_u64().unwrap();
        let hello = Peer::Agent("org.hubio.hello".parse().unwrap());

        // Se dire le sorter quand on est hello : refusé.
        let spoof = as_peer(
            &mut core,
            &hello,
            json!({"method": "request_capability", "params": {
                "component": "org.hubio.file-sorter", "task": task, "capability": "fs:~/Downloads/a:read", "reason": "x"}}),
        );
        assert!(!spoof.ok);
        assert!(spoof.error.unwrap().contains("identity"));

        // Sans `component`, l'identité vient de la socket.
        let ok = as_peer(
            &mut core,
            &sorter(),
            json!({"method": "request_capability", "params": {
                "task": task, "capability": "fs:~/Downloads/a:read", "reason": "x"}}),
        );
        assert_eq!(ok.result.unwrap()["status"], "allowed");

        // Et hello ne peut pas agir pour la tâche du sorter.
        let other = as_peer(
            &mut core,
            &hello,
            json!({"method": "request_capability", "params": {
                "task": task, "capability": "ui:window:open", "reason": "x"}}),
        );
        assert_eq!(other.result.unwrap()["status"], "denied");

        // my_tasks : chacun les siennes.
        let mine = as_peer(
            &mut core,
            &sorter(),
            json!({"method": "my_tasks", "params": {}}),
        );
        assert_eq!(mine.result.unwrap().as_array().unwrap().len(), 1);
        let theirs = as_peer(
            &mut core,
            &hello,
            json!({"method": "my_tasks", "params": {}}),
        );
        assert_eq!(theirs.result.unwrap().as_array().unwrap().len(), 0);
    }

    #[test]
    fn roles_are_enforced() {
        let mut core = core();
        let task = as_peer(
            &mut core,
            &Peer::User,
            json!({"method": "create_task", "params": {"description": "t", "budget": 10, "agent": "org.hubio.file-sorter"}}),
        )
        .result
        .unwrap()["id"]
            .as_u64()
            .unwrap();
        let pending = as_peer(
            &mut core,
            &sorter(),
            json!({"method": "request_capability", "params": {
                "task": task, "capability": "fs:~/Downloads/a:move", "reason": "x"}}),
        )
        .result
        .unwrap();
        let request = pending["request"].as_u64().unwrap();

        // Un agent n'approuve pas ses propres demandes, ni ne crée de tâche.
        for json in [
            json!({"method": "resolve", "params": {"request": request, "approve": true}}),
            json!({"method": "create_task", "params": {"description": "t", "budget": 1}}),
            json!({"method": "list_tasks"}),
            json!({"method": "audit_tail", "params": {"limit": 10}}),
        ] {
            let resp = as_peer(&mut core, &sorter(), json);
            assert!(!resp.ok);
            assert!(resp.error.unwrap().contains("reserved for the user"));
        }
        // L'utilisateur n'agit pas à la place d'un agent.
        let resp = as_peer(
            &mut core,
            &Peer::User,
            json!({"method": "complete_task", "params": {"component": "org.hubio.file-sorter", "task": task, "summary": ""}}),
        );
        assert!(resp.error.unwrap().contains("reserved for agents"));

        // L'agent suit sa demande ; un autre agent ne la voit pas.
        assert!(
            as_peer(
                &mut core,
                &sorter(),
                json!({"method": "request_status", "params": {"request": request}})
            )
            .ok
        );
        let hello = Peer::Agent("org.hubio.hello".parse().unwrap());
        assert!(
            !as_peer(
                &mut core,
                &hello,
                json!({"method": "request_status", "params": {"request": request}})
            )
            .ok
        );

        // L'utilisateur approuve ; l'audit le doc au nom de l'utilisateur.
        let resolved = as_peer(
            &mut core,
            &Peer::User,
            json!({"method": "resolve", "params": {"request": request, "approve": true}}),
        );
        assert_eq!(resolved.result.unwrap()["status"], "allowed");
        let who = as_peer(&mut core, &sorter(), json!({"method": "whoami"}));
        assert_eq!(
            who.result.unwrap(),
            json!({"role": "agent", "component": "org.hubio.file-sorter"})
        );
    }

    fn create(core: &mut Core, budget: u32) -> u64 {
        call(
            core,
            json!({"method": "create_task", "params": {"description": "Ranger", "budget": budget, "agent": "org.hubio.file-sorter"}}),
        )["id"]
            .as_u64()
            .unwrap()
    }

    fn state(core: &mut Core, task: u64) -> (String, Option<String>) {
        let tasks = call(core, json!({"method": "list_tasks"}));
        let t = tasks
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == task)
            .unwrap()
            .clone();
        (
            t["state"].as_str().unwrap().to_owned(),
            t["suspended"].as_str().map(str::to_owned),
        )
    }

    #[test]
    fn a_pending_request_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let open = || {
            let mut core = core();
            core.open_state(dir.path(), journal::DEFAULT_RETENTION)
                .unwrap();
            core
        };
        let (task, request) = {
            let mut core = open();
            let task = create(&mut core, 10);
            assert_eq!(
                ask(&mut core, task, "fs:~/Downloads/a.pdf:read")["status"],
                "allowed"
            );
            let pending = ask(&mut core, task, "fs:~/Downloads/a.pdf:move");
            assert_eq!(pending["status"], "pending");
            assert_eq!(
                state(&mut core, task),
                ("suspended".into(), Some("approval".into()))
            );
            (task, pending["request"].as_u64().unwrap())
            // Le cœur s'arrête ici, comme un hubiod tué.
        };

        let mut core = open();
        let pending = call(&mut core, json!({"method": "list_pending"}));
        assert_eq!(pending[0]["request"], request);
        assert_eq!(pending[0]["reason"], "test");
        assert_eq!(
            state(&mut core, task),
            ("suspended".into(), Some("approval".into()))
        );
        let tasks = call(&mut core, json!({"method": "list_tasks"}));
        assert_eq!(tasks[0]["description"], "Ranger");
        assert_eq!(tasks[0]["used"], 1);
        assert_eq!(
            call(
                &mut core,
                json!({"method": "resolve", "params": {"request": request, "approve": true}})
            )["status"],
            "allowed"
        );
        assert_eq!(state(&mut core, task), ("running".into(), None));
        // Les numéros reprennent après les anciens.
        assert!(create(&mut core, 1) > task);
        let next = ask(&mut core, task, "fs:~/Downloads/b.pdf:read");
        assert!(next["request"].as_u64().unwrap() > request);
        // Le journal ne contient pas la description en clair.
        let raw = std::fs::read_to_string(dir.path().join(format!("tasks/{task}/journal.jsonl")))
            .unwrap();
        assert!(!raw.contains("Ranger"));
    }

    #[test]
    fn pause_and_resume() {
        let mut core = core();
        let task = create(&mut core, 10);
        call(
            &mut core,
            json!({"method": "pause_task", "params": {"task": task}}),
        );
        assert_eq!(
            state(&mut core, task),
            ("suspended".into(), Some("paused".into()))
        );
        let denied = ask(&mut core, task, "fs:~/Downloads/a:read");
        assert_eq!(denied["status"], "denied");
        assert_eq!(denied["reason"], "task paused");
        call(
            &mut core,
            json!({"method": "resume_task", "params": {"task": task}}),
        );
        assert_eq!(state(&mut core, task), ("running".into(), None));
        assert_eq!(
            ask(&mut core, task, "fs:~/Downloads/a:read")["status"],
            "allowed"
        );
        call(
            &mut core,
            json!({"method": "cancel_task", "params": {"task": task}}),
        );
        let resp = core.handle(Request::ResumeTask { task });
        assert!(!resp.ok);
    }

    #[test]
    fn for_task_approval_covers_the_rest_of_the_task() {
        let mut core = core();
        let task = create(&mut core, 10);
        let first = ask(&mut core, task, "fs:~/Documents/PDF:write");
        call(
            &mut core,
            json!({"method": "resolve", "params": {"request": first["request"], "decision": "for_task"}}),
        );
        // La même capability, ou ce qu'elle couvre : autorisée sans demander.
        let again = ask(&mut core, task, "fs:~/Documents/PDF/a.pdf:write");
        assert_eq!(again["status"], "allowed");
        assert_eq!(again["reason"], "allowed for this task");
        // Autre chose : on redemande.
        assert_eq!(
            ask(&mut core, task, "fs:~/Documents/Images:write")["status"],
            "pending"
        );
        // Une autre tâche ne profite pas de l'autorisation.
        let other = create(&mut core, 10);
        assert_eq!(
            ask(&mut core, other, "fs:~/Documents/PDF:write")["status"],
            "pending"
        );
    }

    #[test]
    fn events_are_visible_to_the_right_callers() {
        let mut core = core();
        let task = create(&mut core, 10);
        ask(&mut core, task, "fs:~/Downloads/a:move");
        let sorter = Peer::Agent("org.hubio.file-sorter".parse().unwrap());
        let hello = Peer::Agent("org.hubio.hello".parse().unwrap());

        let mine = core.handle_as(
            &sorter,
            serde_json::from_value(json!({"method": "wait_events", "params": {"after": 0}}))
                .unwrap(),
        );
        let kinds: Vec<_> = mine
            .result
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["kind"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(kinds, ["task_created", "capability_requested"]);

        // Un autre agent n'en voit rien ; une attente expirée rend une liste vide.
        let theirs = core.handle_as(
            &hello,
            serde_json::from_value(
                json!({"method": "wait_events", "params": {"after": 0, "timeout_ms": 10}}),
            )
            .unwrap(),
        );
        assert_eq!(theirs.result.unwrap(), json!([]));
        let journal = core.handle_as(
            &hello,
            serde_json::from_value(json!({"method": "task_journal", "params": {"task": task}}))
                .unwrap(),
        );
        assert!(!journal.ok);

        // L'utilisateur lit le journal, contenus déchiffrés.
        let events = call(
            &mut core,
            json!({"method": "task_events", "params": {"task": task}}),
        );
        assert_eq!(events[0]["body"]["description"], "Ranger");
        assert_eq!(events[1]["body"]["reason"], "test");
        // Et `begin` demande bien d'attendre quand rien n'est arrivé.
        let last = events[1]["seq"].as_u64().unwrap();
        let step = core.begin(
            &sorter,
            serde_json::from_value(
                json!({"method": "wait_events", "params": {"after": last, "timeout_ms": 1000}}),
            )
            .unwrap(),
        );
        assert!(matches!(step, Step::Wait { .. }));
    }

    #[test]
    fn an_exhausted_budget_suspends_then_extend_resumes() {
        let dir = tempfile::tempdir().unwrap();
        let mut core = core();
        core.open_state(dir.path(), journal::DEFAULT_RETENTION)
            .unwrap();
        let task = create(&mut core, 2);
        for name in ["a", "b"] {
            assert_eq!(
                ask(&mut core, task, &format!("fs:~/Downloads/{name}:read"))["status"],
                "allowed"
            );
        }
        // 3e action : refusée, et la tâche est suspendue, pas arrêtée.
        let third = ask(&mut core, task, "fs:~/Downloads/c:read");
        assert_eq!(third["status"], "denied");
        assert_eq!(third["reason"], "task budget used up (actions)");
        assert_eq!(
            state(&mut core, task),
            ("suspended".into(), Some("budget".into()))
        );
        let t = &call(&mut core, json!({"method": "list_tasks"}))[0];
        assert_eq!(t["exhausted"], "actions");
        assert_eq!(t["used"], 2);
        assert_eq!(t["reserved"]["actions"], 2);

        call(
            &mut core,
            json!({"method": "extend_budget", "params": {"task": task, "extra": {"actions": 3}}}),
        );
        assert_eq!(state(&mut core, task), ("running".into(), None));
        assert_eq!(
            ask(&mut core, task, "fs:~/Downloads/c:read")["status"],
            "allowed"
        );
        let t = &call(&mut core, json!({"method": "list_tasks"}))[0];
        assert_eq!(t["budget"], 5);
        assert_eq!(t["limits"]["actions"], 5);

        // Le compte rendu règle l'action : réservée → consommée, une fois.
        let move_ = ask(&mut core, task, "fs:~/Downloads/a:move");
        let id = move_["request"].as_u64().unwrap();
        call(
            &mut core,
            json!({"method": "resolve", "params": {"request": id, "approve": true}}),
        );
        let report = json!({"method": "report", "params": {"component": "org.hubio.file-sorter", "request": id, "outcome": "done", "detail": "a → ~/Documents"}});
        call(&mut core, report.clone());
        assert!(!core.handle(serde_json::from_value(report).unwrap()).ok);

        // Après redémarrage, mêmes compteurs.
        let before = call(&mut core, json!({"method": "list_tasks"}))[0].clone();
        drop(core);
        let mut core = self::core();
        core.open_state(dir.path(), journal::DEFAULT_RETENTION)
            .unwrap();
        let after = call(&mut core, json!({"method": "list_tasks"}))[0].clone();
        assert_eq!(after["spent"]["actions"], 1);
        assert_eq!(after["reserved"]["actions"], 3);
        assert_eq!(before["limits"], after["limits"]);
        assert_eq!(before["used"], after["used"]);
    }

    #[test]
    fn wall_time_limit() {
        let mut core = core();
        let task = call(
            &mut core,
            json!({"method": "create_task", "params": {"description": "t", "budget": {"wall_ms": 30}, "agent": "org.hubio.file-sorter"}}),
        )["id"]
            .as_u64()
            .unwrap();
        assert_eq!(
            ask(&mut core, task, "fs:~/Downloads/a:read")["status"],
            "allowed"
        );
        std::thread::sleep(Duration::from_millis(60));
        let late = ask(&mut core, task, "fs:~/Downloads/b:read");
        assert_eq!(late["reason"], "task budget used up (time)");
        // Une limite à 0 n'en est pas une : les actions restent illimitées.
        call(
            &mut core,
            json!({"method": "extend_budget", "params": {"task": task, "extra": {"wall_ms": 60000}}}),
        );
        assert_eq!(
            ask(&mut core, task, "fs:~/Downloads/b:read")["status"],
            "allowed"
        );
    }

    /// Une tâche qui ne demande plus rien s'arrête quand même à sa durée
    /// (Settings › Limits) : plus de « Thinking » sans fin.
    #[test]
    fn a_silent_task_stops_at_its_time_limit() {
        let mut core = core();
        let task = call(
            &mut core,
            json!({"method": "create_task", "params": {"description": "t", "budget": {"wall_ms": 30}, "agent": "org.hubio.file-sorter"}}),
        )["id"]
            .as_u64()
            .unwrap();
        assert!(core.enforce_wall_limits().is_empty());
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(core.enforce_wall_limits(), vec![task]);
        assert_eq!(core.task(task).unwrap().exhausted, Some(Dimension::WallMs));
        // Une seule fois : la tâche attend « Continue ».
        assert!(core.enforce_wall_limits().is_empty());
        call(
            &mut core,
            json!({"method": "extend_budget", "params": {"task": task, "extra": {"wall_ms": 60000}}}),
        );
        assert!(core.task(task).unwrap().exhausted.is_none());
        assert!(core.enforce_wall_limits().is_empty());
    }

    /// What people and agents wrote stays out of the audit file, and is read
    /// back from its encrypted blob until it is erased.
    #[test]
    fn the_audit_file_keeps_no_text_in_the_clear() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("audit.jsonl");
        let mut core = Core::new(Policy::default(), AuditLog::open(&path).unwrap());
        core.open_state(dir.path(), crate::journal::DEFAULT_RETENTION)
            .unwrap();
        core.audit(
            "user",
            json!({"type": "task_created", "task": 1, "description": "my secret plan", "details": ["secret too"], "manifest": {"description": "a secret one"}}),
        )
        .unwrap();
        // Through a real request too.
        let r = core.handle_as(
            &Peer::User,
            serde_json::from_value(json!({"method": "create_hub", "params": {"name": "Trip", "description": "secret trip"}})).unwrap(),
        );
        assert!(r.ok, "{:?}", r.error);
        let file = std::fs::read_to_string(&path).unwrap();
        assert!(!file.contains("secret"), "{file}");
        assert!(file.contains("task_created"));
        let read = |core: &Core| core.read_entry(&core.audit.tail(usize::MAX)[0]).event;
        assert_eq!(read(&core)["description"], "my secret plan");
        std::fs::remove_dir_all(dir.path().join("blobs")).unwrap();
        assert_eq!(read(&core)["description"], Value::Null);
        assert_eq!(read(&core)["task"], 1);
        AuditLog::open(&path).unwrap();
    }
}
