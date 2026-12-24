//! Le relais des appels de modèle (`invoke_model`).
//!
//! L'agent n'a pas d'accès réseau et ne connaît pas `hubio-modeld` : il
//! demande au cœur un appel de modèle, avec un palier. Le cœur :
//!
//! 1. décide du lieu ([`labels::route`] : une tâche `private` reste en
//!    local ; le nuage exige `model:cloud:invoke` déclarée et autorisée, et
//!    `prefer = "cloud"` dans `[models]`), puis vérifie la capability
//!    `model:<lieu>:invoke`, durcie par les étiquettes ;
//! 2. ajoute les outils de la tâche (liste figée) ;
//! 3. **réserve** le budget (un tour, l'entrée estimée + `max_output_tokens`),
//!    écrit `model_called` au journal ;
//! 4. appelle `hubio-modeld` **verrou relâché** ([`ModelTicket::run`]) ;
//! 5. **règle** : la réservation est libérée, la consommation réelle passe
//!    dans `spent`, `model_returned` au journal, `model_invoked` à l'audit.
//!
//! Rejouer le même `op` rend la réponse enregistrée sans nouvel appel ni
//! nouveau débit. Après un plantage entre 3 et 5, le même `op` relance
//! l'appel avec la réservation déjà faite.
//!
//! Ce que reçoit `hubio-modeld` ne contient ni l'agent ni la tâche.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use anyhow::Context as _;
use hubio_manifest::{Capability, ComponentId};
use hubio_protocol::model::{
    ChatReply, ChatRequest, Location, Message, ModelError, ModelRequest, ModelState, ModeldClient,
    PICTURE_TOKENS, Part, Picture, ToolDef,
};
use hubio_tools::HomePath;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::budget::{self, Budget};
use crate::core::{Core, Step, budget_reason};
use crate::journal::blob_ref;
use crate::labels;
use crate::policy::Decision;
use crate::protocol::{Labels, Response, TaskEvent, TaskId};
use crate::safety::{Cell, Choice};

/// Délai d'un appel de modèle par défaut.
pub const DEFAULT_TIMEOUT_MS: u32 = 120_000;
/// The same in the cloud, where a large model may think for minutes; giving
/// up early would pay for the call and lose the reply.
pub const CLOUD_TIMEOUT_MS: u32 = 240_000;

/// État du relais.
#[derive(Default)]
pub struct Models {
    /// La socket de `hubio-modeld`, si le cœur en a un (`hubiod --modeld`).
    pub(crate) socket: Option<PathBuf>,
    /// Délai d'un appel, en millisecondes (0 : le défaut, 120 s).
    pub(crate) timeout_ms: u32,
    ops: HashMap<(TaskId, String), ModelOp>,
    in_flight: HashSet<(TaskId, String)>,
    /// The replies being written.
    pub(crate) live: Arc<LiveReplies>,
    /// The pictures (`~/…`) the tools opened, by thread: the only ones its
    /// model is shown, whatever the messages say.
    pictures: HashMap<TaskId, HashMap<String, FileId>>,
    /// The last ones made small, for the next call.
    small: Arc<Mutex<Vec<(FileId, String)>>>,
}

struct ModelOp {
    request: ChatRequest,
    reserved: Budget,
    result: Option<Result<ChatReply, ModelError>>,
}

/// Un appel autorisé, à faire hors verrou.
#[derive(Debug)]
pub struct ModelTicket {
    task: TaskId,
    op: String,
    socket: PathBuf,
    request: ChatRequest,
    live: Arc<LiveReplies>,
    pictures: Vec<Shown>,
    /// The results whose picture is not shown with this call.
    unseen: Vec<String>,
    home: Option<cap_std::fs::Dir>,
    small: Arc<Mutex<Vec<(FileId, String)>>>,
}

/// A file as it was when a tool opened it. The labels of the thread were
/// decided on that one: another put in its place is not shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FileId {
    dev: u64,
    ino: u64,
    size: u64,
    changed: (i64, i64),
}

impl FileId {
    fn of(meta: &cap_std::fs::Metadata) -> Self {
        use cap_std::fs::MetadataExt as _;
        FileId {
            dev: meta.dev(),
            ino: meta.ino(),
            size: meta.size(),
            changed: (meta.mtime(), meta.mtime_nsec()),
        }
    }
}

/// A picture to show: the result it comes with, where it is, and the file
/// that was opened.
type Shown = (String, HomePath, FileId);

/// The small pictures kept for the next call.
const MAX_SMALL: usize = 8;

/// The last pictures opened are shown, not all of a long conversation.
const MAX_PICTURES: usize = 4;

/// The pictures the results of these messages speak of, the latest first,
/// among those this thread really opened, and the results left without
/// theirs: too old, or opened before the core restarted.
fn pictures_in(
    messages: &[Message],
    opened: &HashMap<String, FileId>,
) -> (Vec<Shown>, Vec<String>) {
    let parts = || messages.iter().rev().flat_map(|m| m.parts.iter().rev());
    let opening: HashSet<&str> = parts()
        .filter_map(|p| match p {
            Part::ToolCall { id, name, .. } if opens_pictures(name) => Some(id.as_str()),
            _ => None,
        })
        .collect();
    let (mut shown, mut unseen) = (Vec::new(), Vec::new());
    for part in parts() {
        let Part::ToolResult {
            id,
            content,
            is_error: false,
        } = part
        else {
            continue;
        };
        if !opening.contains(id.as_str()) {
            continue;
        }
        let Some(path) = picture_of(content) else {
            continue;
        };
        match (opened.get(&path), HomePath::parse(&path)) {
            (Some(file), Ok(path)) if shown.len() < MAX_PICTURES => {
                shown.push((id.clone(), path, *file));
            }
            _ => unseen.push(id.clone()),
        }
    }
    (shown, unseen)
}

