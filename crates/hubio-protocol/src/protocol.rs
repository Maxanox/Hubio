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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Request {
    Ping,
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
    CompleteTask {
        component: ComponentId,
        task: TaskId,
        summary: String,
    },
    /// L'arrêt est possible à tout moment : les demandes en attente sont refusées.
    CancelTask {
        task: TaskId,
    },
    ListTasks,
    /// Un composant demande à exercer une capability dans le cadre d'une tâche.
    RequestCapability {
        component: ComponentId,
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
        component: ComponentId,
        request: RequestId,
        outcome: Outcome,
        detail: String,
    },
    /// Dernières entrées du journal d'audit.
    AuditTail {
        limit: usize,
    },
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
