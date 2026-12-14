//! La projection : le journal d'une tâche devient le fil d'événements.

use std::collections::{BTreeMap, BTreeSet};

use hubio_protocol::budget::{self, Budget};
use hubio_protocol::protocol::{Labels, RequestId, Seq, TaskEvent};
use serde_json::{Value, json};

use crate::event::{
    Event, EventKind, Role, RunOutcome, RunStatus, SuspendReason, TaskView, ToolStatus,
};
use crate::patch;

/// Traduit, dans l'ordre, les événements du journal **d'une seule tâche**,
/// rendus (blocs chiffrés remplacés par leur texte).
///
/// Sans entrée-sortie et déterministe : rejouer le même journal donne le
/// même fil. Le cœur peut donc refaire la projection à chaque demande, et
/// un client peut reprendre où il s'était arrêté.
#[derive(Debug, Default, Clone)]
pub struct Projector {
    view: Option<TaskView>,
    paused: bool,
    terminal: Option<RunStatus>,
    /// Demande → appel d'outil.
    calls: BTreeMap<RequestId, String>,
    /// Demandes déjà comptées comme autorisées.
    allowed: BTreeSet<RequestId>,
}

/// Le fil complet d'un journal.
pub fn project(events: &[TaskEvent]) -> Vec<Event> {
    project_after(events, 0)
}

/// Le fil après `after` : tout le journal est relu (l'état en dépend), seuls
/// les événements de numéro supérieur sont rendus.
pub fn project_after(events: &[TaskEvent], after: Seq) -> Vec<Event> {
    let mut projector = Projector::new();
    events
        .iter()
        .flat_map(|e| {
            let out = projector.push(e);
            if e.seq > after { out } else { Vec::new() }
        })
        .collect()
}

