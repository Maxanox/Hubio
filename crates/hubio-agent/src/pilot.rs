//! Le pilote : exécute les effets de la boucle en parlant au cœur, et rend
//! les réponses à la boucle comme événements.
//!
//! Il ne fait d'entrée-sortie qu'à travers [`Port`] : le lanceur branche la
//! socket du cœur, les tests un cœur en mémoire. L'attente entre deux
//! réessais passe par une fonction fournie (`sleep`), pour la même raison.
//!
//! Reprise : relancer [`run_task`] sur une tâche déjà commencée rejoue la
//! boucle depuis le début. Le cœur rend la réponse enregistrée de chaque
//! opération déjà faite (même `op`), sans la refaire ni la débiter.

use hubio_manifest::ComponentId;
use hubio_protocol::model::{ModelRequest, ModelState};
use hubio_protocol::protocol::{Request, Response, Seq, TaskEvent, TaskId, ToolState};
use serde_json::Value;

use crate::machine::{
    Effect, Event, Exchange, HubContext, Loop, LoopConfig, Outcome, State, ToolCall, ToolSpec,
};

/// Échanges précédents d'un hub rappelés à un agent qui converse.
pub const HUB_EXCHANGES: usize = 6;

/// Un canal vers le cœur : une requête, une réponse.
pub trait Port {
    fn call(&mut self, request: Request) -> anyhow::Result<Response>;
}

/// La socket du cœur, pour le lanceur.
impl Port for hubio_protocol::client::CoreClient {
    fn call(&mut self, request: Request) -> anyhow::Result<Response> {
        hubio_protocol::client::CoreClient::call(self, &request)
    }
}

/// Réglages du pilote.
pub struct Pilot<'a, P: Port> {
    pub port: P,
    /// En mode développement seulement (`hubiod --identity declared`).
    pub component: Option<ComponentId>,
    /// Attente longue sur le journal, en millisecondes.
    pub wait_ms: u32,
    pub sleep: &'a mut dyn FnMut(u64),
    /// Pour les tests de reprise : s'arrêter après tant d'effets.
    pub max_effects: Option<usize>,
}

fn result(response: Response) -> anyhow::Result<Value> {
    anyhow::ensure!(
        response.ok,
        "le cœur refuse : {}",
        response.error.unwrap_or_default()
    );
    Ok(response.result.unwrap_or(Value::Null))
}