/// The tools whose result can speak of a picture.
pub(crate) fn opens_pictures(tool: &str) -> bool {
    matches!(tool, "fs_read" | hubio_tools::os::OPEN_TOOL)
}

/// The picture a result of `fs_read` or `os_open` speaks of.
fn picture_of(content: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(content).ok()?;
    Some(v.get("picture")?.as_str()?.to_owned())
}

/// A picture of the user, small enough for a model, in base64.
fn read_picture(
    home: &cap_std::fs::Dir,
    path: &HomePath,
    opened: FileId,
) -> anyhow::Result<String> {
    use base64::Engine as _;
    use cap_std::fs::OpenOptionsExt as _;
    use rustix::fs::OFlags;
    use std::io::Read as _;
    hubio_tools::refuse_links(home, path, false)?;
    let mut opts = cap_std::fs::OpenOptions::new();
    opts.read(true)
        .custom_flags((OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::NOFOLLOW).bits() as i32);
    let file = home.open_with(path.relative(), &opts)?;
    let meta = file.metadata()?;
    anyhow::ensure!(
        meta.is_file() && meta.len() <= hubio_documents::MAX_BYTES,
        "not a picture that can be shown"
    );
    anyhow::ensure!(
        FileId::of(&meta) == opened,
        "the file changed since you opened it, open it again"
    );
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(hubio_documents::MAX_BYTES)
        .read_to_end(&mut bytes)?;
    let jpeg = hubio_documents::picture(bytes)?;
    Ok(base64::engine::general_purpose::STANDARD.encode(jpeg))
}

impl ModelTicket {
    /// The picture made small, once for all the calls it goes with.
    fn picture(&self, path: &HomePath, file: FileId) -> anyhow::Result<String> {
        let small = || self.small.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, jpeg)) = small().iter().find(|(f, _)| *f == file) {
            return Ok(jpeg.clone());
        }
        let home = self.home.as_ref().context("no home folder")?;
        let jpeg = read_picture(home, path, file)?;
        let mut kept = small();
        if kept.len() >= MAX_SMALL {
            kept.remove(0);
        }
        kept.push((file, jpeg.clone()));
        Ok(jpeg)
    }

    /// Appelle `hubio-modeld`. Sans tenir le verrou du cœur.
    /// The text goes to [`LiveReplies`] as it comes; `changed` is called
    /// each time there is more to show (at most every [`LIVE_EVERY`]).
    pub fn run(&self, changed: &dyn Fn()) -> Result<ChatReply, ModelError> {
        self.live.start(self.task);
        let mut request = self.request.clone();
        for result in &self.unseen {
            let why = "it was opened too long ago, open it again if you need it";
            not_shown(&mut request.messages, result, why);
        }
        for (result, path, file) in &self.pictures {
            match self.picture(path, *file) {
                Ok(jpeg) => request.pictures.push(Picture {
                    result: result.clone(),
                    jpeg,
                }),
                // The model must not make up what it didn't see.
                Err(e) => not_shown(&mut request.messages, result, &e.to_string()),
            }
        }
        let mut waiting = String::new();
        let mut told: Option<Instant> = None;
        ModeldClient::chat_streaming(&self.socket, &request, &mut |piece| {
            waiting.push_str(piece);
            if told.is_none_or(|t| t.elapsed() >= LIVE_EVERY) {
                self.live.add(self.task, &std::mem::take(&mut waiting));
                told = Some(Instant::now());
                changed();
            }
        })
    }
}

/// Says with the result that its picture could not be shown.
fn not_shown(messages: &mut [Message], result: &str, why: &str) {
    for part in messages.iter_mut().flat_map(|m| m.parts.iter_mut()) {
        if let Part::ToolResult { id, content, .. } = part
            && id == result
        {
            content.push_str(&format!(
                "\n(This picture could not be shown to you: {why}. You have not seen it: say so.)"
            ));
        }
    }
}

/// How often the interface hears of more text, at most.
const LIVE_EVERY: std::time::Duration = std::time::Duration::from_millis(60);
/// The most text kept for one reply being written.
const LIVE_MAX: usize = 64 * 1024;

/// The replies being written right now: the text the user watches coming.
/// In memory only, for the user only; the journal gets the whole reply when
/// it is done, and nothing else reads this.
#[derive(Debug, Default)]
pub struct LiveReplies(Mutex<Live>);

#[derive(Debug, Default)]
struct Live {
    /// Grows with every change.
    rev: u64,
    texts: BTreeMap<TaskId, String>,
}

impl LiveReplies {
    fn lock(&self) -> MutexGuard<'_, Live> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn start(&self, task: TaskId) {
        self.lock().texts.insert(task, String::new());
    }

    fn add(&self, task: TaskId, piece: &str) {
        let mut live = self.lock();
        // Only while the call runs: a stopped task shows nothing more.
        let Some(text) = live.texts.get_mut(&task) else {
            return;
        };
        if text.len() < LIVE_MAX {
            text.push_str(piece);
            live.rev += 1;
        }
    }

    fn end(&self, task: TaskId) {
        let mut live = self.lock();
        if live.texts.remove(&task).is_some_and(|t| !t.is_empty()) {
            live.rev += 1;
        }
    }

    pub(crate) fn rev(&self) -> u64 {
        self.lock().rev
    }

    /// `{task: text}`, without the calls that have written nothing yet.
    pub(crate) fn texts(&self) -> BTreeMap<TaskId, String> {
        let live = self.lock();
        live.texts
            .iter()
            .filter(|(_, t)| !t.is_empty())
            .map(|(id, t)| (*id, t.clone()))
            .collect()
    }
}

