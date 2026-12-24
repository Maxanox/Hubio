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
    /// The place it holds among the tasks served together ([`serve_many`]);
    /// none: one task at a time.
    lane: Option<Lane<'a>>,
}

impl<'a, P: Port> Pilot<'a, P> {
    /// One task at a time over `port`.
    pub fn new(
        port: P,
        component: Option<ComponentId>,
        wait_ms: u32,
        sleep: &'a mut dyn FnMut(u64),
        max_effects: Option<usize>,
    ) -> Self {
        Self {
            port,
            component,
            wait_ms,
            sleep,
            max_effects,
            lane: None,
        }
    }
}

fn result(response: Response) -> anyhow::Result<Value> {
    anyhow::ensure!(
        response.ok,
        "the core refused: {}",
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
            ModelState::Pending { request, .. } => Event::ModelPending { op, request },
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

    /// Une autre tâche de l'agent est-elle prête à avancer ?
    fn other_running(&mut self, task: TaskId) -> anyhow::Result<bool> {
        let tasks = self.call(Request::MyTasks {
            component: self.component.clone(),
        })?;
        Ok(tasks
            .as_array()
            .into_iter()
            .flatten()
            .filter(|t| t["state"] == "running" && t["id"].as_u64() != Some(task))
            .filter_map(Live::of)
            .any(|t| self.lane.as_ref().is_none_or(|lane| lane.yields_to(&t))))
    }

    /// Attend un événement de la tâche qui intéresse la boucle. Avec
    /// `yielding` (la tâche est suspendue : elle attend un accord, une
    /// réponse ou du budget), rend `None` dès qu'une autre tâche de l'agent
    /// peut avancer : une tâche qui attend quelqu'un ne bloque pas la file.
    fn wait(
        &mut self,
        task: TaskId,
        after: &mut Seq,
        yielding: bool,
    ) -> anyhow::Result<Option<Vec<Event>>> {
        loop {
            if yielding && self.other_running(task)? {
                return Ok(None);
            }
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
                return Ok(Some(mine));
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
                Effect::Wait => {
                    let suspended = matches!(machine.state(), State::Suspended { .. });
                    match self.wait(task, &mut after, suspended)? {
                        Some(events) => events,
                        // La tâche reste suspendue dans le cœur ; elle sera
                        // reprise (rejouée) quand la file sera vide.
                        None => return Ok(None),
                    }
                }
                Effect::RetryAfter { ms, effect } => {
                    (self.sleep)(ms);
                    queue.push_front(*effect);
                    continue;
                }
                Effect::Fail { reason } => {
                    self.call(Request::FailTask {
                        component: self.component.clone(),
                        task,
                        reason,
                    })?;
                    Vec::new()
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

    /// How Hubio looks and the user's style notes, for an agent that draws
    /// something (`agent_style`); the core says who that is.
    fn style(&mut self, task: TaskId) -> Option<String> {
        let answer = self
            .call(Request::AgentStyle {
                component: self.component.clone(),
                task: Some(task),
            })
            .ok()?;
        Some(format!("\n\n## Style\n{}\n", answer["style"].as_str()?))
    }

    /// La conversation du hub d'une demande faite à l'agent, servie par le
    /// cœur (`hub_history`) : c'est lui qui écarte les réponses non fiables
    /// et reporte l'étiquette « privé » sur la tâche. Rien si le cœur ne
    /// répond pas.
    fn hub_context(&mut self, task: TaskId) -> Option<HubContext> {
        let history = self
            .call(Request::HubHistory {
                component: self.component.clone(),
                task,
            })
            .ok()?;
        let hub = history["hub"].as_str().map(str::to_owned);
        let exchanges = history["exchanges"]
            .as_array()?
            .iter()
            .filter_map(|e| {
                Some(Exchange {
                    request: e["request"].as_str()?.to_owned(),
                    reply: e["reply"].as_str().unwrap_or_default().to_owned(),
                })
            })
            .collect();
        Some(HubContext {
            hub,
            exchanges,
            thread: history["thread"].as_u64(),
            from_user: history["written_by"] == "user",
            now: history["now"].as_str().map(str::to_owned),
            memory: history["memory"]
                .as_array()
                .map(|all| {
                    all.iter()
                        .filter_map(|m| {
                            let text = m["text"].as_str()?.replace('\n', " ");
                            let hub = m["hub"]
                                .as_str()
                                .map(|h| format!(" (hub {h})"))
                                .unwrap_or_default();
                            Some(format!(
                                "[{}] {}{hub}: {text}",
                                m["id"].as_str().unwrap_or("?"),
                                m["kind"].as_str().unwrap_or("fact")
                            ))
                        })
                        .collect()
                })
                .unwrap_or_default(),
            profile: profile_lines(&history["profile"]),
            lists: history["lists"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(open_list)
                .collect(),
        })
    }

    /// The agent's tasks that are not finished, those that can move on
    /// first (the oldest at the head), then those waiting for someone; and
    /// the last event they show.
    fn live(&mut self) -> anyhow::Result<(Vec<Live>, Seq)> {
        let tasks = self.call(Request::MyTasks {
            component: self.component.clone(),
        })?;
        let tasks = tasks.as_array().map(Vec::as_slice).unwrap_or_default();
        let mut live: Vec<Live> = tasks.iter().filter_map(Live::of).collect();
        live.sort_by_key(|t| t.suspended);
        let last = tasks
            .iter()
            .filter_map(|t| t["last"].as_u64())
            .max()
            .unwrap_or(0);
        Ok((live, last))
    }

    /// Mène une tâche jusqu'à sa fin (ou jusqu'à ce qu'elle cède la place).
    fn run_live(
        &mut self,
        live: Live,
        config_for: &mut dyn FnMut(TaskId, &str, Vec<ToolSpec>) -> LoopConfig,
    ) -> anyhow::Result<()> {
        let task = live.id;
        let tools = self.tools(task)?;
        let mut config = config_for(task, &live.goal, tools);
        config.max_turns = loop_turns(config.max_turns, live.turns, live.wake);
        if config.conversational || live.follows {
            config.hub = self.hub_context(task);
        }
        if let Some(style) = self.style(task) {
            config.instructions.push_str(&style);
        }
        // Une panique dans la boucle compte comme une erreur : sinon
        // le processus meurt, est relancé et rejoue la même panique.
        let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.run_task(config)))
            .unwrap_or_else(|panic| {
                let what = panic
                    .downcast_ref::<String>()
                    .map(String::as_str)
                    .or_else(|| panic.downcast_ref::<&str>().copied())
                    .unwrap_or("panic");
                Err(anyhow::anyhow!("internal error: {what}"))
            });
        match run {
            Ok(outcome) => eprintln!("task {task}: {outcome:?}"),
            // Une erreur dans la boucle d'une tâche (réponse du cœur
            // illisible, refus inattendu) : la tâche échoue et le dit.
            // Avant, le processus s'arrêtait, était relancé, rejouait
            // la tâche et retombait sur la même erreur : la demande
            // restait « Thinking » sans fin. Si même l'échec ne passe
            // pas, le cœur est injoignable : on rend la main.
            Err(e) => {
                eprintln!("task {task}: error: {e:#}");
                self.call(Request::FailTask {
                    component: self.component.clone(),
                    task,
                    reason: format!("The agent hit an error: {e:#}"),
                })
                .map_err(|fail| e.context(format!("failing task {task}: {fail:#}")))?;
            }
        }
        Ok(())
    }

    /// Attend qu'il se passe quelque chose après `after`.
    fn idle(&mut self, after: Seq, wait_ms: u32) -> anyhow::Result<()> {
        self.call(Request::WaitEvents {
            component: self.component.clone(),
            after,
            timeout_ms: wait_ms,
        })?;
        Ok(())
    }

    /// Sert l'agent : prend les tâches qui lui sont confiées, une à la fois,
    /// et les mène à leur fin ; attend quand il n'y en a pas. Ne rend la main
    /// qu'en cas d'erreur de transport. [`serve_many`] en mène plusieurs.
    pub fn serve(
        &mut self,
        mut config_for: impl FnMut(TaskId, &str, Vec<ToolSpec>) -> LoopConfig,
    ) -> anyhow::Result<()> {
        loop {
            let (live, last) = self.live()?;
            match live.into_iter().next() {
                Some(task) => self.run_live(task, &mut config_for)?,
                None => self.idle(last, self.wait_ms)?,
            }
        }
    }
}

/// A task not finished, as the core lists it.
#[derive(Debug, Clone)]
struct Live {
    id: TaskId,
    goal: String,
    suspended: bool,
    /// Une suite de thread : elle relit le thread.
    follows: bool,
    /// Les tours permis par le cœur (Settings › Limits).
    turns: u32,
    /// Un réveil par un thread : il conclut à sa limite.
    wake: bool,
    /// What must stay in order: the turns of a thread, the requests of a
    /// conversation. Two lanes can move at the same time.
    lane: String,
}

impl Live {
    fn of(t: &Value) -> Option<Self> {
        let suspended = t["state"] == "suspended";
        if !suspended && t["state"] != "running" {
            return None;
        }
        let id = t["id"].as_u64()?;
        let follows = t["follows"].as_u64();
        Some(Self {
            id,
            goal: goal_of(t)?,
            suspended,
            follows: follows.is_some(),
            turns: t["limits"]["turns"].as_u64().unwrap_or(0) as u32,
            wake: t.get("wake").is_some_and(|w| !w.is_null()),
            lane: if t["parent"].is_u64() {
                format!("thread {}", follows.unwrap_or(id))
            } else {
                format!("conversation {}", t["conversation"].as_str().unwrap_or(""))
            },
        })
    }
}

/// The lanes at work in [`serve_many`], and how many there can be.
struct Lanes {
    busy: std::sync::Mutex<std::collections::BTreeSet<String>>,
    max: usize,
}

impl Lanes {
    fn lock(&self) -> std::sync::MutexGuard<'_, std::collections::BTreeSet<String>> {
        self.busy
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Takes the lane of the first task that can start, if there is room.
    fn take(&self, live: Vec<Live>) -> Option<(Live, Lane<'_>)> {
        let mut busy = self.lock();
        if busy.len() >= self.max {
            return None;
        }
        let task = live.into_iter().find(|t| !busy.contains(&t.lane))?;
        busy.insert(task.lane.clone());
        let lane = Lane {
            lanes: self,
            name: task.lane.clone(),
        };
        Some((task, lane))
    }
}

/// A lane at work, free again when dropped.
struct Lane<'a> {
    lanes: &'a Lanes,
    name: String,
}

impl Drop for Lane<'_> {
    fn drop(&mut self) {
        self.lanes.lock().remove(&self.name);
    }
}

impl Lane<'_> {
    /// A task that waits for someone leaves its place to `other` when they
    /// share a lane, or when every place is taken and `other` has none.
    fn yields_to(&self, other: &Live) -> bool {
        if other.lane == self.name {
            return true;
        }
        let busy = self.lanes.lock();
        busy.len() >= self.lanes.max && !busy.contains(&other.lane)
    }
}

