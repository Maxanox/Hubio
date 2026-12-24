//! Les threads : chacun est la conversation avec un sous-agent que Hubio a
//! lancé (décision 31). Écrire dans un thread, et renvoyer à l'orchestrateur
//! ce qui n'y a pas sa place (décision 28, voir `docs/accueil.md`).
//!
//! Ce que voit l'utilisateur : des **agents** (Hubio, universel, et ses
//! sous-agents), des **threads** (une conversation avec un agent) et
//! l'**activité** (chaque action d'un agent, tirée de l'audit). Dessous, le
//! cœur garde une tâche par **tour** (un message et le travail qu'il
//! déclenche) : c'est l'unité du journal, des limites (Settings › Limits),
//! des droits « pour ce tour » et de l'annulation des écritures.
//!
//! Un thread commence par une tâche confiée par l'orchestrateur à un agent. Quand
//! l'utilisateur y écrit (`write_to_thread`), ou quand l'orchestrateur y
//! confie un message (`thread_forward`), le cœur crée une **suite du
//! thread** : une nouvelle tâche, confiée au même agent, qui `follows` la
//! tâche de départ. Elle a le même parent (elle reste un thread de
//! l'orchestrateur), le même hub, et les étiquettes du thread entier. Son
//! agent reçoit les échanges précédents du thread (`hub_history`), puis le
//! message.
//!
//! Si le message de l'utilisateur vise un autre sujet, l'agent ne le traite
//! pas : il appelle `thread_redirect` avec une ligne pour l'utilisateur. Le
//! cœur réveille alors l'orchestrateur avec le message de l'utilisateur, tel
//! quel, et la liste de ses threads ; l'orchestrateur le confie au thread
//! qui convient (`thread_forward`) ou en lance un (`task_delegate`). Le cœur
//! note où le message est allé (`redirect_routed`), pour que l'interface le
//! montre dans le thread d'où il est parti.

use hubio_manifest::ComponentId;
use hubio_tools::task::MAX_MESSAGE_CHARS;
use serde_json::{Value, json};

use crate::budget::Budget;
use crate::core::{Core, Task, TaskState, Writer};
use crate::journal::blob_ref;

use crate::protocol::{Labels, RequestState, TaskId};

/// Threads montrés à l'orchestrateur (`threads_list`, réveil par un renvoi).
pub const THREADS_SHOWN: usize = 20;
/// Threads rappelés dans le message d'un réveil par un renvoi.
const THREADS_IN_WAKE: usize = 8;

impl Core {
    /// Le budget d'une réponse d'agent : celui de chaque tour (Settings ›
    /// Limits). L'utilisateur ne choisit plus de budget par tâche.
    pub(crate) fn reply_budget(&self) -> Budget {
        self.limits.reply_budget()
    }

    /// Les threads au travail : tour en cours non fini, qu'il attende un
    /// accord ou non (approuvé, il repart), sauf en pause ou à sa limite.
    pub(crate) fn threads_working(&self) -> usize {
        self.tasks
            .values()
            .filter(|t| t.parent.is_some() && t.follows.is_none())
            .filter(|t| {
                self.current_turn(t.id)
                    .is_some_and(|c| !c.state.is_terminal() && !c.paused && c.exhausted.is_none())
            })
            .count()
    }

    /// Settings › Limits : Hubio ne met pas un thread de plus au travail.
    pub(crate) fn check_threads_at_once(&self) -> anyhow::Result<()> {
        let cap = self.limits.threads_at_once as usize;
        anyhow::ensure!(
            cap == 0 || self.threads_working() < cap,
            "{cap} threads are already working, the most the user allows at once: \
             give this to one of them with thread_forward, or tell the user it will \
             start once one finishes"
        );
        Ok(())
    }

