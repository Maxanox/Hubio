//! Messages entre le cœur et ses clients (shell, agents, services).
//!
//! Transport du prototype : une socket Unix, une ligne JSON par message, une
//! réponse par requête, dans l'ordre. La spec de référence est `wit/hubio.wit` ;
//! ces types la suivent à la main en attendant de passer à WIT + Wasmtime.
//!
//! Exemple :
//! ```json
//! {"method":"request_capability","params":{"component":"org.hubio.file-sorter","task":1,"capability":"fs:~/Downloads/a.pdf:move","reason":"ranger a.pdf"}}
//! {"ok":true,"result":{"status":"pending","request":1,"reason":"défaut pour l'action « move »"}}
//! ```

use hubio_manifest::{Capability, ComponentId};
use serde::{Deserialize, Serialize};

pub type TaskId = u64;
pub type RequestId = u64;
/// Identifiant d'un hub, choisi par le cœur à partir de son nom
/// (`voyage-lisbonne`) et stable même si le hub est renommé.
pub type HubId = String;
/// Numéro d'événement, unique et croissant pour tout le cœur.
pub type Seq = u64;

/// Un événement du journal d'une tâche. Le journal suffit à reconstruire
/// l'état du cœur après un redémarrage, et plus tard l'état de la boucle d'un
/// agent. Les contenus écrits par l'utilisateur ou un agent sont des
/// références `{"$blob": "<empreinte>"}` sur le disque ; le cœur les remplace
/// par le texte pour qui a le droit de lire la tâche.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaskEvent {
    pub seq: Seq,
    pub ts_ms: u64,
    pub task: TaskId,
    /// `task_created`, `capability_requested`, `request_resolved`,
    /// `action_reported`, `suspended`, `resumed`, `task_completed`,
    /// `task_cancelled`, `task_failed`.
    pub kind: String,
    /// Clé d'idempotence d'une opération d'agent (à venir avec le courtier).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub op: Option<String>,
    pub body: serde_json::Value,
}

/// Un budget, ou une consommation : même forme. Pour une limite, 0 veut dire
/// « pas de limite sur cette dimension ».
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Budget {
    /// Actions autorisées (appels d'outils, capabilities exercées).
    pub actions: u32,
    /// Appels de modèle.
    pub turns: u32,
    /// Tokens, entrée et sortie.
    pub tokens: u64,
    /// Coût estimé, en millionièmes d'euro.
    pub cost_micro: u64,
    /// Durée passée en état `running`, en millisecondes.
    pub wall_ms: u64,
}

/// Le budget d'une nouvelle tâche : un nombre (= des actions, l'ancienne
/// forme) ou un [`Budget`] complet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum BudgetSpec {
    Actions(u32),
    Full(Budget),
}

impl From<u32> for BudgetSpec {
    fn from(actions: u32) -> Self {
        Self::Actions(actions)
    }
}

impl From<BudgetSpec> for Budget {
    fn from(spec: BudgetSpec) -> Self {
        match spec {
            BudgetSpec::Actions(actions) => Budget {
                actions,
                ..Budget::default()
            },
            BudgetSpec::Full(budget) => budget,
        }
    }
}

/// What an item of the agenda is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgendaKind {
    /// Something to do or to be reminded of; it stays until it is done.
    Todo,
    /// Something that happens at a time.
    Event,
    /// Something Hubio does by itself on a schedule.
    Routine,
}

impl AgendaKind {
    /// The first letter of an item's id, so that a tool call says by itself
    /// whether it touches a routine.
    pub fn letter(self) -> char {
        match self {
            Self::Todo => 't',
            Self::Event => 'e',
            Self::Routine => 'r',
        }
    }

    /// The kind an id (`t12`) says; `None` if it is not an id.
    pub fn of(id: &str) -> Option<Self> {
        let kind = match id.chars().next()? {
            't' => Self::Todo,
            'e' => Self::Event,
            'r' => Self::Routine,
            _ => return None,
        };
        let number = &id[1..];
        (!number.is_empty() && number.len() < 12 && number.bytes().all(|b| b.is_ascii_digit()))
            .then_some(kind)
    }
}

/// How often an item of the agenda comes back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgendaRepeat {
    Daily,
    /// Monday to Friday.
    Weekdays,
    Weekly,
    Monthly,
    Yearly,
}

/// What the user does with an item of the agenda.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgendaMark {
    Done,
    NotDone,
    /// Remind again in a few minutes.
    Snooze,
    /// Seen: it leaves Pulse, and stays in the agenda.
    Dismiss,
    Delete,
    Pause,
    Resume,
}

/// An item of the agenda as it is written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgendaDraft {
    pub kind: AgendaKind,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hub: Option<HubId>,
    /// When, in ms since 1970; for a whole day, the start of the local day.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub all_day: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<AgendaRepeat>,
    /// A routine's request to Hubio.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// A routine that may send what it reads of the user's files to the cloud
    /// model without asking each time. Only the user says so.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cloud: bool,
    /// A timer: something to do at a time, that Pulse counts down to, and
    /// that leaves no trace once it has rung.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub timer: bool,
}

/// The calendars the user has elsewhere, shown in the agenda (module
/// `calendars` of the core).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum CalendarAction {
    /// What takes place, in those that are shown.
    Events,
    /// An iCalendar address (`https://`, `webcal://`), or a file `~/….ics`.
    Add {
        source: String,
    },
    Change {
        id: String,
        /// Empty: the name the calendar gives itself.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hidden: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        remind: Option<bool>,
    },
    /// Read it again now.
    Read {
        id: String,
    },
    Remove {
        id: String,
    },
    /// Undo `remove`.
    Restore {
        id: String,
    },
}

/// What the user does to their files (`files_change`). Paths are `~/…`;
/// `names`: things of the trash, as `files_trashed` gives them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum FileChange {
    Rename {
        path: String,
        name: String,
    },
    Move {
        paths: Vec<String>,
        to: String,
    },
    Copy {
        paths: Vec<String>,
        to: String,
    },
    NewFolder {
        dir: String,
        name: String,
    },
    /// The user wrote in a text file (`modified_ms`: what they had read; if
    /// it changed since, nothing is written). A new file: `modified_ms` 0.
    Write {
        path: String,
        text: String,
        modified_ms: u64,
    },
    /// A line at the end of the quick notes (a doc), under the day's own
    /// heading (`day`, in the user's words).
    Note {
        text: String,
        day: String,
    },
    /// A box of a to-do list ticked where a doc is only shown: the `nth` of
    /// the doc (from 0), which says `text` (its line, after the box).
    Tick {
        path: String,
        nth: usize,
        text: String,
        done: bool,
    },
    /// To Hubio's trash: nothing is erased.
    Trash {
        paths: Vec<String>,
    },
    Restore {
        names: Vec<String>,
    },
    /// For good: this one can't be undone.
    Erase {
        names: Vec<String>,
    },
}

/// A file that comes from the Web, piece by piece, into `~/Downloads`
/// (`file_receive`): for the shell only, never for a page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum FileReceive {
    /// The answer gives the `id` the other steps take, and the `name` kept.
    Start {
        name: String,
        from: String,
        /// A picture of the screen the user took: with their pictures.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        screenshot: bool,
        /// A picture the user put in a doc: beside their docs.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        in_doc: bool,
    },
    /// `data`: base64.
    Data {
        id: u64,
        data: String,
    },
    /// Whole: the answer gives its `path`.
    End {
        id: u64,
    },
    Cancel {
        id: u64,
    },
}

impl FileChange {
    pub fn action(&self) -> &'static str {
        match self {
            FileChange::Rename { .. } => "rename",
            FileChange::Move { .. } => "move",
            FileChange::Copy { .. } => "copy",
            FileChange::NewFolder { .. } => "new_folder",
            FileChange::Write { .. } => "write",
            FileChange::Note { .. } => "note",
            FileChange::Trash { .. } => "trash",
            FileChange::Restore { .. } => "restore",
            FileChange::Erase { .. } => "erase",
            FileChange::Tick { .. } => "tick",
        }
    }
}

/// Étiquettes de flux d'information. Elles ne font que s'ajouter à une
/// tâche ; seul l'utilisateur peut en lever une (`relabel_task`). Les règles
/// qui s'en servent sont dans `hubio-core` (module `labels`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Labels {
    /// Ne doit pas sortir de la machine.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub private: bool,
    /// Contenu que l'utilisateur n'a ni écrit ni validé.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub untrusted: bool,
}

impl Labels {
    pub fn union(self, other: Labels) -> Labels {
        Labels {
            private: self.private || other.private,
            untrusted: self.untrusted || other.untrusted,
        }
    }