/// Corps de `model_called`.
#[derive(Serialize, Deserialize)]
struct Called {
    op: String,
    /// La requête envoyée à modeld, en JSON, dans un bloc chiffré.
    request: Value,
    location: Location,
    reserved: Budget,
}

/// Corps de `model_returned`.
#[derive(Serialize, Deserialize)]
struct Returned {
    op: String,
    /// `Result<ChatReply, ModelError>` en JSON, dans un bloc chiffré.
    result: Value,
    spent: Budget,
}

fn reply(state: ModelState) -> anyhow::Result<Step> {
    Ok(Step::Reply(Response::ok(state)))
}

fn denied(reason: String) -> anyhow::Result<Step> {
    reply(ModelState::Denied { request: 0, reason })
}

/// Ce que coûte un appel, d'après son résultat.
fn spent_for(
    request: &ChatRequest,
    pictures: usize,
    result: &Result<ChatReply, ModelError>,
) -> Budget {
    let (tokens, cost) = match result {
        Ok(reply) => (reply.usage.total(), reply.usage.cost_micro),
        Err(e) if !e.sent => return Budget::default(),
        Err(ModelError {
            usage: Some(usage), ..
        }) => (usage.total(), usage.cost_micro),
        // Parti chez le fournisseur sans compte rendu : l'entrée estimée.
        Err(_) => (
            request.estimated_input() + pictures as u64 * u64::from(PICTURE_TOKENS),
            0,
        ),
    };
    Budget {
        turns: 1,
        tokens,
        cost_micro: cost,
        ..Budget::default()
    }
}

/// Le jour UTC d'une heure en millisecondes.
fn day_of(ts_ms: u64) -> u64 {
    ts_ms / 86_400_000
}

/// How long a yes to the cloud model holds for the files it named, from the
/// last exchange of the same conversation that used it.
pub(crate) const AGREED_FOR_MS: u64 = 60 * 60 * 1000;

/// What a yes to the cloud model still covers further on in a conversation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct CloudAgreed {
    pub files: BTreeSet<String>,
    pub until_ms: u64,
}

impl Core {
    /// Ajoute une dépense dans le nuage au compte du jour.
    pub(crate) fn add_cloud_spend(&mut self, ts_ms: u64, micro: u64) {
        let day = day_of(ts_ms);
        // Un jour passé (horloge reculée) ne remet pas le compte à zéro.
        if day < self.cloud_spend.0 {
            return;
        }
        if day > self.cloud_spend.0 {
            self.cloud_spend = (day, 0);
        }
        self.cloud_spend.1 = self.cloud_spend.1.saturating_add(micro);
    }

    /// La dépense du jour dans le nuage atteint-elle Settings › Limits ?
    pub(crate) fn cloud_over_cap(&self) -> bool {
        let cap = u64::from(self.limits.cloud_cents_per_day) * 10_000;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        cap > 0 && self.cloud_spend.0 == day_of(now) && self.cloud_spend.1 >= cap
    }

    /// Indique où joindre `hubio-modeld`.
    pub fn set_modeld(&mut self, socket: impl Into<PathBuf>) {
        self.models.socket = Some(socket.into());
    }

    /// Délai d'un appel de modèle (défaut : 120 s). Un modèle local sur
    /// processeur peut demander bien plus.
    pub fn set_model_timeout(&mut self, timeout: std::time::Duration) {
        self.models.timeout_ms = timeout.as_millis().clamp(1, u32::MAX.into()) as u32;
    }

    /// The files the user let the cloud model read for this request of a
    /// conversation: those its own card named, and those agreed earlier in
    /// the same conversation. `None`: nothing was agreed for all it knows.
    pub(crate) fn cloud_agreed(&self, task: TaskId) -> Option<CloudAgreed> {
        if self.tasks.get(&task)?.cloud_consent != Some(true) {
            return self.cloud_still_agreed(task);
        }
        let mut agreed = self.agreed_before(task).unwrap_or(CloudAgreed {
            files: BTreeSet::new(),
            until_ms: 0,
        });
        // What it read after the yes went out under it, but no card named it.
        let events = self.events.get(&task)?;
        let yes = events.iter().rposition(|e| {
            e.kind == "request_resolved"
                && serde_json::from_value(e.body["request"].clone())
                    .ok()
                    .and_then(|r: crate::protocol::RequestId| self.requests.get(&r))
                    .is_some_and(|(p, _)| {
                        p.tool.is_none() && p.capability.to_string() == crate::core::CLOUD_PRIVATE
                    })
        });
        if let Some(yes) = yes {
            agreed.files.extend(self.private_reads_in(task, yes).0);
            agreed.until_ms = agreed.until_ms.max(events[yes].ts_ms + AGREED_FOR_MS);
        }
        Some(agreed)
    }

    /// Whether the user said no to the cloud for this request, a thread it
    /// started or what one brought back.
    pub(crate) fn cloud_refused(&self, task: TaskId) -> bool {
        let family = self.with_threads(task);
        self.tasks.values().any(|t| {
            t.cloud_consent == Some(false)
                && (family.contains(&t.id)
                    || t.follows.is_some_and(|f| family.contains(&f))
                    || t.wake
                        .as_ref()
                        .is_some_and(|w| w.threads.iter().any(|c| family.contains(c))))
        })
    }

    /// What was noted as agreed when the task was born (a thread, a wake) or
    /// by `hub_history`, if it was.
    fn agreed_before(&self, task: TaskId) -> Option<CloudAgreed> {
        self.events
            .get(&task)?
            .iter()
            .filter(|e| ["task_created", "labels_added"].contains(&e.kind.as_str()))
            .find_map(|e| serde_json::from_value(e.body["cloud_agreed"].clone()).ok()?)
    }