    /// L'état d'un thread tel que l'utilisateur le lit.
    pub(crate) fn thread_status(&self, turn: &Task) -> &'static str {
        let waiting = self
            .requests
            .values()
            .any(|(p, s)| p.task == turn.id && matches!(s, RequestState::Pending { .. }));
        match turn.state {
            TaskState::Done => "done",
            TaskState::Failed => "failed",
            TaskState::Cancelled => "stopped",
            _ if turn.exhausted.is_some() || turn.paused => "paused",
            _ if waiting => "waiting",
            _ => "working",
        }
    }

    /// Les threads (`list_threads`), du plus récent au plus ancien : un
    /// sous-agent, ce qu'on lui a confié, son hub, son état et ses tours.
    pub(crate) fn list_threads(&self) -> Vec<Value> {
        let mut roots: Vec<&Task> = self
            .tasks
            .values()
            .filter(|t| self.is_thread(t) && t.follows.is_none())
            .collect();
        roots.sort_by_key(|t| std::cmp::Reverse(t.id));
        roots
            .into_iter()
            .map(|t| {
                let turns = self.thread_turns(t.id);
                let current = self.current_turn(t.id).unwrap_or(t);
                let name = t
                    .agent
                    .as_ref()
                    .and_then(|a| self.components.get(a))
                    .map(|m| m.name.clone());
                json!({
                    "id": t.id,
                    "agent": t.agent,
                    "agent_name": name,
                    "about": t.description,
                    "hub": t.hub,
                    "status": self.thread_status(current),
                    "current": current.id,
                    "turns": turns.iter().map(|x| x.id).collect::<Vec<_>>(),
                    "labels": turns.iter().fold(Labels::default(), |a, x| a.union(x.labels)),
                    "last": turns.iter().map(|x| x.last).max().unwrap_or(t.last),
                })
            })
            .collect()
    }

    /// Ce qu'un agent a fait (`thread_activity`) : les entrées de l'audit des
    /// tours d'un thread ou, sans `thread`, de la conversation de Hubio.
    /// Une entrée compte si elle nomme l'un de ces tours (`task`, `thread`)
    /// ou une demande de l'un d'eux (`request`).
    pub(crate) fn thread_activity(
        &self,
        thread: Option<TaskId>,
        limit: usize,
    ) -> anyhow::Result<Vec<crate::audit::Entry>> {
        let turns: std::collections::BTreeSet<TaskId> = match thread {
            Some(id) => {
                let root = self.thread_root(id)?;
                anyhow::ensure!(
                    self.is_thread(self.task(root)?),
                    "task {id} is not a thread"
                );
                self.thread_turns(root).iter().map(|t| t.id).collect()
            }
            None => self
                .tasks
                .values()
                .filter(|t| t.parent.is_none())
                .filter(|t| t.agent.as_ref().is_some_and(|a| self.is_orchestrator(a)))
                .map(|t| t.id)
                .collect(),
        };
        let mine = |e: &crate::audit::Entry| {
            let id = |k: &str| e.event.get(k).and_then(Value::as_u64);
            id("task").is_some_and(|t| turns.contains(&t))
                || (id("task").is_none() && id("thread").is_some_and(|t| turns.contains(&t)))
                || id("request").is_some_and(|r| {
                    self.requests
                        .get(&r)
                        .is_some_and(|(p, _)| turns.contains(&p.task))
                })
        };
        let mut found: Vec<_> = self
            .audit
            .tail(usize::MAX)
            .iter()
            .rev()
            .filter(|e| mine(e))
            .take(limit)
            .map(|e| self.read_entry(e))
            .collect();
        found.reverse();
        Ok(found)
    }

    /// La tâche de départ du thread d'une tâche : elle-même, ou celle
    /// qu'elle suit.
    pub(crate) fn thread_root(&self, task: TaskId) -> anyhow::Result<TaskId> {
        Ok(self.task(task)?.follows.unwrap_or(task))
    }

    /// La tâche de départ et ses suites, dans l'ordre.
    pub(crate) fn thread_turns(&self, root: TaskId) -> Vec<&Task> {
        self.tasks
            .values()
            .filter(|t| t.id == root || t.follows == Some(root))
            .collect()
    }

    /// Le tour qui donne l'état du thread : le dernier qui n'est pas fini,
    /// sinon le dernier.
    pub(crate) fn current_turn(&self, root: TaskId) -> Option<&Task> {
        let turns = self.thread_turns(root);
        turns
            .iter()
            .rev()
            .find(|t| !t.state.is_terminal())
            .or(turns.last())
            .copied()
    }

    /// L'état du thread : celui de son tour en cours.
    fn thread_state(&self, root: TaskId) -> Option<TaskState> {
        self.current_turn(root).map(|t| t.state)
    }

    /// Crée une suite du thread `thread` (ou du thread qu'il suit) avec ce
    /// message. Rend le numéro de la suite.
    pub(crate) fn write_to_thread(
        &mut self,
        actor: &str,
        thread: TaskId,
        text: &str,
        writer: Writer,
        forwarded_from: Option<TaskId>,
        via: Option<TaskId>,
    ) -> anyhow::Result<TaskId> {
        let text = text.trim();
        anyhow::ensure!(!text.is_empty(), "the message is empty");
        anyhow::ensure!(
            text.chars().count() <= MAX_MESSAGE_CHARS,
            "the message is too long ({MAX_MESSAGE_CHARS} characters at most)"
        );
        let root_id = self.thread_root(thread)?;
        let root = self.task(root_id)?;
        anyhow::ensure!(
            !self.is_connected_work(root),
            "this agent works from its own app: write to it there"
        );
        let parent = root
            .parent
            .ok_or_else(|| anyhow::anyhow!("task {thread} is not a thread"))?;
        let agent: ComponentId = root
            .agent
            .clone()
            .ok_or_else(|| anyhow::anyhow!("thread {root_id} has no agent"))?;
        anyhow::ensure!(
            self.components
                .get(&agent)
                .is_some_and(|m| m.kind == hubio_manifest::Kind::Agent),
            "unknown agent {agent}"
        );
        anyhow::ensure!(
            self.is_enabled(&agent),
            "{agent} is disabled: turn it back on from the Components page"
        );
        let hub = root.hub.clone();
        if let Some(c) = &hub {
            anyhow::ensure!(
                !self.hub(c)?.archived,
                "hub {c} is archived: bring it back first"
            );
        }
        // L'utilisateur peut relancer un thread arrêté ou à bout de budget ;
        // l'orchestrateur, non : c'est à l'utilisateur d'en décider.
        if writer == Writer::Orchestrator
            && let Some(last) = self.thread_turns(root_id).last()
            && (last.state == TaskState::Cancelled || last.exhausted.is_some())
        {
            anyhow::bail!(
                "thread {root_id} was stopped or ran out of budget: only the user can restart it; start a new thread instead"
            );
        }
        // Un thread fini qui repart, sur la demande de Hubio : il compte
        // parmi ceux au travail.
        if writer == Writer::Orchestrator
            && self
                .current_turn(root_id)
                .is_none_or(|t| t.state.is_terminal())
        {
            self.check_threads_at_once()?;
        }
        // La suite continue le même travail : elle garde ce que le thread a
        // touché (privé, non fiable), comme ses réponses qu'elle relira. Un
        // message écrit par l'orchestrateur porte aussi ce que sa tâche a
        // touché : il a pu y recopier du contenu privé.
        let writing = via.and_then(|t| self.tasks.get(&t));
        let (labels, untrusted_from) = self
            .thread_turns(root_id)
            .into_iter()
            .chain(writing)
            .fold((Labels::default(), None), |(labels, from), t| {
                (labels.union(t.labels), from.or(t.untrusted_from.clone()))
            });
        // Et l'accord de l'utilisateur pour le nuage, s'il l'a donné au thread.
        // Seulement pour un message de l'utilisateur : Hubio ne relance pas
        // de lui-même du travail privé dans le nuage.
        let consent = (writer == Writer::User)
            .then(|| {
                self.thread_turns(root_id)
                    .iter()
                    .filter(|t| t.cloud_consent == Some(true))
                    .map(|t| t.cloud_consent_untrusted)
                    .reduce(|a, b| a || b)
            })
            .flatten();
        let limits = self.reply_budget();
        let id = self.next_task;
        let hash = self.journal.put_blob(text)?;
        self.emit(
            id,
            "task_created",
            json!({"description": blob_ref(&hash), "budget": limits.actions, "limits": limits,
                   "agent": agent, "parent": parent, "hub": hub, "follows": root_id,
                   "written_by": writer, "forwarded_from": forwarded_from, "via": via,
                   "labels": labels, "untrusted_from": untrusted_from}),
        )?;
        if let Some(untrusted) = consent {
            self.emit(
                id,
                "cloud_consent",
                json!({"from": root_id, "untrusted": untrusted}),
            )?;
        }
        self.audit(
            actor,
            json!({"type": "task_created", "task": id, "follows": root_id, "parent": parent,
                   "written_by": writer, "description": text, "agent": agent, "hub": hub}),
        )?;
        Ok(id)
    }

    /// Les échanges précédents d'un thread, pour l'agent d'une suite : la
    /// demande de départ et chaque message, avec la réponse de l'agent. Les
    /// messages renvoyés à l'orchestrateur n'en font pas partie. Même forme
    /// que la conversation d'un hub (`hub_history`).
    pub(crate) fn thread_history(&mut self, task: TaskId) -> anyhow::Result<Value> {
        let t = self.task(task)?;
        let root = t.follows.unwrap_or(task);
        let written_by = t.written_by;
        let hub = t.hub.clone();
        let mut labels = Labels::default();
        let mut exchanges = Vec::new();
        for p in self.thread_turns(root) {
            if p.id >= task || p.redirected.is_some() || p.description.is_empty() {
                continue;
            }
            let reply = self.completion(p.id);
            if reply.is_some() {
                labels = labels.union(p.labels);
            }
            exchanges.push(json!({"request": p.description, "reply": reply}));
        }
        let (lists, from_lists) = self.recalled_lists(task)?;
        labels = labels.union(from_lists);
        let current = self.task(task)?.labels;
        if current.union(labels) != current {
            self.emit(
                task,
                "labels_added",
                json!({"add": labels, "from": "thread_history"}),
            )?;
        }
        Ok(
            json!({"hub": hub, "exchanges": exchanges, "thread": root, "written_by": written_by, "lists": lists,
                 "now": crate::home::LocalTime::at(crate::core::now_ms()).describe()}),
        )
    }

    /// Le résultat écrit d'une tâche finie, s'il y en a un.
    pub(crate) fn completion(&self, task: TaskId) -> Option<String> {
        self.events
            .get(&task)?
            .iter()
            .rev()
            .find(|e| e.kind == "task_completed")
            .and_then(|e| {
                self.journal.render(&e.body)["summary"]
                    .as_str()
                    .map(str::to_owned)
            })
    }

    /// What a request takes from the replies it quotes: the labels of the
    /// tasks that wrote them, and where their untrusted content came from.
    /// A quoted passage is the agent's text, not the user's words: without
    /// this, quoting would bring back an untrusted reply that `hub_history`
    /// withholds, with the user's voice.
    pub(crate) fn quoted_labels(
        &self,
        quotes: &[TaskId],
    ) -> anyhow::Result<(Labels, Option<String>)> {
        let mut labels = Labels::default();
        let mut from = None;
        for id in quotes {
            let t = self.task(*id)?;
            labels = labels.union(t.labels);
            // The user lifted a label for that task only: its reply still
            // holds what it read (`hub_history` withholds it too).
            let lifted = self
                .events
                .get(id)
                .is_some_and(|e| e.iter().any(|e| e.kind == "label_removed"));
            labels.untrusted |= lifted;
            from = from.or(t.untrusted_from.clone());
        }
        let from = labels
            .untrusted
            .then(|| from.unwrap_or_else(|| "a reply you quoted".into()));
        Ok((labels, from))
    }

    /// The labels a task was born with: those of what its instructions may
    /// copy (`task_created`). Whoever reads the instructions takes them.
    pub(crate) fn birth_labels(&self, task: TaskId) -> Labels {
        self.events
            .get(&task)
            .and_then(|events| events.iter().find(|e| e.kind == "task_created"))
            .and_then(|e| serde_json::from_value(e.body["labels"].clone()).ok())
            .unwrap_or_default()
    }

    /// Les threads lancés par cet orchestrateur, du plus récent au plus
    /// ancien (sans leurs suites, qui font partie du thread), et les
    /// étiquettes de leurs consignes.
    pub(crate) fn threads_of(
        &self,
        orchestrator: &ComponentId,
        shown: impl Fn(&Task) -> bool,
        max: usize,
    ) -> (Vec<Value>, Labels) {
        let mut roots: Vec<&Task> = self
            .tasks
            .values()
            .filter(|t| t.follows.is_none() && !t.description.is_empty())
            .filter(|t| shown(t))
            .filter(|t| {
                t.parent
                    .and_then(|p| self.tasks.get(&p))
                    .is_some_and(|p| p.agent.as_ref() == Some(orchestrator))
            })
            .collect();
        roots.sort_by_key(|t| std::cmp::Reverse(t.id));
        roots.truncate(max);
        let labels = roots.iter().fold(Labels::default(), |acc, t| {
            acc.union(self.birth_labels(t.id))
        });
        let threads = roots
            .into_iter()
            .map(|t| {
                let agent = t.agent.as_ref();
                let name = agent
                    .and_then(|a| self.components.get(a))
                    .map(|m| m.name.clone());
                json!({"thread": t.id, "agent": agent, "agent_name": name, "about": t.description,
                       "state": self.thread_state(t.id), "hub": t.hub})
            })
            .collect();
        (threads, labels)
    }

    /// The threads a connected agent may see: its own, and those of others.
    /// All private once they leave; a title it can't trust is left out, so
    /// that it doesn't hold back the rest.
    pub(crate) fn threads_for_outside(
        &self,
        id: &ComponentId,
        shown: impl Fn(&Task) -> bool,
        max: usize,
    ) -> (Vec<Value>, Labels) {
        let mut roots: Vec<&Task> = self
            .tasks
            .values()
            .filter(|t| t.parent.is_some() && t.follows.is_none() && !t.description.is_empty())
            .filter(|t| shown(t))
            .collect();
        roots.sort_by_key(|t| std::cmp::Reverse(t.id));
        roots.truncate(max);
        let threads = roots
            .into_iter()
            .map(|t| {
                let yours = t
                    .parent
                    .and_then(|p| self.tasks.get(&p))
                    .is_some_and(|p| p.agent.as_ref() == Some(id));
                let hidden =
                    !yours && (self.written_outside(t) || self.birth_labels(t.id).untrusted);
                let name = t
                    .agent
                    .as_ref()
                    .and_then(|a| self.components.get(a))
                    .map(|m| m.name.clone());
                json!({"thread": t.id, "yours": yours, "agent": t.agent, "agent_name": name,
                       "about": (!hidden).then_some(&t.description),
                       "state": self.thread_state(t.id), "hub": t.hub})
            })
            .collect();
        let labels = Labels {
            private: true,
            untrusted: false,
        };
        (threads, labels)
    }

    /// Le message du réveil de l'orchestrateur quand un thread lui renvoie
    /// un message de l'utilisateur. Il ne contient que des mots de
    /// l'utilisateur (son message) et de l'orchestrateur (les sujets de ses
    /// threads) : rien de ce que l'agent du thread a écrit ou lu. Les
    /// étiquettes rendues sont celles de ces sujets : l'orchestrateur a pu y
    /// recopier du contenu privé.
    pub(crate) fn redirect_wake_text(
        &self,
        followup: &Task,
        orchestrator: &ComponentId,
    ) -> (String, Labels) {
        let root = followup
            .follows
            .and_then(|r| self.tasks.get(&r))
            .unwrap_or(followup);
        let agent = root
            .agent
            .as_ref()
            .and_then(|a| self.components.get(a))
            .map(|m| m.name.clone())
            .unwrap_or_else(|| "an agent".into());
        let (threads, labels) =
            self.threads_of(orchestrator, |t| t.hub == followup.hub, THREADS_IN_WAKE);
        let labels = labels.union(self.birth_labels(root.id));
        let threads = threads
            .into_iter()
            .map(|t| {
                format!(
                    "- thread {} “{}” ({}, {})",
                    t["thread"],
                    t["about"].as_str().unwrap_or_default(),
                    t["agent_name"].as_str().unwrap_or("an agent"),
                    t["state"].as_str().unwrap_or("unknown"),
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        let text = format!(
            "[Forwarded by a thread] This message comes from the system. The user wrote in \
             thread {} “{}” ({agent}) a message about something else, so the thread passed \
             it to you. Here is the user's message, word for word:\n\n{}\n\n\
             Handle it as a request the user made to you, without asking them to repeat it. \
             If one of your threads below is about it, call thread_forward with that thread's \
             number and the user's message as it is. Otherwise start a thread with \
             task_delegate, or answer directly if it is a question for you. Then tell the \
             user in one sentence where it went, citing the thread with its tag.\n\n\
             Your recent threads:\n{threads}",
            root.id, root.description, followup.description
        );
        (text, labels)
    }

    /// Si la tâche de l'orchestrateur `task` est un réveil par un renvoi,
    /// la suite de thread d'où vient le message.
    pub(crate) fn redirect_source(&self, task: TaskId) -> Option<TaskId> {
        let wake = self.tasks.get(&task)?.wake.as_ref()?;
        (wake.reason == hubio_protocol::model::WakeReason::Redirected)
            .then(|| wake.threads.first().copied())
            .flatten()
    }

    /// Comme [`Self::redirect_source`], tant que le message n'a pas encore
    /// été confié : un second thread lancé du même réveil n'en vient pas.
    pub(crate) fn unrouted_source(&self, task: TaskId) -> Option<TaskId> {
        self.redirect_source(task)
            .filter(|f| self.tasks.get(f).is_some_and(|t| t.routed_to.is_none()))
    }

    /// Note, dans la suite renvoyée, le thread où son message est allé (la
    /// première fois seulement).
    pub(crate) fn note_routed(&mut self, from: TaskId, to: TaskId) -> anyhow::Result<()> {
        if self.task(from)?.routed_to.is_none() {
            self.emit(from, "redirect_routed", json!({"to": to}))?;
        }
        Ok(())
    }
}
