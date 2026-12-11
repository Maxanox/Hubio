//! Les événements du protocole et l'état d'une tâche vu par l'interface.

use hubio_protocol::budget::{Budget, Dimension};
use hubio_protocol::protocol::{Labels, Outcome, RequestId, Resolution, Seq, TaskId};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::patch::PatchOp;

/// Un événement du fil d'une tâche.
///
/// `seq` est le numéro de l'événement du journal dont il est tiré : un même
/// événement du journal peut en donner plusieurs, qui partagent ce numéro et
/// arrivent toujours ensemble. Pour reprendre le fil, un client redemande les
/// événements après le dernier `seq` reçu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub seq: Seq,
    pub ts_ms: u64,
    pub task: TaskId,
    #[serde(flatten)]
    pub kind: EventKind,
}

/// Ce qui s'est passé. Sérialisé avec un champ `type` en `snake_case`, à
/// plat dans [`Event`] : `{"seq": 4, "ts_ms": …, "task": 1, "type":
/// "tool_call_start", "call_id": "…", "tool": "fs_move"}`.
///
/// Les familles reprennent celles d'AG-UI (cycle de vie, messages, appels
/// d'outils, état, extension) ; les approbations sont propres à Hubio.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EventKind {
    // --- Cycle de vie (AG-UI : RUN_*, STEP_*) ---
    /// La tâche est créée. Toujours le premier événement, suivi d'un
    /// [`EventKind::StateSnapshot`].
    RunStarted {
        /// Ce que l'utilisateur a demandé (vide si le bloc a expiré).
        goal: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent: Option<String>,
        limits: Budget,
    },
    /// La tâche s'arrête de progresser, ou change de raison d'attendre.
    RunSuspended {
        reason: SuspendReason,
        /// La dimension épuisée, si la raison est le budget.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dimension: Option<Dimension>,
    },
    /// La tâche repart.
    RunResumed,
    /// La tâche est finie : terminée par l'agent ou annulée.
    RunFinished {
        outcome: RunOutcome,
        /// Le compte rendu de l'agent, quand il a terminé.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        summary: Option<String>,
    },
    /// La tâche a échoué.
    RunError { message: String },
    /// Une étape commence (un tour de la boucle, à partir de l'étape 5).
    StepStarted { step: String },
    /// Une étape se termine.
    StepFinished { step: String },

    // --- Messages (AG-UI : TEXT_MESSAGE_*) ---
    /// Un message commence. Le texte arrive par morceaux.
    TextMessageStart { message_id: String, role: Role },
    /// Un morceau du message.
    TextMessageContent { message_id: String, delta: String },
    /// Le message est complet.
    TextMessageEnd { message_id: String },

    // --- Appels d'outils (AG-UI : TOOL_CALL_*) ---
    /// L'agent appelle un outil. `call_id` est la clé d'idempotence (`op`)
    /// de l'appel.
    ToolCallStart {
        call_id: String,
        tool: String,
        /// Le message de l'agent qui contient l'appel, s'il est connu.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent_message_id: Option<String>,
    },
    /// Un morceau des arguments, en JSON. Concaténés, les morceaux forment
    /// un objet JSON.
    ToolCallArgs { call_id: String, delta: String },
    /// Les arguments sont complets.
    ToolCallEnd { call_id: String },
    /// Le cœur exécute l'outil (propre à Hubio : l'exécution est séparée de
    /// l'appel par la politique et parfois par l'utilisateur).
    ToolCallRunning { call_id: String },
    /// Le résultat de l'outil, ou la raison pour laquelle il n'a pas tourné.
    ToolCallResult {
        call_id: String,
        status: ToolStatus,
        content: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        truncated: bool,
        #[serde(default)]
        labels: Labels,
        /// L'action peut être annulée (étape 8 du plan).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        undoable: bool,
    },

    // --- Approbations (propres à Hubio ; AG-UI en fait des « interrupts ») ---
    /// Une action attend la réponse de l'utilisateur (`resolve`).
    ApprovalRequested {
        request: RequestId,
        component: String,
        /// Les capabilities en jeu ; la première est celle qui a décidé.
        capabilities: Vec<String>,
        /// Ce que l'agent dit vouloir faire.
        reason: String,
        /// L'appel d'outil concerné, s'il y en a un.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        call_id: Option<String>,
    },
    /// L'utilisateur a répondu, ou la tâche s'est arrêtée avant.
    ApprovalResolved {
        request: RequestId,
        approved: bool,
        /// La réponse de l'utilisateur, absente si la tâche s'est arrêtée.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        resolution: Option<Resolution>,
        reason: String,
    },
    /// La politique a refusé une action sans rien demander.
    ActionDenied {
        request: RequestId,
        capability: String,
        reason: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        call_id: Option<String>,
    },
    /// Un agent rend compte d'une action faite par lui-même (ancien
    /// parcours, sans courtier).
    ActionReported {
        request: RequestId,
        outcome: Outcome,
        detail: String,
    },

    // --- État (AG-UI : STATE_SNAPSHOT, STATE_DELTA) ---
    /// L'état complet de la tâche.
    StateSnapshot { snapshot: TaskView },
    /// Ce qui a changé dans l'état, en JSON Patch (RFC 6902).
    StateDelta { delta: Vec<PatchOp> },

    // --- Extension (AG-UI : CUSTOM, RAW) ---
    /// Un événement d'une extension, nommé.
    Custom { name: String, value: Value },
    /// Un événement du journal que cette version ne sait pas traduire,
    /// transmis tel quel : un client ancien ne perd rien.
    Raw { kind: String, body: Value },
}