    /// Going on with a conversation: what is private in this request comes
    /// only from replies and files the user already let the cloud read there,
    /// so there is nothing new to ask. The same goes for a thread started
    /// from there, and for what it brings back. Another file, a search, a
    /// list, something untrusted, or a routine: the card is back. Whoever
    /// sends checks the time too (`until_ms`).
    fn cloud_still_agreed(&self, task: TaskId) -> Option<CloudAgreed> {
        let t = self.tasks.get(&task)?;
        if t.cloud_consent.is_some()
            || t.labels.untrusted
            || t.message.is_some()
            || t.purpose.is_some()
            || t.routine.is_some()
            || self.policy.safety.profile == crate::safety::Profile::Strict
        {
            return None;
        }
        let born = self.events.get(&task)?.first()?;
        let born_agreed = born.body["cloud_agreed"].is_object();
        if !born_agreed
            && (t.parent.is_some() || t.wake.is_some() || self.birth_labels(task).private)
        {
            return None;
        }
        let agreed = self.agreed_before(task)?;
        let other_label = self.events.get(&task)?.iter().any(|e| {
            e.kind == "labels_added"
                && e.body["add"]["private"] == true
                && e.body["cloud_agreed"].is_null()
        });
        (!other_label && self.read_only_these(task, &agreed.files)).then_some(agreed)
    }

    /// La carte « Send to the cloud? » d'une tâche privée sans modèle local :
    /// une demande en attente (une seule par tâche), que la boucle attend
    /// avant de refaire la même op.
    fn ask_cloud_consent(&mut self, component: &ComponentId, task: TaskId) -> anyhow::Result<Step> {
        let t = self.task(task)?;
        let read = match (&t.untrusted_from, t.labels.untrusted) {
            (Some(from), true) => format!("your private files and untrusted content ({from})"),
            (None, true) => "your private files and untrusted content".to_owned(),
            _ => "your private files".to_owned(),
        };
        // Said only where it holds ([`Core::cloud_still_agreed`]).
        let goes_on = !t.labels.untrusted
            && t.parent.is_none()
            && t.wake.is_none()
            && t.routine.is_none()
            && t.message.is_none()
            && self.policy.safety.profile != crate::safety::Profile::Strict
            && !self.private_reads(task).0.is_empty();
        let how_far = if goes_on {
            ", and for these files if you go on with this conversation within the hour"
        } else {
            ""
        };
        let reason = format!(
            "This task read {read} and there is no local model: send it to the cloud model \
             chosen in Settings to continue? Only for this task{how_far}."
        );
        let (request, new) = self.cloud_consent_card(
            component,
            task,
            &reason,
            "private task without a local model",
        )?;
        let reason = if new {
            reason
        } else {
            "waiting for your answer: send this task to the cloud?".into()
        };
        reply(ModelState::Pending { request, reason })
    }

