//! The task lists agents publish (`todo_write`, decision 71).
//!
//! A conversation (a thread, or Hubio's conversation in a hub) can hold
//! several lists. A reply writes to the list it is on, starts another, or
//! picks up one that an earlier reply left unfinished. Nothing is shared
//! between tasks: each task keeps the lists it wrote to as it left them, and
//! the most recent state (`TodoList::updated`) is the list as it stands.
//!
//! The next reply is told which lists are unfinished (`hub_history`), under
//! the same rule as earlier replies: what an untrusted task wrote is not
//! brought back, and the labels of what is brought back go to the task.

use std::collections::BTreeMap;

use hubio_protocol::model::{TodoItem, TodoList};
use hubio_tools::todo::Todo;
use serde_json::{Value, json};

use crate::core::{Core, Task, TaskState};
use crate::hubs::{HISTORY_EXCHANGES, conversation_key};
use crate::journal::blob_ref;
use crate::protocol::{Labels, TaskEvent, TaskId};

/// Lists one reply may start.
const MAX_LISTS: usize = 8;
/// Unfinished lists brought back to the next reply, the most recent ones.
const LISTS_RECALLED: usize = 5;

impl Core {
    /// Applies `todo_updated`. An event from before there were several lists
    /// has no `list`: it is the task's first one.
    pub(crate) fn apply_todo(&mut self, event: &TaskEvent) -> anyhow::Result<()> {
        let body = self.journal.render(&event.body);
        let items: Vec<TodoItem> = body["items"]
            .as_str()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_default();
        let id = body["list"]
            .as_str()
            .map_or_else(|| event.task.to_string(), str::to_owned);
        let task = self.task_mut(event.task)?;
        if let Some(op) = body["op"].as_str() {
            task.todo_ops.insert(op.to_owned(), id.clone());
        }
        task.todo = items.clone();
        task.todo_lists.retain(|l| l.id != id);
        task.todo_lists.push(TodoList {
            id,
            title: body["title"].as_str().map(str::to_owned),
            items,
            updated: event.seq,
        });
        Ok(())
    }

    /// `todo_write`: what the agent reads back, or why the call is refused.
    pub(crate) fn write_todo(
        &mut self,
        task: TaskId,
        op: &str,
        todo: &Todo,
    ) -> anyhow::Result<Result<Value, String>> {
        // Refused once, refused again when the loop replays the call after a
        // restart, even if the list is free by then.
        if let Some(message) = self.refused_before(task, op) {
            return Ok(Err(message));
        }
        let t = self.task(task)?;
        let conversation = self.conversation_lists(task)?;
        // Taken from another reply: what it wrote now shows here.
        let mut picked_up = None;
        let id = if let Some(id) = t.todo_ops.get(op) {
            id.clone()
        } else if let Some(id) = &todo.list {
            let id = id.trim();
            if !t.todo_lists.iter().any(|l| l.id == id) {
                match conversation.get(id) {
                    Some((writer, _)) if at_work(writer) => {
                        return Ok(Err(format!(
                            "another reply is working on list {id}: start your own with new: true"
                        )));
                    }
                    Some((writer, _)) if !self.withheld(writer, t) => picked_up = Some(*writer),
                    // Withheld or unknown, said the same way: it was not
                    // told about it, so it can't know what it would replace.
                    _ => {
                        return Ok(Err(format!(
                            "no list {id} available here: start one with new: true"
                        )));
                    }
                }
            }
            id.to_owned()
        } else {
            match t.todo_lists.last() {
                Some(l) if todo.new != Some(true) => l.id.clone(),
                _ => {
                    // Its own lists only: one picked up from an earlier
                    // reply has that reply's number.
                    let own =
                        |id: &str| id.split('.').next().and_then(|n| n.parse().ok()) == Some(task);
                    let n = t.todo_lists.iter().filter(|l| own(&l.id)).count() + 1;
                    if n > MAX_LISTS {
                        return Ok(Err(format!(
                            "a reply starts at most {MAX_LISTS} lists: update one of them"
                        )));
                    }
                    if n == 1 {
                        task.to_string()
                    } else {
                        format!("{task}.{n}")
                    }
                }
            }
        };
        // This reply stopped at its limit, and a later one took the list over.
        if let Some((writer, _)) = conversation.get(&id)
            && writer.id > task
        {
            return Ok(Err(format!(
                "a later reply went on with list {id}: start another with new: true if you need one"
            )));
        }
        let before = t
            .todo_lists
            .iter()
            .find(|l| l.id == id)
            .or_else(|| conversation.get(&id).map(|(_, l)| *l));
        let title = todo
            .title()
            .or_else(|| before.and_then(|l| l.title.clone()));
        let items = todo.items();
        // The same list again writes nothing, unless this reply takes it over
        // or goes back to it from another one.
        let unchanged = t
            .todo_lists
            .last()
            .is_some_and(|l| l.id == id && l.items == items && l.title == title);
        let labels = picked_up.map_or(t.labels, |p| t.labels.union(p.labels));
        let relabel = labels != t.labels;
        if relabel {
            self.emit(
                task,
                "labels_added",
                json!({"add": labels, "from": "todo_write"}),
            )?;
        }
        if !unchanged {
            // Du texte de l'agent sur le travail de l'utilisateur : dans des
            // blocs, comme les arguments d'un outil.
            let mut body = json!({
                "items": blob_ref(&self.journal.put_blob(&serde_json::to_string(&items)?)?),
                "list": id,
                "op": op,
            });
            if let Some(title) = &title {
                body["title"] = blob_ref(&self.journal.put_blob(title)?);
            }
            self.emit(task, "todo_updated", body)?;
        }
        // The other lists of this reply, in case it lost track of them.
        let others: Vec<Value> = self
            .task(task)?
            .todo_lists
            .iter()
            .filter(|l| l.id != id && l.is_open())
            .map(|l| json!({"list": l.id, "title": l.title}))
            .collect();
        let mut out = json!({"ok": true, "list": id, "items": items.len()});
        if !others.is_empty() {
            out["other_open_lists"] = json!(others);
        }
        Ok(Ok(out))
    }