/// How long the dispatcher of [`serve_many`] waits at most before it looks
/// again: a lane set free makes no event of its own.
const DISPATCH_WAIT_MS: u32 = 1_000;

/// Serves the agent like [`Pilot::serve`], several tasks at a time (`max` at
/// most): the threads move side by side, and so do the conversations; the
/// turns of one thread, or of one conversation, stay in order. Each task has
/// its own connection, opened by `connect`.
pub fn serve_many<P: Port>(
    connect: impl Fn() -> anyhow::Result<P> + Sync,
    component: Option<ComponentId>,
    wait_ms: u32,
    max: usize,
    config_for: impl Fn(TaskId, &str, Vec<ToolSpec>) -> LoopConfig + Sync,
) -> anyhow::Result<()> {
    let lanes = Lanes {
        busy: std::sync::Mutex::default(),
        max: max.max(1),
    };
    let mut nap = |ms: u64| std::thread::sleep(std::time::Duration::from_millis(ms));
    let mut dispatcher = Pilot::new(connect()?, component.clone(), wait_ms, &mut nap, None);
    std::thread::scope(|scope| {
        loop {
            let (live, last) = dispatcher.live()?;
            let someone_waits = !live.is_empty();
            let Some((task, lane)) = lanes.take(live) else {
                dispatcher.idle(
                    last,
                    if someone_waits {
                        wait_ms.min(DISPATCH_WAIT_MS)
                    } else {
                        wait_ms
                    },
                )?;
                continue;
            };
            let (connect, config_for, component) = (&connect, &config_for, component.clone());
            scope.spawn(move || {
                let id = task.id;
                let run = connect().and_then(|port| {
                    let mut nap =
                        |ms: u64| std::thread::sleep(std::time::Duration::from_millis(ms));
                    let mut pilot = Pilot::new(port, component, wait_ms, &mut nap, None);
                    pilot.lane = Some(lane);
                    // It may have ended between the list and the lane.
                    let still = pilot.live()?.0.into_iter().find(|t| t.id == id);
                    match still {
                        Some(task) => {
                            pilot.run_live(task, &mut |t, goal, tools| config_for(t, goal, tools))
                        }
                        None => Ok(()),
                    }
                });
                // The core is out of reach: the dispatcher sees it too.
                if let Err(e) = run {
                    eprintln!("task {id}: {e:#}");
                    std::thread::sleep(std::time::Duration::from_secs(1));
                }
            });
        }
    })
}