    pub(crate) fn invoke_model(
        &mut self,
        component: &ComponentId,
        request: ModelRequest,
    ) -> anyhow::Result<Step> {
        let ModelRequest {
            op,
            task,
            tier,
            messages,
            with_tools,
            max_output_tokens,
            purpose: _,
        } = request;
        anyhow::ensure!(!op.is_empty() && op.len() <= 200, "op empty or too long");
        anyhow::ensure!(!messages.is_empty(), "no messages");
        let t = self.task(task)?;
        anyhow::ensure!(
            t.agent.as_ref() == Some(component),
            "task {task} is not assigned to {component}"
        );
        let key = (task, op.clone());

        // Un op déjà vu : jamais refait, sauf s'il a été interrompu.
        if let Some(rec) = self.models.ops.get(&key) {
            match &rec.result {
                Some(Ok(reply)) => {
                    return self::reply(ModelState::Done {
                        reply: reply.clone(),
                    });
                }
                Some(Err(error)) => {
                    return self::reply(ModelState::Failed {
                        error: error.clone(),
                    });
                }
                None => {
                    anyhow::ensure!(
                        !self.models.in_flight.contains(&key),
                        "op “{op}” is running"
                    );
                    if t.state.is_terminal() {
                        return denied("task stopped".into());
                    }
                    let request = rec.request.clone();
                    return self.ticket(task, op, request);
                }
            }
        }

        // Refus temporaires : rien n'est enregistré.
        if t.state.is_terminal() {
            return denied("task stopped".into());
        }
        if t.paused {
            return denied("task paused".into());
        }
        if let Some(dim) = t.exhausted {
            return denied(budget_reason(dim));
        }
        if self.models.socket.is_none() {
            return reply(ModelState::Failed {
                error: ModelError::before_send("the core has no hubio-modeld (hubiod --modeld)"),
            });
        }

        // Le lieu, décidé par le cœur (étiquettes, manifeste, préférence),
        // puis la capability de ce lieu, durcie par les étiquettes.
        let manifest = self
            .components
            .get(component)
            .ok_or_else(|| anyhow::anyhow!("unknown component {component}"))?;
        let cloud: Capability = "model:cloud:invoke".parse()?;
        let cloud_allowed =
            Self::evaluate_unlabeled(&self.policy, manifest, t, &cloud).decision == Decision::Allow;
        // L'utilisateur a laissé cette tâche privée aller dans le nuage
        // (carte « Send to the cloud? ») : « privé » ne compte plus pour le
        // lieu ni pour durcir l'appel ; « non fiable » reste.
        // L'accord ne vaut que sans modèle local (sinon le local sert la
        // tâche privée, comme sans accord) et pour ce qu'il couvrait : du
        // contenu non fiable lu après redemande.
        let both_denied = self.policy.safety.get(Cell::ModelBoth) == Choice::Deny;
        let consent = !self.policy.models.local
            && ((t.cloud_consent == Some(true)
                && (!t.labels.untrusted || (t.cloud_consent_untrusted && !both_denied)))
                || self
                    .cloud_still_agreed(task)
                    .is_some_and(|a| crate::core::now_ms() < a.until_ms));
        let reask = t.cloud_consent == Some(true) && !consent && !self.policy.models.local;
        let task_labels = if consent {
            Labels {
                private: false,
                ..t.labels
            }
        } else {
            t.labels
        };
        // Une source « local only » sans modèle local : refusé avant même
        // la carte « Send to the cloud? » (un oui n'y changerait rien).
        let source = self.model_source_for(t);
        if let Some((scope, Choice::LocalOnly)) = &source
            && !self.policy.models.local
        {
            let reason = format!(
                "{scope} is kept on this machine (Settings › Safety › Model sources), and there is no local model"
            );
            self.audit(
                component.as_str(),
                json!({"type": "model_denied", "task": task, "op": op, "labels": t.labels, "reason": reason}),
            )?;
            return denied(reason);
        }
        let location = match labels::route(
            task_labels,
            self.policy.models,
            &self.policy.safety,
            cloud_allowed,
            t.model_location,
        ) {
            Ok(location) => location,
            // Privée, sans modèle local, mais le nuage lui serait permis :
            // l'utilisateur décide, une fois pour la tâche (décision de
            // Maxence, 2026-12-13). Un refus ne se redemande pas.
            Err(_)
                if (t.cloud_consent.is_none() || reask)
                    && cloud_allowed
                    && !self.policy.models.local
                    && t.labels.private
                    // Settings › Safety › model.both à « deny » : une tâche
                    // privée qui a lu du non fiable ne part jamais, sans carte.
                    && !(t.labels.untrusted
                        && self.policy.safety.get(Cell::ModelBoth) == Choice::Deny) =>
            {
                return self.ask_cloud_consent(component, task);
            }
            Err(reason) => {
                let reason = if t.cloud_consent == Some(false) {
                    "you chose to keep this private task off the cloud, and there is no local model"
                        .to_owned()
                } else {
                    reason
                };
                self.audit(
                    component.as_str(),
                    json!({"type": "model_denied", "task": task, "op": op, "labels": t.labels, "reason": reason}),
                )?;
                return denied(reason);
            }
        };
        let mut location = location;
        let mut capability: Capability = format!("model:{}:invoke", location.as_str()).parse()?;
        // Les étiquettes durcissent l'appel ; « privé » ne compte pas si
        // l'utilisateur laisse les tâches privées aller dans le nuage.
        let model_labels = labels::for_models(task_labels, &self.policy.safety);
        let evaluate = |capability: &Capability| {
            labels::harden(
                model_labels,
                t.untrusted_from.as_deref(),
                capability,
                Self::evaluate_unlabeled(&self.policy, manifest, t, capability),
                &self.policy.safety,
            )
        };
        let mut verdict = evaluate(&capability);
        // Le nuage, durci par les étiquettes (tâche non fiable : « demander »),
        // n'est pas permis, mais un modèle local existe : il sert l'appel.
        // Rester sur la machine est toujours le choix le plus sûr.
        if location == Location::Cloud
            && verdict.decision != Decision::Allow
            && self.policy.models.local
        {
            let local: Capability = "model:local:invoke".parse()?;
            let local_verdict = evaluate(&local);
            if local_verdict.decision == Decision::Allow {
                location = Location::Local;
                capability = local;
                verdict = local_verdict;
            }
        }
        // Pas de modèle local pour la servir : une tâche non fiable mais non
        // privée reste permise dans le nuage (routage, docs/etiquettes.md).
        // Le « demander » de la règle 2 vise les écritures, et un appel de
        // modèle ne sait pas demander : refusé, il laissait la réponse de
        // Hubio sur « Thinking » dès qu'il avait lu un hub écrit par un agent.
        if location == Location::Cloud
            && verdict.decision == Decision::Ask
            && model_labels.untrusted
            && !model_labels.private
            && self.policy.safety.get(Cell::ModelUntrusted) == Choice::LocalFirst
            && Self::evaluate_unlabeled(&self.policy, manifest, t, &capability).decision
                == Decision::Allow
        {
            verdict.decision = Decision::Allow;
        }
        let mut source_switch = None;
        // Settings › Safety › Model sources (S4) : une tâche dans un hub ou
        // que fait un agent marqués « local » passe au modèle local, avant le
        // plafond de dépense (le local n'y est pas soumis). « Local only »
        // sans modèle local permis : refusé.
        if location == Location::Cloud
            && verdict.decision == Decision::Allow
            && let Some((scope, model)) = source.clone()
        {
            let local: Capability = "model:local:invoke".parse()?;
            let local_verdict = evaluate(&local);
            if self.policy.models.local && local_verdict.decision == Decision::Allow {
                location = Location::Local;
                capability = local;
                verdict = local_verdict;
                source_switch = Some(scope);
            } else if model == Choice::LocalOnly {
                let reason = if self.policy.models.local {
                    format!(
                        "{scope} is kept on this machine (Settings › Safety › Model sources), and this agent may not use the local model: {}",
                        local_verdict.reason
                    )
                } else {
                    format!(
                        "{scope} is kept on this machine (Settings › Safety › Model sources), and there is no local model"
                    )
                };
                self.audit(
                    component.as_str(),
                    json!({"type": "model_denied", "task": task, "op": op, "capability": capability, "reason": reason}),
                )?;
                return denied(reason);
            }
        }
        // Settings › Limits : la dépense du jour dans le nuage. Au-delà, le
        // modèle local sert l'appel s'il le peut ; sinon l'appel est refusé.
        if location == Location::Cloud
            && verdict.decision == Decision::Allow
            && self.cloud_over_cap()
        {
            let local: Capability = "model:local:invoke".parse()?;
            let local_verdict = evaluate(&local);
            let switch = self.policy.safety.get(Cell::ModelSpendCap) == Choice::SwitchToLocal;
            if switch && self.policy.models.local && local_verdict.decision == Decision::Allow {
                location = Location::Local;
                capability = local;
                verdict = local_verdict;
            } else {
                let cents = self.limits.cloud_cents_per_day;
                let reason = format!(
                    "today's cloud spend reached the limit set in Settings › Limits (€{}.{:02})",
                    cents / 100,
                    cents % 100
                );
                self.audit(
                    component.as_str(),
                    json!({"type": "model_denied", "task": task, "op": op, "capability": capability, "reason": reason}),
                )?;
                return denied(reason);
            }
        }
        if let Some(scope) = source_switch {
            self.audit(
                component.as_str(),
                json!({"type": "model_switched", "task": task, "op": op, "to": "local", "why": "source", "source": scope}),
            )?;
        }
        if verdict.decision != Decision::Allow {
            let reason = if verdict.decision == Decision::Ask {
                format!(
                    "{capability} needs an approval ({}): not supported for models yet",
                    verdict.reason
                )
            } else {
                verdict.reason
            };
            self.audit(
                component.as_str(),
                json!({"type": "model_denied", "task": task, "op": op, "capability": capability, "reason": reason}),
            )?;
            return denied(reason);
        }

        let tools: Vec<ToolDef> = if with_tools {
            self.task_tools(component, task)?
                .iter()
                .filter_map(|name| self.broker.registry.info(name))
                .map(|info| ToolDef {
                    name: info.name,
                    description: info.description,
                    input_schema: info.input_schema,
                })
                .collect()
        } else {
            Vec::new()
        };
        let request = ChatRequest {
            call: format!("{task}.{}", self.seq + 1),
            tier,
            location,
            messages,
            tools,
            max_output_tokens,
            timeout_ms: match (self.models.timeout_ms, location) {
                (0, Location::Cloud) => CLOUD_TIMEOUT_MS,
                (0, Location::Local) => DEFAULT_TIMEOUT_MS,
                (chosen, _) => chosen,
            },
            pictures: Vec::new(),
        };
        let (pictures, _) = self.pictures_for(task, &request);

        // Réserver avant d'appeler.
        let reservation = Budget {
            turns: 1,
            tokens: request
                .estimated_input()
                .saturating_add(PICTURE_TOKENS * pictures.len() as u64)
                .saturating_add(max_output_tokens.into()),
            ..Budget::default()
        };
        let t = self.task(task)?;
        let committed = budget::add(&t.spent, &t.reserved);
        if let Some(dim) = budget::exceeds(&t.limits, &committed, &reservation) {
            self.limit_reached(task, dim)?;
            return denied(budget_reason(dim));
        }

        // Kept without its pictures: heavy, and written again each turn.
        let mut kept = request.clone();
        for m in &mut kept.messages {
            m.parts
                .retain(|p| !matches!(p, hubio_protocol::model::Part::Picture { .. }));
        }
        let blob = self.journal.put_blob(&serde_json::to_string(&kept)?)?;
        let called = Called {
            op: op.clone(),
            request: blob_ref(&blob),
            location,
            reserved: reservation,
        };
        self.emit(task, "model_called", serde_json::to_value(called)?)?;
        self.ticket(task, op, request)
    }