/// Qui parle dans un message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    User,
    Assistant,
    /// Le raisonnement du modèle, montré à part (AG-UI en fait une famille
    /// d'événements séparée).
    Reasoning,
}

/// Comment s'est fini un appel d'outil.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolStatus {
    Done,
    /// L'outil a tourné et rendu une erreur.
    Error,
    /// Refusé par la politique ou par l'utilisateur : rien n'a tourné.
    Denied,
    /// Le cœur s'est arrêté pendant une écriture : vérifier avant de refaire.
    Indeterminate,
}

/// Fin d'une tâche, hors échec.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunOutcome {
    Done,
    Cancelled,
}

/// Où en est la tâche. Mêmes valeurs que `state` dans `list_tasks`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Running,
    Suspended,
    Done,
    Cancelled,
    Failed,
}

impl RunStatus {
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Done | Self::Cancelled | Self::Failed)
    }
}

/// Pourquoi une tâche attend, de la raison la plus forte à la plus faible.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SuspendReason {
    Paused,
    Budget,
    Approval,
}

/// L'état d'une tâche tel que l'interface le suit : ce qu'envoie
/// [`EventKind::StateSnapshot`], et à quoi s'appliquent les
/// [`EventKind::StateDelta`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaskView {
    pub status: RunStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suspended: Option<SuspendReason>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exhausted: Option<Dimension>,
    pub goal: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    /// Limites (0 = pas de limite sur cette dimension).
    pub limits: Budget,
    /// Actions autorisées jusqu'ici (consommées ou en cours). Les autres
    /// dimensions consommées se lisent dans `list_tasks`.
    pub actions_used: u32,
    /// Les outils de la tâche, une fois figés.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<String>>,
    /// Les demandes qui attendent l'utilisateur.
    pub pending: Vec<RequestId>,
    /// Étiquettes de ce que la tâche a lu.
    #[serde(default)]
    pub labels: Labels,
    /// La liste de tâches publiée par l'agent (`todo_write`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub todo: Vec<hubio_protocol::model::TodoItem>,
    /// Les questions posées à l'utilisateur (`ask_user`), avec leur
    /// réponse une fois donnée.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub questions: Vec<hubio_protocol::model::Question>,
}
