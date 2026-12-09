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
    /// L'utilisateur approuve ou refuse une demande.
    Resolve {
        request: RequestId,
        approve: bool,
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
            // Un agent ne voit que ses propres demandes (vérifié par le cœur).
            Request::RequestStatus { .. } => Audience::Any,
            Request::CreateTask { .. }
            | Request::CancelTask { .. }
            | Request::ListTasks
            | Request::ListPending
            | Request::Resolve { .. }
            | Request::AuditTail { .. } => Audience::User,
            Request::CompleteTask { .. }
            | Request::MyTasks { .. }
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