    fn ticket(&mut self, task: TaskId, op: String, request: ChatRequest) -> anyhow::Result<Step> {
        let socket = self
            .models
            .socket
            .clone()
            .ok_or_else(|| anyhow::anyhow!("the core has no hubio-modeld"))?;
        let (pictures, unseen) = self.pictures_for(task, &request);
        let home = (!pictures.is_empty())
            .then(|| self.user_home().ok())
            .flatten();
        self.models.in_flight.insert((task, op.clone()));
        Ok(Step::RunModel(ModelTicket {
            live: Arc::clone(&self.models.live),
            task,
            op,
            socket,
            request,
            pictures,
            unseen,
            home,
            small: Arc::clone(&self.models.small),
        }))
    }

    /// A tool opened a picture for this task: its thread may look at it.
    pub(crate) fn note_picture(&mut self, task: TaskId, content: &str) {
        if let Some(path) = picture_of(content)
            && let Ok(root) = self.thread_root(task)
            && let Ok(at) = HomePath::parse(&path)
            && let Ok(meta) = self
                .user_home()
                .and_then(|home| Ok(home.symlink_metadata(at.relative())?))
        {
            let opened = self.models.pictures.entry(root).or_default();
            opened.insert(path, FileId::of(&meta));
        }
    }

    fn pictures_for(&self, task: TaskId, request: &ChatRequest) -> (Vec<Shown>, Vec<String>) {
        let root = self.thread_root(task).ok();
        match root.and_then(|root| self.models.pictures.get(&root)) {
            Some(opened) => pictures_in(&request.messages, opened),
            None => pictures_in(&request.messages, &HashMap::new()),
        }
    }

    /// La source de Settings › Safety › Model sources qui garde cette
    /// tâche sur le modèle local, la plus stricte si plusieurs : le dossier
    /// son hub, son agent.
    pub(crate) fn model_source_for(&self, t: &crate::core::Task) -> Option<(String, Choice)> {
        let sources = &self.policy.exceptions.model_sources;
        sources
            .iter()
            .filter(|m| match m.target() {
                Some(("hub", id)) => t.hub.as_deref() == Some(id),
                Some(("agent", id)) => t.agent.as_ref().is_some_and(|a| a.as_str() == id),
                _ => false,
            })
            .map(|m| (m.scope.clone(), m.model))
            .max_by_key(|(_, model)| *model == Choice::LocalOnly)
    }