/// The user's profile as the core gives it (`hub_history`, `profile`), for
/// the instructions: the values known, then the names of the fields to read
/// when needed and of the empty ones.
fn profile_lines(profile: &Value) -> Vec<String> {
    let names = |key: &str| {
        profile[key]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut out: Vec<String> = profile["known"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| {
            Some(format!(
                "{}: {}",
                f["field"].as_str()?,
                f["value"].as_str()?.replace('\n', " ")
            ))
        })
        .collect();
    let (on_request, empty) = (names("on_request"), names("empty"));
    if !on_request.is_empty() {
        out.push(format!(
            "Filled, to read with profile_read when a request needs it: {on_request}"
        ));
    }
    if !empty.is_empty() {
        out.push(format!(
            "Empty, to fill with profile_set when the user tells you: {empty}"
        ));
    }
    out
}

/// An unfinished task list on one line: `[id] title: [x] done; [~] in progress; [ ] to do`.
fn open_list(list: &Value) -> Option<String> {
    let line = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let items: Vec<String> = list["items"]
        .as_array()?
        .iter()
        .filter_map(|i| {
            let mark = match i["status"].as_str() {
                Some("done") => "x",
                Some("in_progress") => "~",
                _ => " ",
            };
            Some(format!("[{mark}] {}", line(i["title"].as_str()?)))
        })
        .collect();
    let title = list["title"]
        .as_str()
        .map(|t| format!("{}: ", line(t)))
        .unwrap_or_default();
    Some(format!(
        "[{}] {title}{}",
        list["id"].as_str()?,
        items.join("; ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn live(id: TaskId, lane: &str) -> Live {
        let mut task = json!({"id": id, "description": "x", "state": "running", "limits": {}});
        match lane.parse::<u64>() {
            Ok(root) => {
                task["parent"] = json!(1);
                if root != id {
                    task["follows"] = json!(root);
                }
            }
            Err(_) => task["conversation"] = json!(lane),
        }
        Live::of(&task).unwrap()
    }

    #[test]
    fn threads_move_side_by_side_and_their_turns_in_order() {
        let lanes = Lanes {
            busy: std::sync::Mutex::default(),
            max: 2,
        };
        let all = || vec![live(5, "5"), live(6, "5"), live(7, "7"), live(8, "8")];
        let (first, lane) = lanes.take(all()).unwrap();
        assert_eq!(first.id, 5);
        // The next turn of thread 5 waits for the first one.
        let (second, _other) = lanes.take(all()).unwrap();
        assert_eq!(second.id, 7);
        assert!(lanes.take(all()).is_none(), "both places are taken");
        // A task that waits for the user gives its place back.
        assert!(lane.yields_to(&live(6, "5")));
        assert!(lane.yields_to(&live(8, "8")));
        assert!(!lane.yields_to(&live(9, "7")), "thread 7 has its own place");
        drop(lane);
        assert_eq!(lanes.take(vec![live(6, "5")]).unwrap().0.id, 6);
        // One lane per conversation of Hubio.
        assert_ne!(live(1, "").lane, live(2, "lisbon").lane);
    }

    #[test]
    fn a_message_from_another_hub_is_not_the_user() {
        let plain = goal_of(&json!({"description": "Hello"})).unwrap();
        assert_eq!(plain, "Hello");
        let sent = json!({"description": "When do we land?", "message": {"from_task": 3, "from_hub": "maths"}});
        let goal = goal_of(&sent).unwrap();
        assert!(goal.starts_with("[Message from yourself in the hub `maths`]"));
        assert!(goal.ends_with("\n\nWhen do we land?"));
    }

    /// Un cœur factice qui sert `hub_history`.
    struct Cœur(Value);

    impl Port for Cœur {
        fn call(&mut self, request: Request) -> anyhow::Result<Response> {
            let Request::HubHistory { .. } = request else {
                anyhow::bail!("inattendu : {request:?}");
            };
            Ok(Response::ok(self.0.clone()))
        }
    }

    fn pilot(port: Cœur, sleep: &mut dyn FnMut(u64)) -> Pilot<'_, Cœur> {
        Pilot::new(port, None, 0, sleep, None)
    }

    /// Le pilote reprend ce que le cœur rend ; une réponse absente (non
    /// fiable) reste vide ; pas de hub, pas de contexte.
    #[test]
    fn hub_conversation() {
        let mut sleep = |_| {};
        let mut p = pilot(
            Cœur(json!({"hub": "a", "exchanges": [
                {"request": "Trouve un hôtel", "reply": "L'Hôtel Alfama"},
                {"request": "Lu le web", "reply": null}
            ], "lists": [{"id": "7", "title": "Trip", "items": [
                {"title": "Book\nthe train", "status": "done"},
                {"title": "Book the hotel", "status": "pending"}
            ]}]})),
            &mut sleep,
        );
        let ctx = p.hub_context(9).unwrap();
        assert_eq!(ctx.hub.as_deref(), Some("a"));
        assert_eq!(ctx.exchanges[0].reply, "L'Hôtel Alfama");
        assert_eq!(ctx.exchanges[1].reply, "");
        assert_eq!(
            ctx.lists,
            ["[7] Trip: [x] Book the train; [ ] Book the hotel"]
        );
        assert_eq!(
            ctx.messages()[3].joined_text(),
            crate::machine::REPLY_NOT_RECALLED
        );

        let mut sleep = |_| {};
        let mut p = pilot(Cœur(json!({"hub": null, "exchanges": []})), &mut sleep);
        let ctx = p.hub_context(9).unwrap();
        assert!(ctx.hub.is_none() && ctx.exchanges.is_empty());
    }
}

/// What a task asks. A message Hubio sent from another hub says so before
/// its text: it is not the user speaking.
fn goal_of(task: &serde_json::Value) -> Option<String> {
    let text = task["description"].as_str()?;
    if !task["message"].is_object() {
        return Some(text.to_owned());
    }
    let from = match task["message"]["from_hub"].as_str() {
        Some(hub) => format!("in the hub `{hub}`"),
        None => "outside any hub (Hubio Omniscient)".to_owned(),
    };
    Some(format!(
        "[Message from yourself {from}] You wrote the message below there, for the user, who \
         approved it; they did not type it here. Do what it asks with what this hub holds. Your \
         answer goes back there by itself: make it complete (facts, names, dates, links), and say \
         plainly what you couldn't find or do.\n\n{text}"
    ))
}

/// Les tours de la boucle pour une tâche. La limite du cœur (Settings ›
/// Limits, « steps per reply ») n'est pas un dernier tour de la boucle :
/// c'est le cœur qui met la tâche en pause à cette limite, et l'utilisateur
/// voit « Continue » (la boucle reprend sans compte de tours à rattraper).
/// Avant, la boucle concluait d'elle-même au même nombre de tours : Hubio
/// s'arrêtait au milieu (« Let me see which agents can help you. ») et
/// « Continue » n'apparaissait jamais. Une limite déclarée par le manifeste
/// de l'agent reste un dernier tour ; un réveil par un thread aussi, à la
/// limite du cœur (il doit rapporter, pas attendre un « Continue »).
fn loop_turns(configured: u32, core: u32, wake: bool) -> u32 {
    use crate::machine::DEFAULT_MAX_TURNS;
    match (configured, core) {
        (DEFAULT_MAX_TURNS | 0, core) if wake => core,
        (DEFAULT_MAX_TURNS | 0, _) => 0,
        (declared, 0) => declared,
        (declared, core) if wake => declared.min(core),
        (declared, _) => declared,
    }
}

#[cfg(test)]
mod loop_turns_tests {
    use super::loop_turns;

    #[test]
    fn the_core_limit_pauses_the_task_instead_of_closing_the_loop() {
        assert_eq!(loop_turns(30, 50, false), 0);
        assert_eq!(loop_turns(30, 0, false), 0);
        assert_eq!(loop_turns(8, 50, false), 8);
        assert_eq!(loop_turns(40, 20, false), 40);
        assert_eq!(loop_turns(12, 0, false), 12);
    }

    #[test]
    fn a_wake_still_concludes_at_the_core_limit() {
        assert_eq!(loop_turns(30, 5, true), 5);
        assert_eq!(loop_turns(30, 0, true), 0);
        assert_eq!(loop_turns(3, 5, true), 3);
        assert_eq!(loop_turns(8, 5, true), 5);
    }
}
