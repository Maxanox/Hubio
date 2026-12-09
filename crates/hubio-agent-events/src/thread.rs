//! Le côté client : replier le fil en une vue prête à afficher.
//!
//! [`Thread`] est ce que l'interface fait des événements (son équivalent
//! TypeScript est `ui/src/lib/agent-events.ts`). Il sert aussi à vérifier que le
//! fil se suffit : replier les événements redonne l'état du projecteur.

use std::collections::BTreeMap;

use hubio_protocol::protocol::{Labels, RequestId, Resolution, Seq};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::event::{Event, EventKind, Role, TaskView, ToolStatus};
use crate::patch::{self, PatchError};

/// Un message complet ou en cours.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    pub role: Role,
    pub text: String,
    pub done: bool,
}

/// Un appel d'outil et ce qu'il est devenu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub tool: String,
    /// Les arguments reçus jusqu'ici (JSON, éventuellement incomplet).
    pub arguments: String,
    pub running: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<ToolStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    #[serde(default)]
    pub labels: Labels,
    pub undoable: bool,
}

/// Une demande d'approbation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Approval {
    pub request: RequestId,
    pub component: String,
    pub capabilities: Vec<String>,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call_id: Option<String>,
    /// `None` tant que personne n'a répondu.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approved: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<Resolution>,
}

/// Une entrée du fil, dans l'ordre d'arrivée.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "item", rename_all = "snake_case")]
pub enum Item {
    Message {
        id: String,
    },
    ToolCall {
        id: String,
    },
    Approval {
        request: RequestId,
    },
    /// Tout le reste (cycle de vie, refus, comptes rendus, extensions).
    Event {
        event: Box<Event>,
    },
}

/// Le fil replié.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Thread {
    /// Dernier numéro reçu : à passer en `after` pour reprendre.
    pub last: Seq,
    /// L'état, en JSON (les deltas s'y appliquent).
    pub state: Value,
    pub items: Vec<Item>,
    pub messages: BTreeMap<String, Message>,
    pub tool_calls: BTreeMap<String, ToolCall>,
    pub approvals: BTreeMap<RequestId, Approval>,
}

impl Thread {
    pub fn new() -> Self {
        Self::default()
    }

    /// L'état typé, s'il a été reçu.
    pub fn view(&self) -> Option<TaskView> {
        serde_json::from_value(self.state.clone()).ok()
    }

    /// Replie un événement. Une erreur veut dire que le client a manqué un
    /// événement : redemander le fil depuis le début.
    pub fn apply(&mut self, event: &Event) -> Result<(), PatchError> {
        self.last = self.last.max(event.seq);
        match &event.kind {
            EventKind::StateSnapshot { snapshot } => {
                self.state = serde_json::to_value(snapshot).expect("vue sérialisable");
            }
            EventKind::StateDelta { delta } => patch::apply(&mut self.state, delta)?,
            EventKind::TextMessageStart { message_id, role } => {
                self.items.push(Item::Message {
                    id: message_id.clone(),
                });
                self.messages.insert(
                    message_id.clone(),
                    Message {
                        id: message_id.clone(),
                        role: *role,
                        text: String::new(),
                        done: false,
                    },
                );
            }
            EventKind::TextMessageContent { message_id, delta } => {
                if let Some(m) = self.messages.get_mut(message_id) {
                    m.text.push_str(delta);
                }
            }
            EventKind::TextMessageEnd { message_id } => {
                if let Some(m) = self.messages.get_mut(message_id) {
                    m.done = true;
                }
            }
            EventKind::ToolCallStart { call_id, tool, .. } => {
                // Un appel rejoué garde sa place dans le fil.
                if !self.tool_calls.contains_key(call_id) {
                    self.items.push(Item::ToolCall {
                        id: call_id.clone(),
                    });
                }
                self.tool_calls.insert(
                    call_id.clone(),
                    ToolCall {
                        id: call_id.clone(),
                        tool: tool.clone(),
                        arguments: String::new(),
                        running: false,
                        status: None,
                        result: None,
                        labels: Labels::default(),
                        undoable: false,
                    },
                );
            }
            EventKind::ToolCallArgs { call_id, delta } => {
                if let Some(c) = self.tool_calls.get_mut(call_id) {
                    c.arguments.push_str(delta);
                }
            }
            EventKind::ToolCallEnd { .. } => {}
            EventKind::ToolCallRunning { call_id } => {
                if let Some(c) = self.tool_calls.get_mut(call_id) {
                    c.running = true;
                }
            }
            EventKind::ToolCallResult {
                call_id,
                status,
                content,
                labels,
                undoable,
                ..
            } => {
                if let Some(c) = self.tool_calls.get_mut(call_id) {
                    c.running = false;
                    c.status = Some(*status);
                    c.result = Some(content.clone());
                    c.labels = *labels;
                    c.undoable = *undoable;
                }
            }
            EventKind::ApprovalRequested {
                request,
                component,
                capabilities,
                reason,
                call_id,
            } => {
                self.items.push(Item::Approval { request: *request });
                self.approvals.insert(
                    *request,
                    Approval {
                        request: *request,
                        component: component.clone(),
                        capabilities: capabilities.clone(),
                        reason: reason.clone(),
                        call_id: call_id.clone(),
                        approved: None,
                        resolution: None,
                    },
                );
            }
            EventKind::ApprovalResolved {
                request,
                approved,
                resolution,
                ..
            } => {
                if let Some(a) = self.approvals.get_mut(request) {
                    a.approved = Some(*approved);
                    a.resolution = *resolution;
                }
            }
            _ => self.items.push(Item::Event {
                event: Box::new(event.clone()),
            }),
        }
        Ok(())
    }
}