impl<P: Port> Pilot<'_, P> {
    fn call(&mut self, request: Request) -> anyhow::Result<Value> {
        result(self.port.call(request)?)
    }

    /// Les outils de la tâche, figés par le cœur au premier appel.
    pub fn tools(&mut self, task: TaskId) -> anyhow::Result<Vec<ToolSpec>> {
        let tools = self.call(Request::ListTools {
            component: self.component.clone(),
            task,
        })?;
        Ok(tools
            .as_array()
            .into_iter()
            .flatten()
            .map(|t| ToolSpec {
                name: t["name"].as_str().unwrap_or_default().to_owned(),
                read_only: t["effect"] == "read",
            })
            .collect())
    }

    /// Le dernier événement connu de la tâche : on n'attendra que la suite.
    fn last_seq(&mut self, task: TaskId) -> anyhow::Result<Seq> {
        let tasks = self.call(Request::MyTasks {
            component: self.component.clone(),
        })?;
        Ok(tasks
            .as_array()
            .into_iter()
            .flatten()
            .find(|t| t["id"] == task)
            .and_then(|t| t["last"].as_u64())
            .unwrap_or(0))
    }

    fn invoke(&mut self, request: ModelRequest) -> anyhow::Result<Event> {
        let op = request.op.clone();
        let state: ModelState = serde_json::from_value(self.call(Request::InvokeModel {
            component: self.component.clone(),
            request,
        })?)?;
        Ok(match state {
            ModelState::Done { reply } => Event::ModelReplied { op, reply },
            ModelState::Failed { error } => Event::ModelFailed { op, error },
            ModelState::Denied { request, reason } => Event::ModelDenied {
                op,
                request,
                reason,
            },
        })
    }

    fn tool(&mut self, task: TaskId, call: ToolCall) -> anyhow::Result<Event> {
        let state: ToolState = serde_json::from_value(self.call(Request::CallTool {
            component: self.component.clone(),
            task,
            op: call.op.clone(),
            name: call.name,
            arguments: call.arguments,
            reason: call.reason,
        })?)?;
        Ok(Event::ToolSettled { op: call.op, state })
    }

    /// Attend un événement de la tâche qui intéresse la boucle.
    fn wait(&mut self, task: TaskId, after: &mut Seq) -> anyhow::Result<Vec<Event>> {
        loop {
            let events: Vec<TaskEvent> =
                serde_json::from_value(self.call(Request::WaitEvents {
                    component: self.component.clone(),
                    after: *after,
                    timeout_ms: self.wait_ms,
                })?)?;
            *after = events
                .iter()
                .map(|e| e.seq)
                .max()
                .unwrap_or(*after)
                .max(*after);
            let mine: Vec<Event> = events
                .iter()
                .filter(|e| e.task == task)
                .filter_map(Event::from_journal)
                .collect();
            if !mine.is_empty() {
                return Ok(mine);
            }
        }
    }

    /// Fait tourner la boucle d'une tâche jusqu'à sa fin. Rend `None` si
    /// `max_effects` l'a arrêtée avant.
    pub fn run_task(&mut self, config: LoopConfig) -> anyhow::Result<Option<Outcome>> {
        let task = config.task;
        let mut after = self.last_seq(task)?;
        let mut machine = Loop::new(config);
        let mut queue: std::collections::VecDeque<Effect> = machine.step(Event::Start).into();
        let mut done = 0usize;
        while let Some(effect) = queue.pop_front() {
            if self.max_effects.is_some_and(|max| done >= max) {
                return Ok(None);
            }
            done += 1;
            let events = match effect {
                Effect::InvokeModel(request) => vec![self.invoke(request)?],
                Effect::CallTools(calls) => calls
                    .into_iter()
                    .map(|call| self.tool(task, call))
                    .collect::<anyhow::Result<_>>()?,
                Effect::CallTool(call) => vec![self.tool(task, call)?],
                Effect::Wait => self.wait(task, &mut after)?,
                Effect::RetryAfter { ms, effect } => {
                    (self.sleep)(ms);
                    queue.push_front(*effect);
                    continue;
                }
                Effect::Complete { summary } => {
                    self.call(Request::CompleteTask {
                        component: self.component.clone(),
                        task,
                        summary,
                    })?;
                    Vec::new()
                }
            };
            for event in events {
                queue.extend(machine.step(event));
            }
            if queue.is_empty()
                && let State::Suspended { .. } = machine.state()
            {
                queue.push_back(Effect::Wait);
            }
        }
        Ok(match machine.state() {
            State::Finished(outcome) => Some(*outcome),
            _ => None,
        })
    }

    /// La conversation du hub d'une demande faite à l'agent (une tâche sans
    /// parent, dans un hub) : ses demandes précédentes dans ce hub et ses
    /// réponses (le résumé rendu au cœur). La réponse d'une tâche qui a lu
    /// du contenu non fiable n'est pas rappelée : un hub ne doit pas devenir
    /// un canal d'injection d'une tâche à l'autre.
    fn hub_context(&mut self, tasks: &Value, task: TaskId) -> Option<HubContext> {
        let list = tasks.as_array()?;
        let current = list.iter().find(|t| t["id"] == task)?;
        let hub = current["hub"].as_str()?.to_owned();
        if !current["parent"].is_null() {
            return None;
        }
        let mut before: Vec<&Value> = list
            .iter()
            .filter(|t| {
                t["hub"] == hub.as_str()
                    && t["parent"].is_null()
                    && t["id"].as_u64().is_some_and(|id| id < task)
                    && matches!(t["state"].as_str(), Some("done" | "failed" | "cancelled"))
            })
            .collect();
        before.sort_by_key(|t| t["id"].as_u64());
        let skip = before.len().saturating_sub(HUB_EXCHANGES);
        let mut exchanges = Vec::new();
        for t in before.into_iter().skip(skip) {
            let Some(request) = t["description"].as_str().filter(|d| !d.is_empty()) else {
                continue;
            };
            let clean = t["labels"]["untrusted"] != true;
            let reply = match (clean, t["id"].as_u64()) {
                (true, Some(id)) => self.summary(id).unwrap_or_default(),
                _ => String::new(),
            };
            exchanges.push(Exchange {
                request: request.to_owned(),
                reply,
            });
        }
        Some(HubContext { hub, exchanges })
    }

    /// Le résumé rendu à la fin d'une tâche (`task_completed`).
    fn summary(&mut self, task: TaskId) -> Option<String> {
        let events = self
            .call(Request::TaskJournal {
                component: self.component.clone(),
                task,
                after: 0,
                limit: 1000,
            })
            .ok()?;
        events
            .as_array()?
            .iter()
            .rev()
            .find(|e| e["kind"] == "task_completed")
            .and_then(|e| e["body"]["summary"].as_str())
            .map(str::to_owned)
    }

    /// Sert l'agent : prend les tâches qui lui sont confiées, une à la fois,
    /// et les mène à leur fin ; attend quand il n'y en a pas. Ne rend la main
    /// qu'en cas d'erreur de transport.
    pub fn serve(
        &mut self,
        mut config_for: impl FnMut(TaskId, &str, Vec<ToolSpec>) -> LoopConfig,
    ) -> anyhow::Result<()> {
        let mut after: Seq = 0;
        loop {
            let tasks = self.call(Request::MyTasks {
                component: self.component.clone(),
            })?;
            let live: Vec<(TaskId, String)> = tasks
                .as_array()
                .into_iter()
                .flatten()
                .filter(|t| t["state"] == "running" || t["state"] == "suspended")
                .filter_map(|t| Some((t["id"].as_u64()?, t["description"].as_str()?.to_owned())))
                .collect();
            after = tasks
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|t| t["last"].as_u64())
                .fold(after, u64::max);
            if let Some((task, goal)) = live.into_iter().next() {
                let tools = self.tools(task)?;
                let mut config = config_for(task, &goal, tools);
                if config.conversational {
                    config.hub = self.hub_context(&tasks, task);
                }
                let outcome = self.run_task(config)?;
                eprintln!("tâche {task} : {outcome:?}");
                continue;
            }
            // Rien à faire : attendre qu'il se passe quelque chose.
            let _: Value = self.call(Request::WaitEvents {
                component: self.component.clone(),
                after,
                timeout_ms: self.wait_ms,
            })?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Un cœur factice : il rend le résumé de chaque tâche terminée.
    struct Journaux;

    impl Port for Journaux {
        fn call(&mut self, request: Request) -> anyhow::Result<Response> {
            let Request::TaskJournal { task, .. } = request else {
                anyhow::bail!("inattendu : {request:?}");
            };
            Ok(Response::ok(json!([
                {"seq": 1, "ts_ms": 0, "task": task, "kind": "task_created", "body": {}},
                {"seq": 2, "ts_ms": 0, "task": task, "kind": "task_completed",
                 "body": {"summary": format!("réponse {task}")}}
            ])))
        }
    }

    /// La conversation d'un hub : les demandes précédentes de l'agent dans
    /// le même hub (pas les threads, pas les autres hubs), au plus
    /// [`HUB_EXCHANGES`], sans la réponse d'une tâche non fiable.
    #[test]
    fn conversation_du_hub() {
        let mut sleep = |_| {};
        let mut pilot = Pilot {
            port: Journaux,
            component: None,
            wait_ms: 0,
            sleep: &mut sleep,
            max_effects: None,
        };
        let mut tasks = vec![
            json!({"id": 1, "description": "Ailleurs", "state": "done", "hub": "b"}),
            json!({"id": 2, "description": "Sans hub", "state": "done"}),
            json!({"id": 3, "description": "Un thread", "state": "done", "hub": "a", "parent": 2}),
            json!({"id": 4, "description": "Lu le web", "state": "done", "hub": "a",
                   "labels": {"untrusted": true}}),
        ];
        for id in 5..13 {
            tasks.push(json!({"id": id, "description": format!("Demande {id}"), "state": "done", "hub": "a"}));
        }
        tasks.push(json!({"id": 13, "description": "En cours", "state": "running", "hub": "a"}));
        tasks.push(json!({"id": 20, "description": "Maintenant", "state": "running", "hub": "a"}));
        let tasks = Value::Array(tasks);

        let ctx = pilot.hub_context(&tasks, 20).unwrap();
        assert_eq!(ctx.hub, "a");
        let requests: Vec<_> = ctx.exchanges.iter().map(|e| e.request.as_str()).collect();
        assert_eq!(
            requests,
            [
                "Demande 7",
                "Demande 8",
                "Demande 9",
                "Demande 10",
                "Demande 11",
                "Demande 12"
            ]
        );
        assert_eq!(ctx.exchanges[0].reply, "réponse 7");
        let text = ctx.instructions();
        assert!(
            text.contains("hub `a`") && text.contains("- L'utilisateur : Demande 12"),
            "{text}"
        );

        // Une tâche non fiable : la demande, sans sa réponse.
        let few = json!([
            {"id": 4, "description": "Lu le web", "state": "done", "hub": "a", "labels": {"untrusted": true}},
            {"id": 5, "description": "Maintenant", "state": "running", "hub": "a"}
        ]);
        let ctx = pilot.hub_context(&few, 5).unwrap();
        assert_eq!(ctx.exchanges[0].reply, "");
        assert!(ctx.instructions().contains("(réponse non rappelée)"));

        // Pas de hub, ou un thread : rien.
        assert!(pilot.hub_context(&tasks, 2).is_none());
        assert!(pilot.hub_context(&tasks, 3).is_none());
    }
}