    /// `self` sans les étiquettes de `other`.
    pub fn minus(self, other: Labels) -> Labels {
        Labels {
            private: self.private && !other.private,
            untrusted: self.untrusted && !other.untrusted,
        }
    }

    pub fn is_empty(self) -> bool {
        !self.private && !self.untrusted
    }
}

/// Résultat d'un outil exécuté par le cœur.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolOutput {
    /// Pour le modèle : en général un objet JSON sérialisé.
    pub content: String,
    pub is_error: bool,
    /// Coupé à 16 Kio.
    pub truncated: bool,
    /// Étiquettes de ce que l'outil a lu.
    #[serde(default)]
    pub labels: Labels,
    /// What the tool drew (a PNG in base64), for a model that sees. Given
    /// once, with the first answer: the journal does not keep it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
}

/// Réponse à `call_tool`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum ToolState {
    /// Exécuté (avec succès ou non : voir `output.is_error`).
    Done { output: ToolOutput },
    /// Attend l'utilisateur. Rappeler `call_tool` avec le même `op` après
    /// la réponse (voir `wait_events`).
    Pending { request: RequestId, reason: String },
    /// Refusé. `request` vaut 0 quand le refus est temporaire (tâche en
    /// pause, budget épuisé) : l'appel n'est pas enregistré et pourra être
    /// refait avec le même `op` une fois la tâche relancée.
    Denied { request: RequestId, reason: String },
    /// Outil inconnu ou arguments hors schéma ; le texte est fait pour le modèle.
    Invalid { message: String },
    /// Le cœur s'est arrêté pendant l'exécution d'une écriture : on ne sait
    /// pas si elle a eu lieu.
    Indeterminate { message: String },
}

/// Réponse de l'utilisateur à une demande.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Resolution {
    Deny,
    /// Pour cette demande seulement.
    Once,
    /// Pour cette demande, et pour la même capability (ou ce qu'elle couvre)
    /// jusqu'à la fin de la tâche. Un refus d'une règle reste un refus.
    ForTask,
    /// Pour cette demande, et pour le même agent et la même capability (ou
    /// ce qu'elle couvre) dans tout le hub de la tâche : ses autres
    /// tâches et ses threads, présents et à venir. La tâche doit être dans
    /// un hub. Comme `for_task`, ne lève jamais un refus.
    ForHub,
    /// Pour cette demande, et toujours : une exception de Settings › Safety
    /// pour cet agent et cette capability exacte (retirable depuis la
    /// liste). Jamais sur une carte posée par une étiquette : les étiquettes
    /// s'appliquent après les exceptions, qui ne lèvent jamais un refus.
    Always,
}

/// Ce qu'un hub peut contenir.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MemberKind {
    /// Un fichier ou un dossier sous `~` (`~/Documents/Lisbonne/vol.pdf`).
    File,
    /// A doc: a Markdown file of `~/Documents/Docs`, that the Docs app
    /// opens. Hubs saved before the rename say `note`.
    #[serde(alias = "note")]
    Doc,
    /// Une app (`org.hubio.docs`).
    App,
    /// Une vue d'une app : `<app>#<vue>` (`org.hubio.docs#list`).
    View,
    /// Un agent (`org.hubio.file-sorter`).
    Agent,
}

/// Un membre d'un hub : quoi, et lequel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HubMember {
    pub kind: MemberKind,
    pub target: String,
}

/// Ce que montre un bloc de la vue d'ensemble d'un hub.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BlockKind {
    /// Un membre du hub (`member` dit lequel) : l'aperçu d'un doc, le
    /// contenu d'un dossier, une app ou une vue à ouvrir, un agent.
    Member,
    /// Les fichiers et docs du hub, en liste.
    Resources,
    /// Les tâches et threads du hub, avec leurs accords.
    Threads,
    /// Les agents du hub et ce qu'ils y font.
    Agents,
    /// Les apps et vues du hub, à ouvrir.
    Apps,
    /// What is planned in this hub, and a line to add something.
    Agenda,
    /// The pages of its Web tab.
    Web,
    /// The next things to do of a doc that is a to-do list (`member`).
    Steps,
    /// What a budget says (`member`): planned, spent, left.
    Figures,
    /// How the rows of a table are shared between a few answers (`member`).
    States,
    /// A figure followed in a table (`member`), day after day.
    Trend,
    /// The prices of a table side by side (`member`): quotes, flats.
    Offers,
    /// The date this hub goes to, and what comes before it.
    Next,
    /// A widget Hubio made for this hub (`card` says which).
    Card,
}

/// La place d'un bloc dans la grille de la vue d'ensemble.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BlockSize {
    /// Une colonne, une rangée.
    #[default]
    Small,
    /// Deux colonnes, une rangée.
    Wide,
    /// Une colonne, deux rangées.
    Tall,
    /// Deux colonnes, deux rangées.
    Large,
}

/// Un bloc de la vue d'ensemble d'un hub : une donnée, pas du code. Le
/// cadre de confiance (l'interface du shell) sait dessiner chaque sorte.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HubBlock {
    pub kind: BlockKind,
    /// Pour `member` : le membre montré.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member: Option<HubMember>,
    /// For `card`: which one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<String>,
    #[serde(default)]
    pub size: BlockSize,
}

/// Qui a le droit d'appeler une méthode.
///
/// Dans l'image, le cœur sait qui l'appelle sans le demander : il lit
/// l'identité du pair de la socket (SO_PEERCRED, puis l'unité systemd du
/// processus). Une méthode de l'utilisateur appelée par un agent est
/// refusée, et inversement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Audience {
    /// Tout appelant identifié.
    Any,
    /// Le shell, au nom de l'utilisateur.
    User,
    /// Un agent, pour ses propres tâches.
    Agent,
    /// `hubio-mcpd`, for the agents that connect from outside.
    Connector,
}

/// What an agent that connects from outside may do (Settings › Connected
/// agents). Settings › Safety still decides about each action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionAccess {
    /// Search, open and read.
    Read,
    /// Also change things, with the same approvals as Hubio.
    Full,
}

const fn yes() -> bool {
    true
}

/// How far a connected agent goes into something of Hubio's own: its Home, its
/// memory, the user's profile, its threads, the timeline, the look. Off unless the user turns it on for this agent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OwnAccess {
    #[default]
    Off,
    Read,
    /// Read and change. Counts as `Read` for an agent that only reads.
    Write,
}

