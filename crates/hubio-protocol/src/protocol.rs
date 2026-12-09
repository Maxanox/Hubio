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
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Request {
    Ping,
    /// Qui le cœur pense que vous êtes (rôle et composant).
    Whoami,
    /// Composants connus du cœur (lus depuis leurs `hubio.toml`).
    ListComponents,
    /// Une tâche est toujours créée par l'utilisateur, avec un budget d'actions,
    /// et peut être confiée à un agent (le seul qui pourra agir pour elle).
    CreateTask {
        description: String,
        budget: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent: Option<ComponentId>,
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
    /// L'arrêt est possible à tout moment : les demandes en attente sont refusées.
    CancelTask {
        task: TaskId,
    },
    ListTasks,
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
    /// Suspend une tâche (réversible) : ses demandes sont refusées tant
    /// qu'elle est en pause.
    PauseTask {
        task: TaskId,
    },
    ResumeTask {
        task: TaskId,
    },
    /// Un composant demande à exercer une capability dans le cadre d'une tâche.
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
            Request::CancelTask { .. } => "cancel_task",
            Request::ListTasks => "list_tasks",
            Request::MyTasks { .. } => "my_tasks",
            Request::TaskJournal { .. } => "task_journal",
            Request::WaitEvents { .. } => "wait_events",
            Request::TaskEvents { .. } => "task_events",
            Request::PauseTask { .. } => "pause_task",
            Request::ResumeTask { .. } => "resume_task",
            Request::RequestCapability { .. } => "request_capability",
            Request::RequestStatus { .. } => "request_status",
            Request::ListPending => "list_pending",
            Request::Resolve { .. } => "resolve",
            Request::Report { .. } => "report",
            Request::AuditTail { .. } => "audit_tail",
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
            | Request::ListPending
            | Request::Resolve { .. }
            | Request::TaskEvents { .. }
            | Request::PauseTask { .. }
            | Request::ResumeTask { .. }
            | Request::AuditTail { .. } => Audience::User,
            Request::CompleteTask { .. }
            | Request::MyTasks { .. }
            | Request::TaskJournal { .. }
            | Request::RequestCapability { .. }
            | Request::Report { .. } => Audience::Agent,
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