fn text(body: &Value, key: &str) -> String {
    match &body[key] {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn from<T: serde::de::DeserializeOwned>(body: &Value, key: &str) -> Option<T> {
    serde_json::from_value(body[key].clone()).ok()
}

/// Une valeur gardée en JSON dans un bloc du journal : une fois le bloc
/// rendu, c'est une chaîne (ou `null` s'il a été effacé).
fn packed<T: serde::de::DeserializeOwned>(body: &Value, key: &str) -> Option<T> {
    serde_json::from_str(body[key].as_str()?).ok()
}

impl Projector {
    pub fn new() -> Self {
        Self::default()
    }

    /// L'état courant, une fois la tâche créée.
    pub fn view(&self) -> Option<&TaskView> {
        self.view.as_ref()
    }

    /// Traduit un événement du journal. Rend les événements du fil qu'il
    /// produit (souvent un seul, parfois aucun ou plusieurs).
    pub fn push(&mut self, source: &TaskEvent) -> Vec<Event> {
        let mut kinds = Vec::new();
        let body = &source.body;

        let Some(before) = self.view.clone() else {
            if source.kind == "task_created" {
                let limits = from::<Budget>(body, "limits").unwrap_or(Budget {
                    actions: from(body, "budget").unwrap_or(0),
                    ..Budget::default()
                });
                let view = TaskView {
                    status: RunStatus::Running,
                    suspended: None,
                    exhausted: None,
                    goal: text(body, "description"),
                    agent: from(body, "agent"),
                    limits,
                    actions_used: 0,
                    tools: None,
                    pending: Vec::new(),
                    labels: Labels::default(),
                    todo: Vec::new(),
                    questions: Vec::new(),
                };
                kinds.push(EventKind::RunStarted {
                    goal: view.goal.clone(),
                    agent: view.agent.clone(),
                    limits,
                });
                kinds.push(EventKind::StateSnapshot {
                    snapshot: view.clone(),
                });
                self.view = Some(view);
            } else {
                kinds.push(raw(source));
            }
            return self.wrap(source, kinds);
        };

        self.translate(source, &mut kinds);
        self.refresh();

        let after = self.view.clone().expect("vue présente");
        let delta = patch::diff(
            &serde_json::to_value(&before).expect("vue sérialisable"),
            &serde_json::to_value(&after).expect("vue sérialisable"),
        );
        if !delta.is_empty() {
            // `run_finished` et `run_error` restent les derniers du fil.
            let at = kinds
                .iter()
                .position(|k| {
                    matches!(
                        k,
                        EventKind::RunFinished { .. } | EventKind::RunError { .. }
                    )
                })
                .unwrap_or(kinds.len());
            kinds.insert(at, EventKind::StateDelta { delta });
        }
        if !after.status.is_terminal() {
            match (before.suspended, after.suspended) {
                (old, Some(reason)) if old != Some(reason) => kinds.push(EventKind::RunSuspended {
                    reason,
                    dimension: after.exhausted.filter(|_| reason == SuspendReason::Budget),
                }),
                (Some(_), None) => kinds.push(EventKind::RunResumed),
                _ => {}
            }
        }
        self.wrap(source, kinds)
    }

    fn wrap(&self, source: &TaskEvent, kinds: Vec<EventKind>) -> Vec<Event> {
        kinds
            .into_iter()
            .map(|kind| Event {
                seq: source.seq,
                ts_ms: source.ts_ms,
                task: source.task,
                kind,
            })
            .collect()
    }

    fn view_mut(&mut self) -> &mut TaskView {
        self.view.as_mut().expect("vue présente")
    }

    /// Compte une demande autorisée, une seule fois.
    fn allow(&mut self, request: RequestId) {
        if self.allowed.insert(request) {
            let view = self.view_mut();
            view.actions_used = view.actions_used.saturating_add(1);
        }
    }

    /// Une demande vient d'être évaluée (`capability_requested` ou
    /// `tool_called`).
    fn verdict(&mut self, body: &Value, call_id: Option<String>, kinds: &mut Vec<EventKind>) {
        let request: RequestId = from(body, "request").unwrap_or(0);
        let state = &body["state"];
        let why = text(state, "reason");
        let capabilities: Vec<String> = match from::<Vec<String>>(body, "capabilities") {
            Some(list) if !list.is_empty() => {
                // La capability qui a décidé d'abord.
                let deciding = text(body, "capability");
                let mut list: Vec<String> = list.into_iter().filter(|c| *c != deciding).collect();
                list.insert(0, deciding);
                list
            }
            _ => vec![text(body, "capability")],
        };
        match state["status"].as_str() {
            Some("allowed") => self.allow(request),
            Some("pending") => {
                self.view_mut().pending.push(request);
                kinds.push(EventKind::ApprovalRequested {
                    request,
                    component: text(body, "component"),
                    capabilities,
                    reason: text(body, "reason"),
                    call_id,
                });
            }
            _ => {
                kinds.push(EventKind::ActionDenied {
                    request,
                    capability: capabilities[0].clone(),
                    reason: why.clone(),
                    call_id: call_id.clone(),
                });
                if let Some(call_id) = call_id {
                    kinds.push(denied_result(call_id, why));
                }
            }
        }
    }

    fn translate(&mut self, source: &TaskEvent, kinds: &mut Vec<EventKind>) {
        let body = &source.body;
        match source.kind.as_str() {
            "capability_requested" => self.verdict(body, None, kinds),
            "tool_called" => {
                let call_id = text(body, "op");
                if let Some(request) = from::<RequestId>(body, "request") {
                    self.calls.insert(request, call_id.clone());
                }
                kinds.push(EventKind::ToolCallStart {
                    call_id: call_id.clone(),
                    tool: text(body, "tool"),
                    parent_message_id: from(body, "message_id"),
                });
                kinds.push(EventKind::ToolCallArgs {
                    call_id: call_id.clone(),
                    delta: text(body, "arguments"),
                });
                kinds.push(EventKind::ToolCallEnd {
                    call_id: call_id.clone(),
                });
                self.verdict(body, Some(call_id), kinds);
            }
            // Un appel refusé d'emblée par le cœur (outil inconnu ou absent
            // de la tâche, arguments invalides) : une étape en erreur, avec
            // la raison, pour que l'on voie ce qui a échoué.
            "tool_rejected" => {
                let call_id = text(body, "op");
                kinds.push(EventKind::ToolCallStart {
                    call_id: call_id.clone(),
                    tool: text(body, "tool"),
                    parent_message_id: None,
                });
                kinds.push(EventKind::ToolCallArgs {
                    call_id: call_id.clone(),
                    delta: text(body, "arguments"),
                });
                kinds.push(EventKind::ToolCallEnd {
                    call_id: call_id.clone(),
                });
                kinds.push(EventKind::ToolCallResult {
                    call_id,
                    status: ToolStatus::Error,
                    content: text(body, "message"),
                    truncated: false,
                    labels: Labels::default(),
                    undoable: false,
                });
            }
            "request_resolved" => {
                let request: RequestId = from(body, "request").unwrap_or(0);
                let approved = body["state"]["status"] == "allowed";
                let reason = text(&body["state"], "reason");
                self.view_mut().pending.retain(|r| *r != request);
                if approved {
                    self.allow(request);
                }
                kinds.push(EventKind::ApprovalResolved {
                    request,
                    approved,
                    resolution: from(body, "decision"),
                    reason: reason.clone(),
                });
                if !approved && let Some(call_id) = self.calls.get(&request) {
                    kinds.push(denied_result(call_id.clone(), reason));
                }
            }
            "action_reported" => kinds.push(EventKind::ActionReported {
                request: from(body, "request").unwrap_or(0),
                outcome: from(body, "outcome").unwrap_or(hubio_protocol::protocol::Outcome::Done),
                detail: text(body, "detail"),
            }),
            "limit_reached" => self.view_mut().exhausted = from(body, "dimension"),
            "budget_extended" => {
                let extra: Budget = from(body, "extra").unwrap_or_default();
                let view = self.view_mut();
                view.limits = budget::extend(&view.limits, &extra);
                view.exhausted = None;
            }
            // L'utilisateur a défait une écriture (undo_task).
            "undone" => kinds.push(EventKind::Custom {
                name: "undone".into(),
                value: json!({"op": text(body, "op"), "ok": body["ok"] == true, "message": text(body, "message")}),
            }),
            // L'utilisateur a levé une étiquette (relabel_task).
            "label_removed" => {
                let remove: Labels = from(body, "remove").unwrap_or_default();
                let view = self.view_mut();
                view.labels = view.labels.minus(remove);
                kinds.push(EventKind::Custom {
                    name: "label_removed".into(),
                    value: json!({"remove": remove, "reason": text(body, "reason")}),
                });
            }
            "suspended" => self.paused = true,
            "resumed" => self.paused = false,
            "task_completed" => {
                self.finish(RunStatus::Done, kinds);
                kinds.push(EventKind::RunFinished {
                    outcome: RunOutcome::Done,
                    summary: Some(text(body, "summary")),
                });
            }
            "task_cancelled" => {
                self.finish(RunStatus::Cancelled, kinds);
                kinds.push(EventKind::RunFinished {
                    outcome: RunOutcome::Cancelled,
                    summary: None,
                });
            }
            "task_failed" => {
                self.finish(RunStatus::Failed, kinds);
                let message = ["error", "reason", "message"]
                    .iter()
                    .map(|k| text(body, k))
                    .find(|m| !m.is_empty())
                    .unwrap_or_else(|| "failed".into());
                kinds.push(EventKind::RunError { message });
            }
            "loop_started" => self.view_mut().tools = from(body, "tools"),
            // La liste de tâches de l'agent : un `state_delta` (`todo`).
            // Une question à l'utilisateur et sa réponse : `state_delta`
            // (`questions`), et la tâche attend tant qu'il n'a pas répondu.
            "question_asked" => {
                if let Some(q) = packed(body, "question") {
                    self.view_mut().questions.push(q);
                }
            }
            "question_answered" => {
                let request = body["request"].as_u64();
                let choice = body["choice"].as_u64().map(|c| c as u32);
                if let Some(q) = self
                    .view_mut()
                    .questions
                    .iter_mut()
                    .find(|q| Some(q.request) == request)
                {
                    q.choice = choice;
                }
            }
            "todo_updated" => self.view_mut().todo = packed(body, "items").unwrap_or_default(),
            "tool_started" => kinds.push(EventKind::ToolCallRunning {
                call_id: text(body, "op"),
            }),
            "tool_returned" => {
                let labels: Labels = from(body, "labels").unwrap_or_default();
                let view = self.view_mut();
                view.labels = view.labels.union(labels);
                let status = if body["indeterminate"] == true {
                    ToolStatus::Indeterminate
                } else if body["is_error"] == true {
                    ToolStatus::Error
                } else {
                    ToolStatus::Done
                };
                kinds.push(EventKind::ToolCallResult {
                    call_id: text(body, "op"),
                    status,
                    content: text(body, "content"),
                    truncated: body["truncated"] == true,
                    labels,
                    undoable: !body["undo"].is_null(),
                });
            }
            // Appels de modèle relayés par le cœur.
            "model_called" => kinds.push(EventKind::StepStarted {
                step: format!("model:{}", text(body, "op")),
            }),
            "model_returned" => {
                let op = text(body, "op");
                let result: Value = match &body["result"] {
                    Value::String(s) => serde_json::from_str(s).unwrap_or(Value::Null),
                    other => other.clone(),
                };
                if is_compaction(&op) {
                    // Le résumé du contexte n'est pas une réponse à
                    // l'utilisateur : une ligne dans le fil, sans le texte.
                    kinds.push(EventKind::Custom {
                        name: "context_compacted".into(),
                        value: json!({"op": op, "ok": result.get("Ok").is_some()}),
                    });
                } else if let Some(reply) = result.get("Ok") {
                    // Le modèle qui a répondu, pour l'afficher dans la conversation.
                    if let Some(model) = reply["model"].as_str().filter(|m| !m.is_empty()) {
                        kinds.push(EventKind::Custom {
                            name: "model_used".into(),
                            value: json!({"model": model, "location": reply["location"]}),
                        });
                    }
                    let text: String = reply["message"]["parts"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|p| p["type"] == "text")
                        .filter_map(|p| p["text"].as_str())
                        .collect();
                    if !text.is_empty() {
                        let message_id = format!("model:{op}");
                        kinds.push(EventKind::TextMessageStart {
                            message_id: message_id.clone(),
                            role: Role::Assistant,
                        });
                        kinds.push(EventKind::TextMessageContent {
                            message_id: message_id.clone(),
                            delta: text,
                        });
                        kinds.push(EventKind::TextMessageEnd { message_id });
                    }
                } else if let Some(error) = result.get("Err") {
                    kinds.push(EventKind::Custom {
                        name: "model_error".into(),
                        value: json!({"op": op, "detail": error["detail"], "retryable": error["retryable"]}),
                    });
                }
                kinds.push(EventKind::StepFinished {
                    step: format!("model:{op}"),
                });
            }
            // Écrits par la boucle (étape 5 du plan du harness).
            "turn_started" | "turn_finished" => {
                let step = match &body["step"] {
                    Value::String(s) => s.clone(),
                    _ => format!("turn:{}", text(body, "turn")),
                };
                kinds.push(if source.kind == "turn_started" {
                    EventKind::StepStarted { step }
                } else {
                    EventKind::StepFinished { step }
                });
            }
            "message" => {
                let message_id = text(body, "message_id");
                let role = from(body, "role").unwrap_or(Role::Assistant);
                kinds.push(EventKind::TextMessageStart {
                    message_id: message_id.clone(),
                    role,
                });
                kinds.push(EventKind::TextMessageContent {
                    message_id: message_id.clone(),
                    delta: text(body, "content"),
                });
                kinds.push(EventKind::TextMessageEnd { message_id });
            }
            _ => kinds.push(raw(source)),
        }
    }

    /// Fin de tâche : les demandes en attente sont refusées, comme dans le
    /// cœur.
    fn finish(&mut self, status: RunStatus, kinds: &mut Vec<EventKind>) {
        self.terminal = Some(status);
        let pending = std::mem::take(&mut self.view_mut().pending);
        for request in pending {
            kinds.push(EventKind::ApprovalResolved {
                request,
                approved: false,
                resolution: None,
                reason: "task stopped".into(),
            });
            if let Some(call_id) = self.calls.get(&request) {
                kinds.push(denied_result(call_id.clone(), "task stopped".into()));
            }
        }
    }

    /// Dérive le statut, avec la même priorité que le cœur : pause, puis
    /// budget, puis approbation.
    fn refresh(&mut self) {
        let paused = self.paused;
        let terminal = self.terminal;
        let view = self.view_mut();
        if let Some(status) = terminal {
            view.status = status;
            view.suspended = None;
            return;
        }
        view.suspended = if paused {
            Some(SuspendReason::Paused)
        } else if view.exhausted.is_some() {
            Some(SuspendReason::Budget)
        } else if !view.pending.is_empty() || view.questions.iter().any(|q| q.choice.is_none()) {
            Some(SuspendReason::Approval)
        } else {
            None
        };
        view.status = if view.suspended.is_some() {
            RunStatus::Suspended
        } else {
            RunStatus::Running
        };
    }
}

/// L'op d'un appel de résumé de la boucle (`<tâche>.<tour>.compact<n>`,
/// voir `hubio-agent::context`).
fn is_compaction(op: &str) -> bool {
    op.split('.')
        .nth(2)
        .is_some_and(|rank| rank.starts_with("compact"))
}

fn denied_result(call_id: String, reason: String) -> EventKind {
    EventKind::ToolCallResult {
        call_id,
        status: ToolStatus::Denied,
        content: reason,
        truncated: false,
        labels: Labels::default(),
        undoable: false,
    }
}

fn raw(source: &TaskEvent) -> EventKind {
    EventKind::Raw {
        kind: source.kind.clone(),
        body: source.body.clone(),
    }
}