/// Ce que l'utilisateur ouvre, pour la page Home (« reprendre »).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UseKind {
    /// Une app Hubio (identifiant de composant).
    App,
    /// Une app Linux du système (identifiant donné par le compositeur).
    Native,
    /// Un hub.
    Hub,
    /// Un outil du système : une page de l'OS (`settings`, `agents`…).
    Tool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Request {
    Ping,
    /// Qui le cœur pense que vous êtes (rôle et composant).
    Whoami,
    /// Composants connus du cœur (lus depuis leurs `hubio.toml`).
    ListComponents,
    /// Une demande de l'utilisateur, confiée à un agent (le seul qui pourra
    /// agir pour elle). Sans `budget`, elle a celui d'une réponse
    /// (Settings › Limits) : c'est le cas normal depuis la décision 31.
    CreateTask {
        description: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        budget: Option<BudgetSpec>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent: Option<ComponentId>,
        /// Le hub où la tâche travaille ; ses threads en héritent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hub: Option<HubId>,
        /// The tasks whose replies the user quotes in the description (a
        /// passage selected in the conversation, as Markdown `>` lines):
        /// the new task starts with their labels.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        quotes: Vec<TaskId>,
    },
    /// L'agent chargé d'une tâche la déclare terminée.
    ///
    /// Le champ `component` des méthodes d'agent ne sert qu'en mode
    /// développement (`hubiod --identity declared`). Sinon l'identité vient
    /// de la socket, et un `component` différent de l'appelant est refusé.
    CompleteTask {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        component: Option<ComponentId>,
        task: TaskId,
        summary: String,
    },
    /// L'agent renonce à sa tâche (le modèle ne répond plus, trop
    /// d'erreurs) : elle passe en échec, avec la raison montrée à
    /// l'utilisateur.
    FailTask {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        component: Option<ComponentId>,
        task: TaskId,
        reason: String,
    },
    /// L'arrêt est possible à tout moment : les demandes en attente sont refusées.
    CancelTask {
        task: TaskId,
    },
    ListTasks,
    /// L'utilisateur écrit dans un thread : le cœur crée une suite du
    /// thread (une tâche `follows`), confiée au même agent, qui reprend le
    /// travail avec ce message. Si le message vise un autre sujet, l'agent
    /// le renvoie à l'orchestrateur (`thread_redirect`).
    WriteToThread {
        thread: TaskId,
        text: String,
    },
    /// The user has opened a thread (`thread`: its first task, or one of
    /// its turns): what it did so far is read. Thread lists show a dot on a
    /// thread with something newer.
    MarkThreadSeen {
        thread: TaskId,
    },
    /// La conversation du hub d'une demande faite à l'appelant : ses
    /// demandes précédentes dans le même hub et leurs réponses. Le cœur
    /// omet la réponse d'une tâche non fiable et reporte sur la tâche les
    /// étiquettes (privé) des réponses qu'il rend.
    HubHistory {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        component: Option<ComponentId>,
        task: TaskId,
    },
    /// For an agent that draws something (an app, a widget, the Home): how
    /// Hubio looks and the user's style notes (`{"style": "…" | null}`).
    AgentStyle {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        component: Option<ComponentId>,
        /// The task it is for: an agent outside may be behind it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        task: Option<TaskId>,
    },
    /// Les tâches confiées à l'appelant (un agent), quel que soit leur état.
    MyTasks {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        component: Option<ComponentId>,
    },
    /// Le journal d'une de ses tâches, pour un agent qui reprend son travail.
    TaskJournal {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        component: Option<ComponentId>,
        task: TaskId,
        #[serde(default)]
        after: Seq,
        #[serde(default = "default_limit")]
        limit: usize,
    },
    /// Attente longue : les événements après `after` des tâches visibles par
    /// l'appelant (les siennes pour un agent, toutes pour l'utilisateur).
    /// Rend une liste vide si rien n'arrive avant `timeout_ms`. Remplace
    /// l'interrogation répétée de `request_status`.
    WaitEvents {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        component: Option<ComponentId>,
        #[serde(default)]
        after: Seq,
        #[serde(default)]
        timeout_ms: u32,
    },
    /// Le journal lisible d'une tâche, pour l'utilisateur.
    TaskEvents {
        task: TaskId,
        #[serde(default)]
        after: Seq,
        #[serde(default = "default_limit")]
        limit: usize,
    },
    /// Waits (up to `timeout_ms`) for anything new: a journal event past
    /// `after`, or more text in a reply being written (`live`, the count of
    /// the last answer). Gives `{seq, live, texts: {task: text}}`: the text
    /// so far of each reply being written.
    WaitChanges {
        #[serde(default)]
        after: Seq,
        #[serde(default)]
        live: u64,
        #[serde(default)]
        timeout_ms: u32,
    },
    /// Le fil d'une tâche, pour l'interface : le journal traduit en
    /// événements typés (crate `hubio-agent-events`, inspirée d'AG-UI). Rend
    /// `{"events": [...], "last": seq}` ; repasser `last` en `after` pour
    /// la suite. Avec `timeout_ms`, attend qu'il se passe quelque chose.
    TaskStream {
        task: TaskId,
        #[serde(default)]
        after: Seq,
        /// Événements du journal traduits au plus, par appel.
        #[serde(default = "default_limit")]
        limit: usize,
        #[serde(default)]
        timeout_ms: u32,
    },
    /// Lève des étiquettes d'une tâche. Acte explicite de l'utilisateur,
    /// avec une raison, journalisé (`label_removed`) et audité. Jamais
    /// accessible à un agent. Rend la tâche.
    RelabelTask {
        task: TaskId,
        remove: Labels,
        reason: String,
    },
    /// Défait les écritures d'une tâche, de la plus récente à la plus
    /// ancienne (événements `undone`), ou seulement celle de l'opération
    /// `op` (voir `list_changes`). La tâche doit être arrêtée ou en pause.
    /// Rend un message par écriture.
    UndoTask {
        task: TaskId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        op: Option<String>,
    },
    /// Les écritures qu'on peut défaire dans un thread (`thread` : une de
    /// ses tâches), tour par tour, dans l'ordre où elles ont été faites :
    /// la tâche, l'opération, l'outil, comment la défaire, et si elle l'a
    /// déjà été.
    ListChanges {
        thread: TaskId,
    },
    /// Suspend une tâche (réversible) : ses demandes sont refusées tant
    /// qu'elle est en pause.
    PauseTask {
        task: TaskId,
    },
    ResumeTask {
        task: TaskId,
    },
    /// Laisse continuer une réponse qui a fait une pause à sa limite (pas
    /// ou durée) : ses limites grandissent d'une réponse de plus
    /// (Settings › Limits).
    ContinueTask {
        task: TaskId,
    },
    /// Les threads : chacun est la conversation de l'utilisateur et de
    /// Hubio avec un sous-agent (décision 31), du plus récent au plus ancien.
    ListThreads,
    /// Ce qu'un agent a fait dans un thread (`thread` : sa tâche de départ)
    /// ou, sans `thread`, dans la conversation de Hubio : les entrées de
    /// l'audit de ses tours, les plus récentes en dernier.
    ThreadActivity {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread: Option<TaskId>,
        #[serde(default = "default_limit")]
        limit: usize,
    },
    /// Ajoute `extra` aux limites de la tâche. Une tâche suspendue faute de
    /// budget repart si ses limites le permettent à nouveau.
    ExtendBudget {
        task: TaskId,
        extra: Budget,
    },
    /// Les outils que l'agent peut appeler pour cette tâche. La liste est
    /// figée au premier appel (de `list_tools` ou `call_tool`).
    ListTools {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        component: Option<ComponentId>,
        task: TaskId,
    },
    /// Le cœur exécute un outil pour l'agent, après vérification des droits.
    /// `op` est la clé d'idempotence choisie par l'agent, unique dans la
    /// tâche : rappeler avec le même `op` ne refait jamais l'action, et rend
    /// le résultat enregistré.
    CallTool {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        component: Option<ComponentId>,
        task: TaskId,
        op: String,
        name: String,
        #[serde(default)]
        arguments: serde_json::Value,
        /// Montré à l'utilisateur dans la demande d'approbation.
        #[serde(default)]
        reason: String,
    },
    /// Une app (sa fenêtre, par le shell) appelle un outil de fichiers pour
    /// l'utilisateur. Le cœur vérifie que chaque capability exigée par
    /// l'appel est déclarée dans le `hubio.toml` de l'app : ce que l'app
    /// déclare, l'utilisateur l'a accordé en l'installant. Pas de tâche ni de
    /// budget : c'est l'utilisateur qui agit, dans l'app. Audité au nom de
    /// l'app. Outils : ceux de `Registry::for_apps` (fichiers et `fs_save`).
    AppTool {
        app: ComponentId,
        name: String,
        #[serde(default)]
        arguments: serde_json::Value,
        /// L'app est ouverte comme vue de ce hub (table `[hub]` de son
        /// manifeste) : ses droits sont réduits aux ressources du hub dont
        /// elle ouvre le type. Un doc créé par `fs_write` y est rangée.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hub: Option<String>,
    },
    /// Un appel de modèle, relayé par le cœur vers `hubio-modeld`. Rend un
    /// [`crate::model::ModelState`].
    InvokeModel {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        component: Option<ComponentId>,
        #[serde(flatten)]
        request: crate::model::ModelRequest,
    },
    /// Obsolète (remplacé par `call_tool`) : un composant demande à exercer
    /// une capability et agit lui-même.
    RequestCapability {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        component: Option<ComponentId>,
        task: TaskId,
        capability: Capability,
        reason: String,
    },
    /// Où en est une demande (pour un agent qui attend une approbation).
    RequestStatus {
        request: RequestId,
    },
    /// Demandes qui attendent l'utilisateur.
    ListPending,
    /// L'utilisateur approuve ou refuse une demande. `decision` l'emporte
    /// sur `approve` (gardé pour compatibilité : `true` = `once`).
    Resolve {
        request: RequestId,
        #[serde(default)]
        approve: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        decision: Option<Resolution>,
    },
    /// L'utilisateur répond à la question d'un agent (`ask_user`) :
    /// `choice` est le rang du choix retenu.
    AnswerQuestion {
        request: RequestId,
        choice: u32,
    },
    /// Un composant rend compte d'une action faite (ou ratée) après autorisation.
    Report {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        component: Option<ComponentId>,
        request: RequestId,
        outcome: Outcome,
        detail: String,
    },
    /// Dernières entrées du journal d'audit.
    AuditTail {
        limit: usize,
    },
    /// Un composant en détail : manifeste, instructions (`AGENTS.md` d'un
    /// agent déclaratif), et s'il est modifiable (agent de l'utilisateur).
    GetComponent {
        id: ComponentId,
    },
    /// Les outils du cœur, pour composer un agent.
    ToolCatalog,
    /// Crée un agent déclaratif de l'utilisateur. Le cœur choisit son
    /// identifiant (`user.<nom>`) et l'écrit dans le dossier des agents de
    /// l'utilisateur.
    CreateAgent {
        agent: AgentDraft,
    },
    /// Remplace un agent de l'utilisateur (jamais un agent du système).
    UpdateAgent {
        id: ComponentId,
        agent: AgentDraft,
    },
    /// Supprime un agent de l'utilisateur sans tâche en cours. Son
    /// historique reste dans le journal.
    DeleteAgent {
        id: ComponentId,
    },
    /// Les apps (du système et générées), avec l'état de leurs droits :
    /// chaque droit, son explication, s'il est accordé.
    ListApps,
    /// L'utilisateur accorde à une app générée les droits que son manifeste
    /// demande. Audité (`app_approved`).
    ApproveApp {
        id: ComponentId,
    },
    /// Retire les droits accordés à une app générée.
    RevokeApp {
        id: ComponentId,
    },
    /// Supprime une app générée (jamais une app du système).
    DeleteApp {
        id: ComponentId,
    },
    /// Les données propres d'une app (clé-valeur, base SQLite) : espace
    /// utilisé, copies quotidiennes.
    AppData {
        app: ComponentId,
    },
    /// Efface les données propres d'une app. Audité (`app_data_cleared`).
    AppDataClear {
        app: ComponentId,
    },
    /// Remet les données d'une app telles qu'une copie quotidienne
    /// (`snapshot`, l'`id` rendu par `app_data`). Audité.
    AppDataRestore {
        app: ComponentId,
        snapshot: String,
    },
    /// Pour le pont d'une fenêtre d'app : les droits accordés à l'app.
    AppSession {
        app: ComponentId,
    },
    /// Ce que l'utilisateur regarde dans une app (document, sélection), tel
    /// que l'app l'a dit (`context_set`) : pour la pastille de Hubio.
    AppContext {
        app: ComponentId,
    },
    /// Les threads, pour une app qui détient `task:*:read` (par son pont).
    AppTasks {
        app: ComponentId,
    },
    /// Pour le pont d'une app ouverte comme vue d'un hub : le nom du hub et
    /// ses ressources que l'app ouvre (types de sa table `[hub]`).
    AppHub {
        app: ComponentId,
        hub: String,
    },
    /// Pour le pont d'une app ouverte seule : les hubs qui rangent des
    /// ressources qu'elle ouvre, avec ces ressources (l'app Docs y voit à
    /// quel hub appartient chaque doc).
    AppHubs {
        app: ComponentId,
    },
    /// Pour le pont d'une app ouverte comme vue d'un hub (qui ouvre les
    /// docs) : retirer l'étiquette du hub d'un doc (rien n'est effacé).
    AppUntagDoc {
        app: ComponentId,
        hub: String,
        path: String,
    },
    /// Tous les composants (apps, agents, services) avec leur origine, leur
    /// état et ce qu'ils fournissent, plus l'état des services du système.
    ComponentsOverview,
    /// Activer ou désactiver un composant (un désactivé reste installé).
    SetComponentEnabled {
        id: ComponentId,
        enabled: bool,
    },
    /// Installer, ou mettre à jour (version plus grande), un composant
    /// depuis un dossier sous `~` qui contient son `hubio.toml`.
    InstallComponent {
        source: String,
    },
    /// Supprimer un composant de l'utilisateur.
    DeleteComponent {
        id: ComponentId,
    },
    /// Accepter ou refuser la mise à jour en attente d'un agent ou d'un
    /// service installé, qui demande plus de droits que la version en place.
    /// `version` : celle que l'utilisateur a vue (une autre ne passe pas).
    ResolveComponentUpdate {
        id: ComponentId,
        version: String,
        approve: bool,
    },
    /// Le catalogue du Store, vérifié par le cœur, avec ce qui est installé.
    StoreCatalog,
    /// Actualiser le catalogue depuis le registre (par `hubio-stored`).
    StoreRefresh,
    /// Télécharger, vérifier et installer un paquet du Store (provenance
    /// externe : app à approuver, agent ou service désactivé à l'arrivée).
    StoreInstall {
        id: ComponentId,
    },
    /// Les réglages de Hubio (page Réglages) : où tournent les modèles, le
    /// fournisseur dans le nuage (sans la clé).
    GetSettings,
    /// Change des réglages. Ce qui est absent ne change pas. La clé d'API
    /// passe au travers du cœur jusqu'à `hubio-modeld`, qui la garde seul.
    SetSettings {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        models: Option<crate::model::ModelPreferences>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        interface: Option<crate::model::InterfacePreferences>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cloud: Option<crate::model::CloudUpdate>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limits: Option<crate::model::Limits>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        history: Option<crate::model::History>,
        /// Settings › Web search.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        web: Option<crate::model::WebSearchPreferences>,
        /// Settings › Shortcuts : les actions changées et leurs
        /// combinaisons (une liste vide : aucune). Remplace tous les choix
        /// précédents ; `{}` remet les défauts.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        shortcuts: Option<crate::shortcuts::ShortcutOverrides>,
    },
    /// Settings › Safety : le profil (Strict, Balanced, Open), chaque case
    /// avec sa valeur, celle du profil, ses choix et sa couleur.
    GetSafety,
    /// Change Settings › Safety. `profile` efface les cases changées à la
    /// main ; `overrides` change des cases (`null` : retour au profil). Un
    /// changement qui rend une case rouge n'est enregistré qu'avec
    /// `confirm_red` ; sinon la réponse liste ces cases
    /// (`needs_confirmation`) et rien ne change.
    SetSafety {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lift_red: Option<bool>,
        #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
        overrides: std::collections::BTreeMap<String, Option<String>>,
        /// Remplace les exceptions de Settings › Safety (`[{capability,
        /// decision, agent?}]`) ; celles de `policy.toml` ne changent pas.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rules: Option<serde_json::Value>,
        /// Remplace les sources d'étiquettes de Settings › Safety
        /// (`[{scope, add, remove}]`). Retirer `untrusted` d'un dossier est
        /// rouge : `confirm_red`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        labels: Option<serde_json::Value>,
        /// Remplace les sources qui gardent une tâche sur le modèle local
        /// (`[{scope, model}]`, `scope` : `fs:~/dossier`, `hub:<id>`,
        /// `agent:<id>` ; `model` : `local_only` ou `local_first`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model_sources: Option<serde_json::Value>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        confirm_red: bool,
    },
    /// Cherche dans le texte des conversations (demandes et réponses) : une
    /// entrée par conversation, avec un extrait (index du cœur, FTS5).
    Search {
        query: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<usize>,
    },
    /// Cherche dans tout l'OS (le catalogue du cœur) : hubs, apps, agents,
    /// services, threads, fichiers et docs, par le texte, par genre et par
    /// hub ; plus le texte des conversations. Sans `query` : les plus
    /// récents.
    OsSearch {
        #[serde(default)]
        query: String,
        /// Les genres voulus (`hub`, `app`, `agent`, `service`, `thread`,
        /// `file`, `doc`, `conversation`). Vide : tous.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        kinds: Vec<String>,
        /// Seulement ce qui est lié à ce hub.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hub: Option<HubId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<usize>,
    },
    /// Ce qui est lié à une chose du catalogue (`ref` : `genre:clé`, comme
    /// `os_search` la rend), dans les deux sens.
    OsRelated {
        #[serde(rename = "ref")]
        reference: String,
        /// Un seul type de lien (`contains`, `tags`, `has_thread`, `has_page`, `runs`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rel: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        kinds: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<usize>,
    },
    /// Everything the catalogue knows, sorted into places (hubs, kinds,
    /// folders), for the map of the OS (`map.rs`).
    OsMap,
    /// La ligne de temps de l'OS : le journal d'audit et ce que
    /// l'utilisateur a ouvert, par le texte, la date, le genre, l'acteur,
    /// le thread ou le hub ; les plus récents d'abord.
    OsTimeline {
        #[serde(default)]
        query: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from_ms: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to_ms: Option<u64>,
        /// Les genres voulus (`tool_called`, `decision`, `opened`…).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        types: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        actor: Option<String>,
        /// Un thread : toutes ses tâches.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread: Option<TaskId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hub: Option<HubId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<usize>,
    },
    /// Vérifie le modèle dans le nuage par un tout petit appel.
    TestCloud,
    /// System updates (Settings › Updates): the state, or one of a closed
    /// list of actions. The user's only, never a component's.
    Updates(crate::updates::UpdateAction),
    /// The agents that connect from outside, and whether `hubio-mcpd` runs
    /// (Settings › Connected agents).
    ListConnections,
    /// The answer holds the token, shown once and never kept.
    CreateConnection {
        name: String,
        access: ConnectionAccess,
        #[serde(default)]
        home: OwnAccess,
        #[serde(default)]
        memory: OwnAccess,
        #[serde(default)]
        profile: OwnAccess,
        /// Threads and messages between hubs.
        #[serde(default)]
        threads: OwnAccess,
        /// Only seen: nobody writes it.
        #[serde(default)]
        timeline: OwnAccess,
        #[serde(default)]
        appearance: OwnAccess,
        /// What it writes about the user waits for their yes: a memory until
        /// it is confirmed, a field of the profile before it is changed.
        #[serde(default = "yes")]
        review: bool,
    },
    UpdateConnection {
        id: ComponentId,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        access: Option<ConnectionAccess>,
        #[serde(default)]
        home: Option<OwnAccess>,
        #[serde(default)]
        memory: Option<OwnAccess>,
        #[serde(default)]
        profile: Option<OwnAccess>,
        #[serde(default)]
        threads: Option<OwnAccess>,
        #[serde(default)]
        timeline: Option<OwnAccess>,
        #[serde(default)]
        appearance: Option<OwnAccess>,
        #[serde(default)]
        review: Option<bool>,
        /// The old token stops working at once.
        #[serde(default)]
        new_token: bool,
    },
    DeleteConnection {
        id: ComponentId,
    },
    /// `hubio-mcpd` runs: where, and the command of its stdio form.
    ConnectorHello {
        #[serde(default)]
        url: Option<String>,
        #[serde(default)]
        command: Vec<String>,
        /// The WSL distribution it runs in, to reach it from Windows.
        #[serde(default)]
        distro: Option<String>,
    },
    /// Is this token good?
    ConnectorCheck {
        token: String,
    },
    ConnectorTools {
        token: String,
        #[serde(default)]
        client: Option<String>,
    },
    /// A tool call from a connected agent.
    ConnectorCall {
        token: String,
        name: String,
        #[serde(default)]
        arguments: serde_json::Value,
        /// The connector's own name for this call (letters and digits, never
        /// used before): `call` in the two next methods, for a call that
        /// runs for longer than the client waits.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        op: Option<String>,
    },
    /// Waits for the user's answer to what holds `call`.
    ConnectorWait {
        token: String,
        call: String,
        #[serde(default)]
        timeout_ms: u32,
    },
    /// Goes on with `call` once the user answered.
    ConnectorResume {
        token: String,
        call: String,
    },
    /// Les hubs (sans les archivés, sauf `archived`).
    ListHubs {
        #[serde(default)]
        archived: bool,
    },
    /// L'utilisateur efface une conversation avec l'agent natif (« /clear ») :
    /// celle de l'accueil, ou celle d'un hub. Les échanges d'avant ne sont
    /// plus affichés ni rappelés à l'agent (`hub_history`) ; les tâches et
    /// le journal restent.
    ClearConversation {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hub: Option<HubId>,
    },
    /// Jusqu'à quelle tâche chaque conversation a été effacée (clé vide :
    /// l'accueil, sinon l'identifiant du hub).
    ConversationMarks,
    /// L'utilisateur vient d'ouvrir quelque chose (une app, un hub, un outil
    /// du système) : la page Home le remet en avant pour reprendre vite.
    NoteUse {
        kind: UseKind,
        id: String,
    },
    /// L'arrangement de la page Home (blocs, tailles, épingles).
    GetHomeLayout,
    /// L'utilisateur touche l'action `action` du widget de l'app `app`
    /// (voir docs/widgets.md, W3).
    WidgetAction {
        app: String,
        action: String,
    },
    /// L'utilisateur arrange son Home ; sans `blocks`, retour à l'arrangement
    /// par défaut. Chaque bloc : `{kind, size: "S"|"M"|"L", pinned?}`.
    SetHomeLayout {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        blocks: Option<Vec<serde_json::Value>>,
    },
    /// « Let Hubio arrange my Home » et ce qu'il permet (`move`,
    /// `add_hide`, `brief`) ; `clear_hands_off` rend à Hubio les blocs mis
    /// hors de sa portée par « Don't do this again ».
    SetHomeSettings {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        arrange: Option<bool>,
        #[serde(default, rename = "move", skip_serializing_if = "Option::is_none")]
        move_blocks: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        add_hide: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        brief: Option<bool>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        clear_hands_off: bool,
    },
    /// La réponse de l'utilisateur à Hubio sur le Home : `undo`, `keep`,
    /// `stop` (défaire et ne plus toucher à ces blocs), `undo_brief`,
    /// `refresh` (un passage de Hubio maintenant).
    HomeRespond {
        action: String,
    },
    /// The user's agenda: what they have to do, what is planned, and Hubio's
    /// routines (module `agenda` of the core).
    Agenda,
    /// The user writes an item (`id` absent: a new one).
    AgendaSave {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        item: AgendaDraft,
    },
    /// The user marks an item: done, put off (`minutes`), deleted… The answer
    /// gives the `version` that `agenda_undo` takes.
    AgendaMark {
        id: String,
        mark: AgendaMark,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        minutes: Option<u32>,
    },
    AgendaUndo {
        version: u64,
    },
    Calendars(CalendarAction),
    /// The user runs a routine now.
    AgendaRun {
        id: String,
    },
    /// A folder of the user, for the Files page (module `file_manager` of the
    /// core). `hidden`: with the hidden files.
    Files {
        dir: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        hidden: bool,
    },
    /// One file or folder: what it is, and the start of its text.
    FilePreview {
        path: String,
    },
    /// A whole file, in base64 (a picture or a PDF to draw).
    FileData {
        path: String,
    },
    /// A file that comes from the Web.
    FileReceive {
        receive: FileReceive,
    },
    /// The files changed last, wherever they are.
    FilesRecent,
    /// What is in the trash.
    FilesTrashed,
    /// The user renames, moves, copies, throws away… The answer gives the
    /// `undo` that `files_undo` takes.
    FilesChange {
        change: FileChange,
    },
    FilesUndo {
        id: u64,
    },
    /// Ce que Hubio sait de l'utilisateur (Settings › Memory) : les
    /// souvenirs et les réglages de la mémoire.
    ListMemories,
    /// L'utilisateur écrit un souvenir (`id` absent) ou en réécrit un : le
    /// texte devient le sien (confirmé, sans étiquette).
    SaveMemory {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<String>,
    },
    /// L'utilisateur confirme un souvenir écrit par Hubio.
    ConfirmMemory {
        id: String,
    },
    /// L'utilisateur oublie un souvenir, pour de bon.
    DeleteMemory {
        id: String,
    },
    /// L'utilisateur oublie tout.
    ClearMemories,
    /// Les réglages de la mémoire : `enabled`, `write` (`ask`, `explicit`),
    /// `recall` (`confirmed`, `user`, `all`, `off`).
    SetMemorySettings {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        enabled: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        write: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        recall: Option<String>,
    },
    /// The user's profile (Settings › Profile): typed fields, empty until
    /// filled, and what Hubio and the apps get of each.
    GetProfile,
    /// The user fills a field, or empties it (`value` left out or empty).
    SetProfileField {
        field: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<String>,
    },
    /// What Hubio gets of a field: `always`, `when_needed` or `never`.
    SetProfileAccess {
        field: String,
        access: String,
    },
    /// The user empties every field, for good.
    ClearProfile,
    /// Settings › Profile › Web forms: when a Web page's form is filled with
    /// the profile, the sites that differ, the fields kept out.
    WebFormSettings,
    /// What is absent does not change; `site` without `site_mode` follows
    /// the general choice again. Modes: `auto`, `offer`, `on_request`, `never`.
    SetWebFormSettings {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mode: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        site: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        site_mode: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        field_used: Option<bool>,
    },
    /// What the profile puts in the inputs of a Web page, as the shell
    /// listed them (`page_form`).
    WebFormMatch {
        url: String,
        #[serde(default)]
        lang: String,
        inputs: Vec<serde_json::Value>,
    },
    /// These fields are about to be written in the page: checked, audited.
    WebFormFill {
        url: String,
        fields: Vec<String>,
        /// By itself (`auto`), not on a click.
        #[serde(default)]
        auto: bool,
    },
    /// The widget draft an agent is waiting to see drawn (`widget_check`):
    /// the page that draws it out of sight reads it here.
    WidgetDraft {
        id: String,
    },
    /// What drawing a widget draft gave: what the page measured (`facts`),
    /// then the shell's picture of it (a PNG in base64).
    WidgetDrawn {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        facts: Option<Vec<String>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        picture: Option<String>,
    },
    /// Pulse, le centre de la barre du haut : les activités rangées par
    /// l'arbitre, les derniers événements, le Calm et les réglages.
    /// `open_apps` : les apps ouvertes (l'activité d'une app fermée
    /// s'éteint) ; `battery` / `charging` : l'état lu par le shell.
    PulseView {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        open_apps: Option<Vec<String>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        battery: Option<u8>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        charging: Option<bool>,
    },
    /// Un bouton d'app pressé dans Pulse (`pause`, `next`…) : l'app le lit.
    PulseControl {
        app: String,
        control: String,
    },
    /// Settings › Appearance: how Hubio looks, when it last changed, and what
    /// Hubio changed itself.
    GetAppearance,
    /// Changes a part of it. `undo`: first back to the look before Hubio's
    /// last change.
    SetAppearance {
        #[serde(default)]
        change: crate::appearance::AppearanceChange,
        #[serde(default)]
        undo: bool,
    },
    /// Settings › Pulse (`prefs` : tout le réglage) et le bouton Calm
    /// (`calm` : lancer ou arrêter).
    SetPulseSettings {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prefs: Option<serde_json::Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        calm: Option<bool>,
    },
    /// The Web pages of a hub's Web tab (docs/web.md, lot W2): `hub` a hub
    /// id, `""` for pages without a hub, absent for all. Archives the stale
    /// open pages first.
    WebPages {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hub: Option<String>,
    },
    /// Adds a page (no `id`) to `hub`, or updates one (address, title,
    /// kept). Counts as a use.
    WebPageSave {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hub: Option<String>,
        url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kept: Option<bool>,
        /// The sites its main frame showed (from the shell).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        sites: Vec<String>,
    },
    /// Closes a page: it goes to its hub's closed pages (closing a closed
    /// page answers the same).
    WebPageClose {
        id: String,
    },
    /// Opens a closed page again.
    WebPageReopen {
        id: String,
    },
    /// Forgets the closed pages of `hub` (absent: all).
    WebPagesClearClosed {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hub: Option<String>,
    },
    /// Settings › Web pages: archive delay in hours (0 = never), and
    /// whether open pages keep their cookies until archived.
    SetWebPageSettings {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        archive_after_hours: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keep_signed_in: Option<bool>,
        /// Hubio names and groups the pages.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tidy: Option<bool>,
    },
    /// The sites whose cookies the pages keep (for the shell).
    WebKeptSites,
    /// Renames a page (`""`: its own title again).
    WebPageRename {
        id: String,
        name: String,
    },
    /// Renames a group of pages (it becomes the user's).
    WebGroupRename {
        id: String,
        name: String,
    },
    /// Ungroups: the group goes, its pages stay.
    WebGroupRemove {
        id: String,
    },
    /// Moves an open page to a hub (`""`: no hub, Home's Web tab).
    WebPageMove {
        id: String,
        #[serde(default)]
        hub: String,
    },
    /// "Make it a hub": a hub named as the group, with its pages.
    WebGroupMakeHub {
        id: String,
    },
    /// "Tidy now": Hubio names and groups the pages of `hub` (`""`: pages
    /// without a hub).
    WebPagesTidy {
        hub: String,
    },
    /// The shell read what the page `id` shows, as the user opened Hubio
    /// over it (lot W4): Hubio reads it with `os_open`, as untrusted.
    WebPageTextSet {
        id: String,
        url: String,
        #[serde(default)]
        text: String,
        #[serde(default)]
        selection: String,
        #[serde(default)]
        truncated: bool,
    },
    /// Ce que l'utilisateur a ouvert dernièrement, le plus récent d'abord.
    RecentUses {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<usize>,
    },
    /// Un hub : ses membres, ses tâches et threads, ses accords.
    GetHub {
        id: HubId,
    },
    /// Crée un hub vide. Le cœur choisit son identifiant.
    CreateHub {
        name: String,
        #[serde(default)]
        description: String,
    },
    /// Renomme, décrit, archive ou désarchive un hub. Ce qui est
    /// absent ne change pas.
    UpdateHub {
        id: HubId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        description: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        archived: Option<bool>,
        /// La vue d'ensemble, dans l'ordre. Une liste vide revient au
        /// gabarit proposé par l'interface.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        blocks: Option<Vec<HubBlock>>,
    },
    /// Supprime un hub : ses membres ne sont que des liens (aucun
    /// fichier n'est touché), ses tâches en sortent, ses accords tombent.
    DeleteHub {
        id: HubId,
    },
    /// Ajoute un membre à un hub.
    AddToHub {
        id: HubId,
        member: HubMember,
    },
    /// Retire un membre d'un hub (le fichier, l'app ou l'agent restent).
    RemoveFromHub {
        id: HubId,
        member: HubMember,
    },
    /// L'aperçu d'un fichier ou d'un doc du hub, pour la vue
    /// d'ensemble : le début d'un texte, ou le contenu d'un dossier.
    PreviewHubMember {
        id: HubId,
        member: HubMember,
    },
    /// The overview of a hub, composed: what is worth showing in it now, and
    /// Hubio's brief.
    HubBoard {
        id: HubId,
    },
    /// The hubs in one look, the most pressing first: the days left, what is
    /// late, what to do first in each. For the Home.
    HubGlances,
    /// What the user does with it: `hide` or `show` a `tile`, `compose`,
    /// `tell` or `untell` (what its files say may go to the cloud model for
    /// this), `undo`, `off`, `on`.
    HubBoardAct {
        id: HubId,
        action: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tile: Option<String>,
    },
    /// Met une tâche (et ses threads) dans un hub, ou l'en sort
    /// (`hub` absent).
    SetTaskHub {
        task: TaskId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hub: Option<HubId>,
    },
    /// L'utilisateur accorde à un agent une capability dans tout un
    /// hub (« demander » devient « autorisé » ; un refus reste un refus).
    GrantInHub {
        id: HubId,
        component: ComponentId,
        capability: Capability,
    },
    /// Retire un accord « dans ce hub ».
    RevokeInHub {
        id: HubId,
        component: ComponentId,
        capability: Capability,
    },
}