    /// Un appel au nuage a échoué pour quota (429) ou parce que le nuage
    /// est injoignable : Settings › Safety › model.quota / model.offline.
    /// « switch_to_local » : la tâche passe au modèle local (s'il existe) et
    /// l'appel se refait aussitôt ; « stop » : l'erreur n'est plus
    /// réessayée ; « wait » : la boucle réessaie plus tard, comme avant.
    fn cloud_failure(
        &mut self,
        ticket: &ModelTicket,
        mut error: ModelError,
    ) -> anyhow::Result<ModelError> {
        if ticket.request.location != Location::Cloud {
            return Ok(error);
        }
        if error.quota {
            self.cloud_limit(&error.detail, crate::core::now_ms());
        }
        let offline = !error.sent && error.retryable && !error.detail.starts_with("hubio-modeld");
        let cell = if error.quota {
            Cell::ModelQuota
        } else if offline {
            Cell::ModelOffline
        } else {
            return Ok(error);
        };
        let why = if error.quota { "quota" } else { "offline" };
        let local_allowed = self.policy.models.local && {
            let t = self.task(ticket.task)?;
            let local: Capability = "model:local:invoke".parse()?;
            t.agent
                .as_ref()
                .and_then(|a| self.components.get(a))
                .is_some_and(|m| {
                    labels::harden(
                        labels::for_models(t.labels, &self.policy.safety),
                        t.untrusted_from.as_deref(),
                        &local,
                        Self::evaluate_unlabeled(&self.policy, m, t, &local),
                        &self.policy.safety,
                    )
                    .decision
                        == Decision::Allow
                })
        };
        match self.policy.safety.get(cell) {
            Choice::SwitchToLocal if local_allowed => {
                self.emit(ticket.task, "model_fallback", json!({"why": why}))?;
                self.audit(
                    "core",
                    json!({"type": "model_switched", "task": ticket.task, "op": ticket.op, "to": "local", "why": why}),
                )?;
                error.retryable = true;
                error.fallback = true;
                error.detail = format!(
                    "{} (switching to the local model: {})",
                    error.detail,
                    crate::safety::Safety::cite(cell)
                );
            }
            Choice::Stop => {
                error.retryable = false;
                error.detail = format!(
                    "{} ({} is “stop”)",
                    error.detail,
                    crate::safety::Safety::cite(cell)
                );
            }
            _ => {}
        }
        Ok(error)
    }

    /// Conclut un appel : règle le budget, journalise, audite.
    pub fn finish_model(
        &mut self,
        ticket: ModelTicket,
        result: Result<ChatReply, ModelError>,
    ) -> Response {
        self.index.catalog.dirty = true;
        self.models
            .in_flight
            .remove(&(ticket.task, ticket.op.clone()));
        self.models.live.end(ticket.task);
        let response = match self.record_model(&ticket, result) {
            Ok(state) => Response::ok(state),
            Err(e) => Response::err(e.to_string()),
        };
        self.settle_hub_messages();
        response
    }

    fn record_model(
        &mut self,
        ticket: &ModelTicket,
        result: Result<ChatReply, ModelError>,
    ) -> anyhow::Result<ModelState> {
        let spent = spent_for(&ticket.request, ticket.pictures.len(), &result);
        let result = match result {
            Err(error) => Err(self.cloud_failure(ticket, error)?),
            ok => ok,
        };
        let blob = self.journal.put_blob(&serde_json::to_string(&result)?)?;
        let returned = Returned {
            op: ticket.op.clone(),
            result: blob_ref(&blob),
            spent,
        };
        self.emit(
            ticket.task,
            "model_returned",
            serde_json::to_value(returned)?,
        )?;
        let actor = self
            .task(ticket.task)?
            .agent
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default();
        let outcome = match &result {
            Ok(r) => json!({"model": r.model, "location": r.location, "stop": r.stop}),
            Err(e) => json!({"error": e.detail, "sent": e.sent}),
        };
        self.audit(
            &actor,
            json!({"type": "model_invoked", "task": ticket.task, "op": ticket.op, "tokens": spent.tokens, "cost_micro": spent.cost_micro, "outcome": outcome}),
        )?;
        Ok(match result {
            Ok(reply) => ModelState::Done { reply },
            Err(error) => ModelState::Failed { error },
        })
    }