    /// The message of an earlier refusal of this same call.
    fn refused_before(&self, task: TaskId, op: &str) -> Option<String> {
        let event = self
            .events
            .get(&task)?
            .iter()
            .find(|e| e.kind == "tool_rejected" && e.body["op"] == op)?;
        self.journal.render(&event.body)["message"]
            .as_str()
            .map(str::to_owned)
    }

    /// The replies of a task's conversation: the turns of its thread, or
    /// Hubio's requests in the same conversation since the user cleared it.
    fn conversation_tasks(&self, task: TaskId) -> anyhow::Result<Vec<&Task>> {
        let t = self.task(task)?;
        let converses = t.parent.is_none()
            && t.follows.is_none()
            && t.agent
                .as_ref()
                .and_then(|a| self.components.get(a))
                .is_some_and(|m| m.is_orchestrator());
        Ok(if converses {
            let cleared = self
                .hubs
                .cleared
                .get(conversation_key(t.conversation.as_deref()))
                .copied()
                .unwrap_or(0);
            self.tasks
                .values()
                .filter(|p| {
                    p.id == task
                        || (p.id > cleared
                            && p.agent == t.agent
                            && p.parent.is_none()
                            && p.purpose == t.purpose
                            && p.conversation == t.conversation)
                })
                .collect()
        } else {
            self.thread_turns(self.thread_root(task)?)
        })
    }

    /// The lists of a task's conversation as they stand, each with the task
    /// that last wrote it.
    fn conversation_lists(
        &self,
        task: TaskId,
    ) -> anyhow::Result<BTreeMap<String, (&Task, &TodoList)>> {
        let mut lists: BTreeMap<String, (&Task, &TodoList)> = BTreeMap::new();
        for p in self.conversation_tasks(task)? {
            for l in &p.todo_lists {
                let newer = lists
                    .get(&l.id)
                    .is_none_or(|(_, known)| known.updated < l.updated);
                if newer {
                    lists.insert(l.id.clone(), (p, l));
                }
            }
        }
        Ok(lists)
    }

    /// The unfinished lists earlier replies left in this conversation, the
    /// most recent last, and the labels of the tasks that wrote them.
    pub(crate) fn recalled_lists(&self, task: TaskId) -> anyhow::Result<(Vec<Value>, Labels)> {
        let reader = self.task(task)?;
        let mut open: Vec<(&Task, &TodoList)> = self
            .conversation_lists(task)?
            .into_values()
            .filter(|(p, l)| {
                p.id != task && l.is_open() && !at_work(p) && !self.withheld(p, reader)
            })
            .collect();
        open.sort_by_key(|(_, l)| l.updated);
        // Kept as long as it is unfinished. But one old list must not label
        // every later reply for good: past the replies still recalled, only
        // the lists that add no label come back.
        let recent: Vec<TaskId> = self
            .conversation_tasks(task)?
            .iter()
            .map(|p| p.id)
            .filter(|id| *id < task)
            .collect();
        let since = recent[recent.len().saturating_sub(HISTORY_EXCHANGES)..]
            .first()
            .copied()
            .unwrap_or(0);
        open.retain(|(p, _)| p.id >= since || reader.labels.union(p.labels) == reader.labels);
        let skip = open.len().saturating_sub(LISTS_RECALLED);
        let mut labels = Labels::default();
        let mut out = Vec::new();
        for (p, l) in open.into_iter().skip(skip) {
            labels = labels.union(p.labels);
            out.push(json!({"id": l.id, "title": l.title, "items": l.items}));
        }
        Ok((out, labels))
    }

    /// What this task wrote does not come back to Hubio's conversation: it
    /// read untrusted content, or the user lifted that label for it alone.
    /// A task already untrusted (woken by a thread that browsed the Web)
    /// learns nothing it isn't labelled for: it can go on ticking the list.
    /// The turns of a thread already share their labels.
    fn withheld(&self, writer: &Task, reader: &Task) -> bool {
        let lifted = self
            .events
            .get(&writer.id)
            .is_some_and(|e| e.iter().any(|e| e.kind == "label_removed"));
        writer.parent.is_none() && (lifted || (writer.labels.untrusted && !reader.labels.untrusted))
    }
}

/// Still on its lists: running, or waiting for an answer it will act on. Not
/// one the user paused or that is at its limit, which may never go on.
fn at_work(t: &Task) -> bool {
    match t.state {
        TaskState::Running => true,
        TaskState::Suspended => !t.paused && t.exhausted.is_none(),
        _ => false,
    }
}