/// Un agent déclaratif tel que l'utilisateur le compose : le cœur en fait un
/// `hubio.toml` et un `AGENTS.md`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentDraft {
    pub name: String,
    /// Le contenu de `AGENTS.md`.
    pub instructions: String,
    /// Les droits demandés (`fs:~/Documents:read`…).
    #[serde(default)]
    pub capabilities: Vec<Capability>,
    /// Les outils montrés au modèle.
    #[serde(default)]
    pub tools: Vec<String>,
    /// Ce que l'agent sait faire, pour Hubio (`task:resume-mails`…).
    #[serde(default)]
    pub provides: Vec<String>,
    /// Palier de modèle : `small`, `default` ou `large`.
    #[serde(default = "default_tier")]
    pub tier: String,
    /// Plan à faire approuver : `never`, `sensitive` ou `always`.
    #[serde(default = "default_plan")]
    pub plan: String,
    /// Tours de boucle au plus par tâche (0 : la limite du cœur).
    #[serde(default)]
    pub turns: u32,
}

fn default_tier() -> String {
    "default".into()
}

fn default_plan() -> String {
    "never".into()
}

fn default_limit() -> usize {
    1000
}

impl Request {
    /// Le nom de la méthode sur le fil (`"create_task"`…).
    pub fn method(&self) -> &'static str {
        match self {
            Request::Ping => "ping",
            Request::Whoami => "whoami",
            Request::ListComponents => "list_components",
            Request::CreateTask { .. } => "create_task",
            Request::CompleteTask { .. } => "complete_task",
            Request::FailTask { .. } => "fail_task",
            Request::CancelTask { .. } => "cancel_task",
            Request::ListTasks => "list_tasks",
            Request::WriteToThread { .. } => "write_to_thread",
            Request::MarkThreadSeen { .. } => "mark_thread_seen",
            Request::MyTasks { .. } => "my_tasks",
            Request::HubHistory { .. } => "hub_history",
            Request::AgentStyle { .. } => "agent_style",
            Request::GetAppearance => "get_appearance",
            Request::SetAppearance { .. } => "set_appearance",
            Request::TaskJournal { .. } => "task_journal",
            Request::WaitEvents { .. } => "wait_events",
            Request::TaskEvents { .. } => "task_events",
            Request::TaskStream { .. } => "task_stream",
            Request::WaitChanges { .. } => "wait_changes",
            Request::RelabelTask { .. } => "relabel_task",
            Request::UndoTask { .. } => "undo_task",
            Request::ListChanges { .. } => "list_changes",
            Request::PauseTask { .. } => "pause_task",
            Request::ResumeTask { .. } => "resume_task",
            Request::ExtendBudget { .. } => "extend_budget",
            Request::ContinueTask { .. } => "continue_task",
            Request::ListThreads => "list_threads",
            Request::ThreadActivity { .. } => "thread_activity",
            Request::ListTools { .. } => "list_tools",
            Request::CallTool { .. } => "call_tool",
            Request::AppTool { .. } => "app_tool",
            Request::InvokeModel { .. } => "invoke_model",
            Request::RequestCapability { .. } => "request_capability",
            Request::RequestStatus { .. } => "request_status",
            Request::ListPending => "list_pending",
            Request::Resolve { .. } => "resolve",
            Request::AnswerQuestion { .. } => "answer_question",
            Request::Report { .. } => "report",
            Request::AuditTail { .. } => "audit_tail",
            Request::GetComponent { .. } => "get_component",
            Request::ToolCatalog => "tool_catalog",
            Request::CreateAgent { .. } => "create_agent",
            Request::UpdateAgent { .. } => "update_agent",
            Request::DeleteAgent { .. } => "delete_agent",
            Request::ComponentsOverview => "components_overview",
            Request::SetComponentEnabled { .. } => "set_component_enabled",
            Request::InstallComponent { .. } => "install_component",
            Request::DeleteComponent { .. } => "delete_component",
            Request::ResolveComponentUpdate { .. } => "resolve_component_update",
            Request::StoreCatalog => "store_catalog",
            Request::StoreRefresh => "store_refresh",
            Request::StoreInstall { .. } => "store_install",
            Request::ListApps => "list_apps",
            Request::ApproveApp { .. } => "approve_app",
            Request::RevokeApp { .. } => "revoke_app",
            Request::DeleteApp { .. } => "delete_app",
            Request::AppData { .. } => "app_data",
            Request::AppDataClear { .. } => "app_data_clear",
            Request::AppDataRestore { .. } => "app_data_restore",
            Request::AppSession { .. } => "app_session",
            Request::AppContext { .. } => "app_context",
            Request::AppTasks { .. } => "app_tasks",
            Request::AppHub { .. } => "app_hub",
            Request::AppHubs { .. } => "app_hubs",
            Request::AppUntagDoc { .. } => "app_untag_doc",
            Request::GetSettings => "get_settings",
            Request::SetSettings { .. } => "set_settings",
            Request::GetSafety => "get_safety",
            Request::SetSafety { .. } => "set_safety",
            Request::Search { .. } => "search",
            Request::OsSearch { .. } => "os_search",
            Request::OsRelated { .. } => "os_related",
            Request::OsMap => "os_map",
            Request::OsTimeline { .. } => "os_timeline",
            Request::TestCloud => "test_cloud",
            Request::Updates(_) => "updates",
            Request::ListConnections => "list_connections",
            Request::CreateConnection { .. } => "create_connection",
            Request::UpdateConnection { .. } => "update_connection",
            Request::DeleteConnection { .. } => "delete_connection",
            Request::ConnectorHello { .. } => "connector_hello",
            Request::ConnectorCheck { .. } => "connector_check",
            Request::ConnectorTools { .. } => "connector_tools",
            Request::ConnectorCall { .. } => "connector_call",
            Request::ConnectorWait { .. } => "connector_wait",
            Request::ConnectorResume { .. } => "connector_resume",
            Request::ListHubs { .. } => "list_hubs",
            Request::GetHub { .. } => "get_hub",
            Request::ClearConversation { .. } => "clear_conversation",
            Request::ConversationMarks => "conversation_marks",
            Request::NoteUse { .. } => "note_use",
            Request::GetHomeLayout => "get_home_layout",
            Request::WidgetAction { .. } => "widget_action",
            Request::SetHomeLayout { .. } => "set_home_layout",
            Request::SetHomeSettings { .. } => "set_home_settings",
            Request::HomeRespond { .. } => "home_respond",
            Request::Agenda => "agenda",
            Request::AgendaSave { .. } => "agenda_save",
            Request::AgendaMark { .. } => "agenda_mark",
            Request::AgendaUndo { .. } => "agenda_undo",
            Request::Calendars(_) => "calendars",
            Request::Files { .. } => "files",
            Request::FilePreview { .. } => "file_preview",
            Request::FileData { .. } => "file_data",
            Request::FileReceive { .. } => "file_receive",
            Request::FilesRecent => "files_recent",
            Request::FilesTrashed => "files_trashed",
            Request::FilesChange { .. } => "files_change",
            Request::FilesUndo { .. } => "files_undo",
            Request::AgendaRun { .. } => "agenda_run",
            Request::ListMemories => "list_memories",
            Request::SaveMemory { .. } => "save_memory",
            Request::ConfirmMemory { .. } => "confirm_memory",
            Request::DeleteMemory { .. } => "delete_memory",
            Request::ClearMemories => "clear_memories",
            Request::SetMemorySettings { .. } => "set_memory_settings",
            Request::GetProfile => "get_profile",
            Request::SetProfileField { .. } => "set_profile_field",
            Request::SetProfileAccess { .. } => "set_profile_access",
            Request::ClearProfile => "clear_profile",
            Request::WebFormSettings => "web_form_settings",
            Request::SetWebFormSettings { .. } => "set_web_form_settings",
            Request::WebFormMatch { .. } => "web_form_match",
            Request::WebFormFill { .. } => "web_form_fill",
            Request::RecentUses { .. } => "recent_uses",
            Request::WidgetDraft { .. } => "widget_draft",
            Request::WidgetDrawn { .. } => "widget_drawn",
            Request::PulseView { .. } => "pulse_view",
            Request::PulseControl { .. } => "pulse_control",
            Request::SetPulseSettings { .. } => "set_pulse_settings",
            Request::WebPages { .. } => "web_pages",
            Request::WebPageSave { .. } => "web_page_save",
            Request::WebPageClose { .. } => "web_page_close",
            Request::WebPageReopen { .. } => "web_page_reopen",
            Request::WebPagesClearClosed { .. } => "web_pages_clear_closed",
            Request::SetWebPageSettings { .. } => "set_web_page_settings",
            Request::WebKeptSites => "web_kept_sites",
            Request::WebPageRename { .. } => "web_page_rename",
            Request::WebGroupRename { .. } => "web_group_rename",
            Request::WebGroupRemove { .. } => "web_group_remove",
            Request::WebPageMove { .. } => "web_page_move",
            Request::WebGroupMakeHub { .. } => "web_group_make_hub",
            Request::WebPagesTidy { .. } => "web_pages_tidy",
            Request::WebPageTextSet { .. } => "web_page_text_set",
            Request::CreateHub { .. } => "create_hub",
            Request::UpdateHub { .. } => "update_hub",
            Request::DeleteHub { .. } => "delete_hub",
            Request::AddToHub { .. } => "add_to_hub",
            Request::RemoveFromHub { .. } => "remove_from_hub",
            Request::PreviewHubMember { .. } => "preview_hub_member",
            Request::HubBoard { .. } => "hub_board",
            Request::HubGlances => "hub_glances",
            Request::HubBoardAct { .. } => "hub_board_act",
            Request::SetTaskHub { .. } => "set_task_hub",
            Request::GrantInHub { .. } => "grant_in_hub",
            Request::RevokeInHub { .. } => "revoke_in_hub",
        }
    }

    /// Qui a le droit d'appeler cette méthode.
    pub fn audience(&self) -> Audience {
        match self {
            Request::Ping | Request::Whoami | Request::ListComponents => Audience::Any,
            // Chacun attend les événements qu'il a le droit de voir.
            Request::WaitEvents { .. } => Audience::Any,
            // Un agent ne voit que ses propres demandes (vérifié par le cœur).
            Request::RequestStatus { .. } => Audience::Any,
            Request::CreateTask { .. }
            | Request::CancelTask { .. }
            | Request::ListTasks
            | Request::WriteToThread { .. }
            | Request::MarkThreadSeen { .. }
            | Request::ListPending
            | Request::Resolve { .. }
            | Request::AnswerQuestion { .. }
            | Request::TaskEvents { .. }
            | Request::TaskStream { .. }
            | Request::WaitChanges { .. }
            | Request::RelabelTask { .. }
            | Request::UndoTask { .. }
            | Request::ListChanges { .. }
            | Request::PauseTask { .. }
            | Request::ResumeTask { .. }
            | Request::ExtendBudget { .. }
            | Request::ContinueTask { .. }
            | Request::ListThreads
            | Request::ThreadActivity { .. }
            | Request::AuditTail { .. }
            | Request::AppTool { .. }
            | Request::GetComponent { .. }
            | Request::ToolCatalog
            | Request::CreateAgent { .. }
            | Request::UpdateAgent { .. }
            | Request::DeleteAgent { .. }
            | Request::ComponentsOverview
            | Request::SetComponentEnabled { .. }
            | Request::InstallComponent { .. }
            | Request::DeleteComponent { .. }
            | Request::ResolveComponentUpdate { .. }
            | Request::StoreCatalog
            | Request::StoreRefresh
            | Request::StoreInstall { .. }
            | Request::ListApps
            | Request::ApproveApp { .. }
            | Request::RevokeApp { .. }
            | Request::DeleteApp { .. }
            | Request::AppData { .. }
            | Request::AppDataClear { .. }
            | Request::AppDataRestore { .. }
            | Request::AppSession { .. }
            | Request::AppContext { .. }
            | Request::AppTasks { .. }
            | Request::AppHub { .. }
            | Request::AppHubs { .. }
            | Request::AppUntagDoc { .. }
            | Request::GetSettings
            | Request::SetSettings { .. }
            | Request::GetSafety
            | Request::SetSafety { .. }
            | Request::Search { .. }
            | Request::OsSearch { .. }
            | Request::OsRelated { .. }
            | Request::OsMap
            | Request::OsTimeline { .. }
            | Request::TestCloud
            | Request::Updates(_)
            | Request::ListConnections
            | Request::CreateConnection { .. }
            | Request::UpdateConnection { .. }
            | Request::DeleteConnection { .. }
            | Request::ListHubs { .. }
            | Request::GetHub { .. }
            | Request::ClearConversation { .. }
            | Request::ConversationMarks
            | Request::NoteUse { .. }
            | Request::GetHomeLayout
            | Request::WidgetAction { .. }
            | Request::SetHomeLayout { .. }
            | Request::SetHomeSettings { .. }
            | Request::HomeRespond { .. }
            | Request::Agenda
            | Request::AgendaSave { .. }
            | Request::AgendaMark { .. }
            | Request::AgendaUndo { .. }
            | Request::Calendars(_)
            | Request::Files { .. }
            | Request::FilePreview { .. }
            | Request::FileData { .. }
            | Request::FileReceive { .. }
            | Request::FilesRecent
            | Request::FilesTrashed
            | Request::FilesChange { .. }
            | Request::FilesUndo { .. }
            | Request::AgendaRun { .. }
            | Request::ListMemories
            | Request::SaveMemory { .. }
            | Request::ConfirmMemory { .. }
            | Request::DeleteMemory { .. }
            | Request::ClearMemories
            | Request::SetMemorySettings { .. }
            | Request::GetProfile
            | Request::SetProfileField { .. }
            | Request::SetProfileAccess { .. }
            | Request::ClearProfile
            | Request::WebFormSettings
            | Request::SetWebFormSettings { .. }
            | Request::WebFormMatch { .. }
            | Request::WebFormFill { .. }
            | Request::RecentUses { .. }
            | Request::WidgetDraft { .. }
            | Request::WidgetDrawn { .. }
            | Request::PulseView { .. }
            | Request::PulseControl { .. }
            | Request::GetAppearance
            | Request::SetAppearance { .. }
            | Request::SetPulseSettings { .. }
            | Request::WebPages { .. }
            | Request::WebPageSave { .. }
            | Request::WebPageClose { .. }
            | Request::WebPageReopen { .. }
            | Request::WebPagesClearClosed { .. }
            | Request::SetWebPageSettings { .. }
            | Request::WebKeptSites
            | Request::WebPageRename { .. }
            | Request::WebGroupRename { .. }
            | Request::WebGroupRemove { .. }
            | Request::WebPageMove { .. }
            | Request::WebGroupMakeHub { .. }
            | Request::WebPagesTidy { .. }
            | Request::WebPageTextSet { .. }
            | Request::CreateHub { .. }
            | Request::UpdateHub { .. }
            | Request::DeleteHub { .. }
            | Request::AddToHub { .. }
            | Request::RemoveFromHub { .. }
            | Request::PreviewHubMember { .. }
            | Request::HubBoard { .. }
            | Request::HubGlances
            | Request::HubBoardAct { .. }
            | Request::SetTaskHub { .. }
            | Request::GrantInHub { .. }
            | Request::RevokeInHub { .. } => Audience::User,
            Request::CompleteTask { .. }
            | Request::FailTask { .. }
            | Request::MyTasks { .. }
            | Request::HubHistory { .. }
            | Request::AgentStyle { .. }
            | Request::TaskJournal { .. }
            | Request::ListTools { .. }
            | Request::CallTool { .. }
            | Request::InvokeModel { .. }
            | Request::RequestCapability { .. }
            | Request::Report { .. } => Audience::Agent,
            Request::ConnectorHello { .. }
            | Request::ConnectorCheck { .. }
            | Request::ConnectorTools { .. }
            | Request::ConnectorCall { .. }
            | Request::ConnectorWait { .. }
            | Request::ConnectorResume { .. } => Audience::Connector,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Done,
    Failed,
}

/// État d'une demande de capability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum RequestState {
    Allowed { request: RequestId, reason: String },
    Pending { request: RequestId, reason: String },
    Denied { request: RequestId, reason: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Response {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl Response {
    pub fn ok(result: impl Serialize) -> Self {
        Self {
            ok: true,
            result: Some(serde_json::to_value(result).expect("résultat sérialisable")),
            error: None,
        }
    }

    pub fn err(error: impl std::fmt::Display) -> Self {
        Self {
            ok: false,
            result: None,
            error: Some(error.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_format_is_stable() {
        let req: Request = serde_json::from_str(
            r#"{"method":"request_capability","params":{"component":"org.hubio.file-sorter","task":1,"capability":"fs:~/Downloads/a.pdf:move","reason":"ranger"}}"#,
        )
        .unwrap();
        assert!(matches!(req, Request::RequestCapability { task: 1, .. }));
        assert_eq!(req.method(), "request_capability");
        // Sans `component` : l'identité vient de la socket.
        let req: Request = serde_json::from_str(
            r#"{"method":"request_capability","params":{"task":1,"capability":"fs:~/a:read","reason":"r"}}"#,
        )
        .unwrap();
        assert!(matches!(
            req,
            Request::RequestCapability {
                component: None,
                ..
            }
        ));
        assert_eq!(
            serde_json::to_string(&Request::MyTasks { component: None }).unwrap(),
            r#"{"method":"my_tasks","params":{}}"#
        );
        assert_eq!(
            serde_json::to_string(&Request::Whoami).unwrap(),
            r#"{"method":"whoami"}"#
        );
        // `resolve` à l'ancienne (approve) et à la nouvelle (decision).
        let old: Request =
            serde_json::from_str(r#"{"method":"resolve","params":{"request":2,"approve":true}}"#)
                .unwrap();
        assert!(matches!(
            old,
            Request::Resolve {
                approve: true,
                decision: None,
                ..
            }
        ));
        let new: Request = serde_json::from_str(
            r#"{"method":"resolve","params":{"request":2,"decision":"for_task"}}"#,
        )
        .unwrap();
        assert!(matches!(
            new,
            Request::Resolve {
                decision: Some(Resolution::ForTask),
                ..
            }
        ));
        let wait: Request = serde_json::from_str(
            r#"{"method":"wait_events","params":{"after":7,"timeout_ms":30000}}"#,
        )
        .unwrap();
        assert_eq!(wait.audience(), Audience::Any);
        // Les hubs : méthodes de l'utilisateur.
        let add: Request = serde_json::from_str(
            r#"{"method":"add_to_hub","params":{"id":"lisbonne","member":{"kind":"doc","target":"~/Documents/Docs/Lisbonne.md"}}}"#,
        )
        .unwrap();
        assert_eq!(add.audience(), Audience::User);
        assert_eq!(add.method(), "add_to_hub");
        let r: Request = serde_json::from_str(
            r#"{"method":"resolve","params":{"request":2,"decision":"for_hub"}}"#,
        )
        .unwrap();
        assert!(matches!(
            r,
            Request::Resolve {
                decision: Some(Resolution::ForHub),
                ..
            }
        ));
        // Le budget : un nombre (ancienne forme) ou un objet.
        let old: Request = serde_json::from_str(
            r#"{"method":"create_task","params":{"description":"t","budget":5}}"#,
        )
        .unwrap();
        let Request::CreateTask { budget, .. } = old else {
            panic!()
        };
        assert_eq!(Budget::from(budget.unwrap()).actions, 5);
        let new: Request = serde_json::from_str(
            r#"{"method":"create_task","params":{"description":"t","budget":{"actions":2,"wall_ms":600000}}}"#,
        )
        .unwrap();
        let Request::CreateTask { budget, .. } = new else {
            panic!()
        };
        assert_eq!(Budget::from(budget.unwrap()).wall_ms, 600_000);
        assert_eq!(
            serde_json::to_string(&Request::Ping).unwrap(),
            r#"{"method":"ping"}"#
        );
        let state = RequestState::Pending {
            request: 3,
            reason: "r".into(),
        };
        assert_eq!(
            serde_json::to_string(&state).unwrap(),
            r#"{"status":"pending","request":3,"reason":"r"}"#
        );
    }
}