    /// Applique les événements du relais (appelée par `Core::apply`).
    pub(crate) fn apply_models(&mut self, event: &TaskEvent) -> anyhow::Result<()> {
        let id = event.task;
        match event.kind.as_str() {
            "model_called" => {
                let c: Called = serde_json::from_value(event.body.clone())?;
                let request: ChatRequest = self
                    .journal
                    .render(&c.request)
                    .as_str()
                    .and_then(|s| serde_json::from_str(s).ok())
                    .ok_or_else(|| anyhow::anyhow!("model_called {}: unreadable request", c.op))?;
                let task = self.task_mut(id)?;
                task.reserved = budget::add(&task.reserved, &c.reserved);
                task.model_location = Some(c.location);
                self.models.ops.insert(
                    (id, c.op),
                    ModelOp {
                        request,
                        reserved: c.reserved,
                        result: None,
                    },
                );
            }
            // Quota ou hors ligne, Settings › Safety à « switch_to_local » :
            // la suite de la tâche sur le modèle local (le lieu ne passe
            // que du nuage vers le local).
            "model_fallback" => {
                self.task_mut(id)?.model_location = Some(Location::Local);
            }
            "model_returned" => {
                let r: Returned = serde_json::from_value(event.body.clone())?;
                let result: Option<Result<ChatReply, ModelError>> = self
                    .journal
                    .render(&r.result)
                    .as_str()
                    .and_then(|s| serde_json::from_str(s).ok());
                let reserved = self
                    .models
                    .ops
                    .get(&(id, r.op.clone()))
                    .map(|op| op.reserved)
                    .unwrap_or_default();
                let cloud = self
                    .models
                    .ops
                    .get(&(id, r.op.clone()))
                    .is_some_and(|op| op.request.location == Location::Cloud);
                if cloud && r.spent.cost_micro > 0 {
                    self.add_cloud_spend(event.ts_ms, r.spent.cost_micro);
                }
                let task = self.task_mut(id)?;
                task.reserved = budget::sub(&task.reserved, &reserved);
                task.spent = budget::add(&task.spent, &r.spent);
                if let Some(op) = self.models.ops.get_mut(&(id, r.op)) {
                    // Bloc expiré : l'appel est fini, sa réponse perdue.
                    op.result = Some(result.unwrap_or_else(|| {
                        Err(ModelError::before_send("answer expired (retention time)"))
                    }));
                }
            }
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod cloud_spend_tests {
    use crate::audit::AuditLog;
    use crate::core::Core;
    use crate::policy::Policy;

    fn now_ms() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64
    }

    /// Settings › Limits : la dépense du jour dans le nuage, remise à zéro
    /// chaque jour UTC ; 0 = pas de limite.
    #[test]
    fn the_daily_cloud_cap_counts_today_only() {
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.limits.cloud_cents_per_day = 200;
        core.add_cloud_spend(now_ms(), 1_500_000);
        assert!(!core.cloud_over_cap());
        core.add_cloud_spend(now_ms(), 500_000);
        assert!(core.cloud_over_cap(), "2 € dépensés aujourd'hui");
        // Hier ne compte plus.
        core.cloud_spend = (core.cloud_spend.0 - 1, 5_000_000);
        assert!(!core.cloud_over_cap());
        core.add_cloud_spend(now_ms(), 100);
        assert_eq!(core.cloud_spend.1, 100);
        // Une dépense datée d'hier (horloge reculée) n'efface pas le jour.
        core.add_cloud_spend(now_ms() - 86_400_000, 7);
        assert_eq!(core.cloud_spend.1, 100);
        core.limits.cloud_cents_per_day = 0;
        core.add_cloud_spend(now_ms(), u64::MAX);
        assert!(!core.cloud_over_cap());
    }
}

#[cfg(test)]
mod picture_tests {
    use super::*;
    use hubio_protocol::model::Role;

    fn result(id: &str, content: Value) -> Message {
        Message {
            role: Role::Tool,
            parts: vec![Part::ToolResult {
                id: id.into(),
                content: content.to_string(),
                is_error: false,
            }],
        }
    }

    #[test]
    fn only_the_pictures_the_thread_opened_are_shown() {
        let file = FileId {
            dev: 1,
            ino: 2,
            size: 3,
            changed: (4, 5),
        };
        let opened: HashMap<String, FileId> = (0..9)
            .map(|n| format!("~/Pictures/{n}.png"))
            .chain(["~/../etc/x.png".to_owned()])
            .map(|path| (path, file))
            .collect();
        // Written by the agent, never opened.
        let forged = result("f", json!({"picture": "~/Private/id.png"}));
        let outside = result("o", json!({"picture": "~/../etc/x.png"}));
        let text = result(
            "t",
            json!({"content": "a \"picture\": \"~/Pictures/1.png\""}),
        );
        // Another tool may well speak of a picture.
        let other = result("w", json!({"picture": "~/Pictures/1.png"}));
        let calls = ["f", "o", "t", "0", "1", "2", "3", "4", "5", "6", "7", "8"];
        let calls = calls.map(|id| Part::ToolCall {
            id: id.into(),
            name: "fs_read".into(),
            arguments: "{}".into(),
        });
        let calls = Message {
            role: Role::Assistant,
            parts: calls.into(),
        };
        let mut messages = vec![calls, forged, outside, text, other];
        let (shown, unseen) = pictures_in(&messages, &opened);
        assert!(shown.is_empty());
        assert_eq!(unseen, ["o", "f"]);
        messages.extend((0..9).map(|n| {
            result(
                &n.to_string(),
                json!({"picture": format!("~/Pictures/{n}.png")}),
            )
        }));
        let (shown, unseen) = pictures_in(&messages, &opened);
        let shown: Vec<&str> = shown.iter().map(|(id, ..)| id.as_str()).collect();
        assert_eq!(shown, ["8", "7", "6", "5"]);
        assert_eq!(unseen, ["4", "3", "2", "1", "0", "o", "f"]);
    }

    #[test]
    fn a_picture_that_is_gone_is_said_not_seen() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("notes.png"), "not a picture").unwrap();
        std::os::unix::fs::symlink("/etc/hostname", dir.path().join("link.png")).unwrap();
        let home =
            cap_std::fs::Dir::open_ambient_dir(dir.path(), cap_std::ambient_authority()).unwrap();
        for name in ["~/gone.png", "~/notes.png", "~/link.png"] {
            let path = HomePath::parse(name).unwrap();
            let file = home.symlink_metadata(path.relative());
            let file = FileId::of(&file.unwrap_or_else(|_| home.dir_metadata().unwrap()));
            assert!(read_picture(&home, &path, file).is_err(), "{name}");
        }
        // Another file took its place since a tool opened it.
        let path = HomePath::parse("~/notes.png").unwrap();
        let before = FileId::of(&home.symlink_metadata("notes.png").unwrap());
        std::fs::write(dir.path().join("new.png"), "something else").unwrap();
        std::fs::rename(dir.path().join("new.png"), dir.path().join("notes.png")).unwrap();
        let why = read_picture(&home, &path, before).unwrap_err().to_string();
        assert!(why.contains("changed"), "{why}");
        let mut messages = vec![result("a", json!({})), result("b", json!({}))];
        not_shown(&mut messages, "b", "gone");
        let said = |m: &Message| matches!(&m.parts[0], Part::ToolResult { content, .. } if content.contains("not seen it"));
        assert!(!said(&messages[0]) && said(&messages[1]));
    }
}
