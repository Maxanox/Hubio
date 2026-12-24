//! Défaire des changements : le même mécanisme pour l'utilisateur (bouton
//! « Undo changes » d'un thread, `undo_task`) et pour les agents (outils
//! `changes_list` et `changes_undo`).
//!
//! Un changement défaisable est un `tool_returned` qui porte une entrée
//! d'annulation ([`UndoEntry`]) : fichier créé ou déplacé (défait par
//! `hubio-tools`), app générée créée, hub créé, changé ou rempli, Home
//! arrangé ou brief écrit (défaits ici, par le cœur).
//!
//! Ce qu'un agent peut défaire : les changements de son thread (tous ses
//! tours) ; pour Hubio, ceux de ses réponses récentes et des threads qu'il a
//! lancés depuis elles. Chaque tâche visée exige `task:<tâche>:undo`, un
//! droit implicite ([`crate::policy::is_implicit`]) autorisé par défaut,
//! demandé si la tâche qui défait a lu du contenu non fiable (étiquettes),
//! refusé par une règle de l'utilisateur s'il en écrit une.
//!
//! Rien de l'utilisateur n'est défait : un emplacement repris refuse
//! (`hubio_tools::undo`), un fichier modifié après l'agent reste en place
//! quand c'est un agent qui défait, un hub où l'utilisateur a rangé quelque
//! chose n'est pas supprimé, une app réécrite depuis par une autre réponse
//! non plus.

use std::collections::BTreeSet;

use hubio_manifest::{Capability, ComponentId};
use hubio_tools::task::{CHANGES_TOOL, ChangesArgs, UNDO_TOOL, UndoArgs, change_id};
use hubio_tools::{ToolError, ToolRun, UndoEntry};
use serde_json::{Value, json};

use super::{Called, Returned};
use crate::core::Core;
use crate::protocol::{Labels, TaskId};

/// Réponses de Hubio regardées par `changes_list` (les plus récentes).
const RECENT_REPLIES: usize = 12;
/// Changements rendus au plus par `changes_list`.
const MAX_LISTED: usize = 60;

/// Les outils qui n'ont rien changé à défaire, même s'ils écrivent : ils
/// lancent du travail, posent une question, tiennent une liste.
const NOT_CHANGES: &[&str] = &[
    hubio_tools::task::DELEGATE_TOOL,
    hubio_tools::task::FORWARD_TOOL,
    hubio_tools::task::REDIRECT_TOOL,
    hubio_tools::task::SKIP_TOOL,
    hubio_tools::hub::MESSAGE_TOOL,
    UNDO_TOOL,
    hubio_tools::plan::PLAN_TOOL,
    hubio_tools::todo::TODO_TOOL,
    hubio_tools::ask::ASK_TOOL,
];

/// Un changement d'une tâche, lu dans son journal.
pub(crate) struct Change {
    pub task: TaskId,
    pub op: String,
    pub tool: Option<String>,
    /// `None` : le changement ne se défait pas.
    pub undo: Option<UndoEntry>,
    pub undone: bool,
    pub ts_ms: u64,
}

impl Core {
    /// Les changements d'une tâche, dans l'ordre : ceux qu'on peut défaire,
    /// et (`all`) les écritures réussies qui ne se défont pas.
    pub(crate) fn changes_of(&self, task: TaskId, all: bool) -> Vec<Change> {
        let mut out = Vec::new();
        let mut tools = std::collections::BTreeMap::new();
        for e in self.events.get(&task).into_iter().flatten() {
            match e.kind.as_str() {
                "tool_called" => {
                    if let Ok(c) = serde_json::from_value::<Called>(e.body.clone()) {
                        tools.insert(c.op, c.tool);
                    }
                }
                "tool_returned" => {
                    let Ok(r) = serde_json::from_value::<Returned>(e.body.clone()) else {
                        continue;
                    };
                    let tool = tools.get(&r.op).cloned();
                    if r.undo.is_none() {
                        // Une écriture réussie sans annulation possible.
                        let writes =
                            tool.as_deref().is_some_and(|name| {
                                !NOT_CHANGES.contains(&name)
                                    && self.broker.registry.get(name).is_some_and(|t| {
                                        t.effect() != hubio_tools::ToolEffect::Read
                                    })
                            });
                        if !all || r.is_error || !writes {
                            continue;
                        }
                    }
                    out.push(Change {
                        task,
                        undone: self.broker.undone.contains(&(task, r.op.clone())),
                        op: r.op,
                        tool,
                        undo: r.undo,
                        ts_ms: e.ts_ms,
                    });
                }
                _ => {}
            }
        }
        out
    }

    /// What a task changed then took back, as it stands: the changes undone
    /// during the task that nothing it did since replaces. A small model
    /// sometimes undoes its own work and reports it as done; the user, and
    /// Hubio when it is woken, read this under the report.
    pub(crate) fn retracted_note(&self, task: TaskId) -> Option<String> {
        let (undone, kept): (Vec<_>, Vec<_>) = self
            .changes_of(task, false)
            .into_iter()
            .partition(|c| c.undone);
        let said = |list: &[Change]| -> Vec<String> {
            let mut out: Vec<String> = Vec::new();
            for entry in list.iter().filter_map(|c| c.undo.as_ref()) {
                let did = self.describe_change(entry);
                if !did.is_empty() && !out.contains(&did) {
                    out.push(did);
                }
            }
            out
        };
        let kept = said(&kept);
        let mut gone = said(&undone);
        gone.retain(|did| !kept.contains(did));
        if gone.is_empty() {
            return None;
        }
        let more = gone.len().saturating_sub(3);
        gone.truncate(3);
        let mut list = gone.join("; ");
        if more > 0 {
            list.push_str(&format!("; {more} more"));
        }
        Some(format!(
            "*Added by the system: this was undone before the end, so it is not there: {list}.*"
        ))
    }

    /// The files a task made or changed.
    fn files_of(&self, task: TaskId) -> Vec<String> {
        let mut paths: Vec<String> = Vec::new();
        for change in self.changes_of(task, false) {
            let path = match change.undo {
                Some(UndoEntry::Remove { path }) => path,
                Some(UndoEntry::Revert { path, .. }) => path,
                _ => continue,
            };
            if !change.undone && !paths.contains(&path) {
                paths.push(path);
            }
        }
        paths
    }

    /// The docs, tables and other files a thread (and those it started) wrote
    /// itself, and that are still there: what comes with it in a hub. Not its
    /// folders: what the user puts there since is not its work.
    pub(crate) fn files_written(&self, task: TaskId) -> Vec<String> {
        const WRITE: [&str; 2] = ["fs_write", hubio_tools::sheet::CREATE_TOOL];
        let mut paths: Vec<String> = Vec::new();
        for id in self.with_threads(task) {
            for change in self.changes_of(id, false) {
                if let Some(UndoEntry::Remove { path }) = change.undo
                    && !change.undone
                    && change.tool.is_some_and(|t| WRITE.contains(&t.as_str()))
                    && !paths.contains(&path)
                    && self.file_digest(&path).is_some()
                {
                    paths.push(path);
                }
            }
        }
        paths
    }

    /// The files a thread made or changed, with the tag that shows each: who
    /// reads its result can point at the doc, not only say where docs are.
    pub(crate) fn files_made(&self, task: TaskId) -> String {
        const MAX: usize = 6;
        let paths = self.files_of(task);
        if paths.is_empty() {
            return String::new();
        }
        let mut out = String::from(
            "\n\nThe files it made or changed: name each one you speak of by its tag, \
             which the user can open.",
        );
        for path in paths.iter().take(MAX) {
            let kind = if crate::hubs::is_doc_path(path) {
                "doc"
            } else {
                "file"
            };
            let id = crate::catalog::handle_of(&format!("{kind}:{path}"));
            out.push_str(&format!("\n- {path}: <Item id=\"{id}\"/>"));
        }
        out
    }

    /// Le changement en clair, pour l'utilisateur et pour les agents.
    pub(crate) fn describe_change(&self, entry: &UndoEntry) -> String {
        match entry {
            UndoEntry::MoveBack { from, to } => format!("moved {to} to {from}"),
            UndoEntry::Remove { path } => format!("created {path}"),
            UndoEntry::Revert { path, .. } => format!("edited {path}"),
            UndoEntry::DeleteApp { app } => {
                let name = app
                    .parse::<ComponentId>()
                    .ok()
                    .and_then(|id| self.components.get(&id).map(|m| m.name.clone()));
                match name {
                    Some(n) => format!("created the app “{n}” ({app})"),
                    None => format!("created the app {app}"),
                }
            }
            UndoEntry::DeleteHub { hub } => {
                format!("created the hub “{}”", self.hub_name(hub))
            }
            UndoEntry::HubRemove { hub, kind, target } => format!(
                "put the {kind} {target} in the hub “{}”",
                self.hub_name(hub)
            ),
            UndoEntry::HubRestore {
                hub,
                name,
                description,
                archived,
                ..
            } => {
                let mut what = Vec::new();
                if name.is_some() {
                    what.push("renamed");
                }
                if description.is_some() {
                    what.push("described");
                }
                match archived {
                    Some(false) => what.push("archived"),
                    Some(true) => what.push("brought back"),
                    None => {}
                }
                format!("{} the hub “{}”", what.join(" and "), self.hub_name(hub))
            }
            UndoEntry::HomeLayoutRestore { .. } | UndoEntry::HomeBriefRestore { .. } => {
                Core::describe_home_change(entry).unwrap_or_default()
            }
            UndoEntry::AgendaRemove { .. } | UndoEntry::AgendaRestore { .. } => {
                self.describe_agenda_change(entry).unwrap_or_default()
            }
            UndoEntry::AppearanceRestore { .. } => "changed how Hubio looks".into(),
            UndoEntry::WebPagesRestore { .. } => {
                Core::describe_web_pages_change(entry).unwrap_or_default()
            }
            UndoEntry::MemoryRemove { .. }
            | UndoEntry::MemoryRestore { .. }
            | UndoEntry::MemoryUnforget { .. } => {
                Core::describe_memory_change(entry).unwrap_or_default()
            }
            UndoEntry::ProfileRestore { .. } => {
                Core::describe_profile_change(entry).unwrap_or_default()
            }
        }
    }

    /// Pourquoi un changement ne peut pas être défait maintenant, sans rien
    /// essayer (rien n'est journalisé : il pourra l'être plus tard).
    /// `by_agent` : c'est un agent qui défait (pas l'utilisateur).
    fn undo_blocked(&self, change: &Change, entry: &UndoEntry, by_agent: bool) -> Option<String> {
        match entry {
            UndoEntry::HomeLayoutRestore { .. } | UndoEntry::HomeBriefRestore { .. } => {
                self.home_undo_blocked(entry)
            }
            UndoEntry::AgendaRemove { .. } | UndoEntry::AgendaRestore { .. } => {
                self.agenda_undo_blocked(entry)
            }
            UndoEntry::AppearanceRestore { after, .. } => self.appearance_undo_blocked(after),
            UndoEntry::WebPagesRestore { .. } => self.web_pages_undo_blocked(entry),
            UndoEntry::MemoryRemove { .. }
            | UndoEntry::MemoryRestore { .. }
            | UndoEntry::MemoryUnforget { .. } => self.memory_undo_blocked(entry),
            UndoEntry::ProfileRestore { .. } => self.profile_undo_blocked(entry, by_agent),
            UndoEntry::Remove { path } if by_agent => {
                let ctx = self.broker.ctx.as_ref()?;
                hubio_tools::changed_since(ctx, entry, change.ts_ms).then(|| {
                    format!("{path} was changed after it was written: left in place (the user can undo it from the thread)")
                })
            }
            UndoEntry::DeleteHub { hub } => {
                let c = self.hub(hub).ok()?;
                // Supprimer un hub ne se rattrape pas : seulement s'il n'a
                // rien de l'utilisateur (chose rangée, accord donné pour ce hub).
                let user = c.members.iter().any(|m| m.added_by == "user")
                    || c.docs.iter().any(|n| n.added_by == "user")
                    || !c.grants.is_empty();
                user.then(|| {
                    format!(
                        "the user has made the hub “{}” theirs since (things put in it, or rights given for it): left in place",
                        c.name
                    )
                })
            }
            UndoEntry::DeleteApp { app } => {
                let id = app.parse::<ComponentId>().ok()?;
                self.components.get(&id)?;
                // Seulement l'app écrite dans ce thread : pas une autre au même
                // identifiant, ni une version réécrite ailleurs depuis.
                let last = self.app_meta(&id).task;
                let same = last.is_some_and(|l| {
                    self.thread_root(l).ok() == self.thread_root(change.task).ok()
                });
                (!same).then(|| {
                    format!("the app {app} was rewritten or replaced since: left in place")
                })
            }
            UndoEntry::HubRestore {
                hub,
                to_name,
                to_description,
                to_archived,
                ..
            } => {
                let c = self.hub(hub).ok()?;
                let changed = to_name.as_ref().is_some_and(|n| *n != c.name)
                    || to_description.as_ref().is_some_and(|d| *d != c.description)
                    || to_archived.is_some_and(|a| a != c.archived);
                changed.then(|| {
                    format!(
                        "the hub “{}” was changed again since: left as it is",
                        c.name
                    )
                })
            }
            UndoEntry::HubRemove { hub, kind, target } => {
                let c = self.hub(hub).ok()?;
                let by_user = if kind == "doc" {
                    c.docs
                        .iter()
                        .any(|n| n.path == *target && n.added_by == "user")
                } else {
                    c.members.iter().any(|m| {
                        crate::hubs::kind_name(m.kind) == kind
                            && m.target == *target
                            && m.added_by == "user"
                    })
                };
                by_user.then(|| {
                    format!(
                        "the user put {target} in the hub “{}” again: left there",
                        c.name
                    )
                })
            }
            _ => None,
        }
    }

    /// Défait une entrée et le journalise (`undone`, réussi ou non). Une
    /// écriture défaite ne l'est jamais deux fois ; un essai raté peut être
    /// refait. Rend (réussi, message). Des opérations courtes (renommages,
    /// retraits), faites sous le verrou du cœur comme `undo_task`.
    pub(crate) fn undo_entry(
        &mut self,
        actor: &str,
        task: TaskId,
        op: &str,
        entry: &UndoEntry,
    ) -> anyhow::Result<(bool, String)> {
        let result = match entry {
            UndoEntry::MoveBack { .. } | UndoEntry::Remove { .. } | UndoEntry::Revert { .. } => {
                let ctx =
                    self.broker.ctx.clone().ok_or_else(|| {
                        anyhow::anyhow!("the core has no data root (hubiod --home)")
                    })?;
                hubio_tools::undo(&ctx, entry).map_err(|e| e.to_string())
            }
            _ => self
                .undo_in_core(actor, entry)
                .map_err(|e| format!("{e:#}")),
        };
        let (ok, message) = match result {
            Ok(m) => (true, m),
            Err(m) => (false, m),
        };
        self.emit(
            task,
            "undone",
            json!({"op": op, "ok": ok, "message": message, "entry": entry}),
        )?;
        self.audit(
            actor,
            json!({"type": "undo", "task": task, "op": op, "ok": ok, "entry": entry}),
        )?;
        // Un fichier créé puis retiré quitte aussi le hub où il avait été
        // rangé (pas de membre mort).
        if ok && let UndoEntry::Remove { path } = entry {
            let path = path.clone();
            if let Err(e) = self.forget_removed(actor, &path) {
                self.audit(
                    actor,
                    json!({"type": "hub_follow_up", "task": task, "path": path, "ok": false, "error": e.to_string()}),
                )?;
            }
        }
        Ok((ok, message))
    }

    /// Défait un changement de l'état du cœur.
    fn undo_in_core(&mut self, actor: &str, entry: &UndoEntry) -> anyhow::Result<String> {
        match entry {
            UndoEntry::DeleteApp { app } => {
                let id: ComponentId = app.parse()?;
                if !self.components.contains_key(&id) {
                    return Ok(format!("the app {app} no longer exists"));
                }
                let name = self
                    .components
                    .get(&id)
                    .map(|m| m.name.clone())
                    .unwrap_or_default();
                // Elle quitte d'abord les hubs où elle était rangée.
                let hubs: Vec<String> = self
                    .hubs
                    .hubs
                    .values()
                    .filter(|c| {
                        c.members.iter().any(|m| {
                            m.kind == crate::protocol::MemberKind::App && m.target == id.as_str()
                        })
                    })
                    .map(|c| c.id.clone())
                    .collect();
                for hub in hubs {
                    let member = crate::protocol::HubMember {
                        kind: crate::protocol::MemberKind::App,
                        target: id.to_string(),
                    };
                    self.remove_from_hub(actor, &hub, &member)?;
                }
                let peer = match actor.parse::<ComponentId>() {
                    Ok(agent) if actor != "user" => crate::identity::Peer::Agent(agent),
                    _ => crate::identity::Peer::User,
                };
                self.delete_app(&peer, id)?;
                Ok(format!("app “{name}” ({app}) deleted"))
            }
            UndoEntry::DeleteHub { hub } => {
                let Ok(c) = self.hub(hub) else {
                    return Ok(format!("the hub {hub} no longer exists"));
                };
                let name = c.name.clone();
                self.delete_hub(actor, hub)?;
                Ok(format!("hub “{name}” deleted"))
            }
            UndoEntry::HubRemove { hub, kind, target } => {
                let Ok(c) = self.hub(hub) else {
                    return Ok(format!("the hub {hub} no longer exists"));
                };
                let name = c.name.clone();
                let member = crate::protocol::HubMember {
                    kind: serde_json::from_value(json!(kind))?,
                    target: target.clone(),
                };
                match self.remove_from_hub(actor, hub, &member) {
                    Ok(_) => Ok(format!("{target} taken out of the hub “{name}”")),
                    Err(_) => Ok(format!("{target} was no longer in the hub “{name}”")),
                }
            }
            UndoEntry::HubRestore {
                hub,
                name,
                description,
                archived,
                ..
            } => {
                self.hub(hub)?;
                self.restore_hub(actor, hub, name.clone(), description.clone(), *archived)?;
                Ok(format!("hub “{}” put back as it was", self.hub_name(hub)))
            }
            UndoEntry::HomeLayoutRestore { .. } | UndoEntry::HomeBriefRestore { .. } => {
                self.home_undo(entry)
            }
            UndoEntry::AgendaRemove { .. } | UndoEntry::AgendaRestore { .. } => {
                self.agenda_undo_entry(actor, entry)
            }
            UndoEntry::AppearanceRestore { before, after } => self.appearance_undo(before, after),
            UndoEntry::WebPagesRestore { .. } => self.web_pages_undo(entry),
            UndoEntry::MemoryRemove { .. }
            | UndoEntry::MemoryRestore { .. }
            | UndoEntry::MemoryUnforget { .. } => self.memory_undo(entry),
            UndoEntry::ProfileRestore { .. } => self.profile_undo(entry),
            UndoEntry::MoveBack { .. } | UndoEntry::Remove { .. } | UndoEntry::Revert { .. } => {
                anyhow::bail!("a change to files is undone by hubio-tools")
            }
        }
    }

    /// Les tâches dont l'agent de `task` peut voir et défaire les
    /// changements : son thread (tous ses tours) ; pour Hubio, ses
    /// réponses récentes. Plus, dans les deux cas, les threads lancés
    /// depuis elles, avec tous leurs tours.
    pub(crate) fn undo_scope(&self, caller: &ComponentId, task: TaskId) -> Vec<TaskId> {
        let Ok(t) = self.task(task) else {
            return Vec::new();
        };
        let mut base: Vec<TaskId> = if caller.as_str() == crate::components::NATIVE_AGENT
            && t.parent.is_none()
            && t.follows.is_none()
        {
            let mut mine: Vec<TaskId> = self
                .tasks
                .values()
                .filter(|o| {
                    o.agent.as_ref() == Some(caller) && o.parent.is_none() && o.follows.is_none()
                })
                .map(|o| o.id)
                .collect();
            mine.sort_unstable();
            let skip = mine.len().saturating_sub(RECENT_REPLIES);
            let mut base = mine.split_off(skip);
            // Ses passages sur le Home (agent du Home) : Hubio les défait aussi.
            let mut passes: Vec<TaskId> = self
                .tasks
                .values()
                .filter(|o| o.purpose.as_deref() == Some(crate::home::HOME_PURPOSE))
                .map(|o| o.id)
                .collect();
            passes.sort_unstable();
            let skip = passes.len().saturating_sub(RECENT_REPLIES);
            base.extend(passes.split_off(skip));
            base
        } else {
            self.thread_ids(task)
        };
        let parents: BTreeSet<TaskId> = base.iter().copied().collect();
        let threads: Vec<TaskId> = self
            .tasks
            .values()
            .filter(|o| o.parent.is_some_and(|p| parents.contains(&p)) && o.follows.is_none())
            .map(|o| o.id)
            .collect();
        for root in threads {
            for turn in self.thread_ids(root) {
                if !base.contains(&turn) {
                    base.push(turn);
                }
            }
        }
        base.sort_unstable();
        base
    }

    /// Le fil où une tâche du périmètre a travaillé, pour l'agent.
    fn change_place(&self, caller: &ComponentId, own: TaskId, task: TaskId) -> Value {
        let root = self.thread_root(task).unwrap_or(task);
        let t = self.tasks.get(&root);
        let agent = t.and_then(|t| t.agent.clone());
        let mine = agent.as_ref() == Some(caller) && self.thread_ids(own).contains(&task);
        let is_thread = t.is_some_and(|t| self.is_thread(t));
        let state = self.current_turn(root).map(|c| {
            if c.state.is_terminal() || c.paused {
                "finished"
            } else {
                "working"
            }
        });
        json!({
            "where": if mine { "your current work".to_owned() }
                     else if is_thread { format!("thread {root}") }
                     else { format!("your reply #{task}") },
            "agent": agent.and_then(|a| self.components.get(&a).map(|m| m.name.clone())),
            "about": t.map(|t| crate::app_context::without_viewing(&t.description).chars().take(120).collect::<String>()),
            "state": state,
        })
    }

    /// Les capabilities d'un appel à `changes_list` ou `changes_undo` : le
    /// cœur vérifie que chaque tâche visée est dans le périmètre de l'agent.
    pub(crate) fn changes_required(
        &self,
        caller: &ComponentId,
        task: TaskId,
        name: &str,
        arguments: &Value,
    ) -> Result<Vec<Capability>, ToolError> {
        let scope = self.undo_scope(caller, task);
        let cap = |t: TaskId, action: &str| {
            Capability::new("task", &t.to_string(), action)
                .map_err(|e| ToolError::Invalid(e.to_string()))
        };
        if name == CHANGES_TOOL {
            let a = ChangesArgs::parse(arguments)?;
            if let Some(thread) = a.thread
                && !scope.contains(&thread)
            {
                return Err(ToolError::Invalid(format!(
                    "{thread} is not one of your threads; call changes_list without thread"
                )));
            }
            return Ok(vec![cap(a.thread.unwrap_or(task), "changes")?]);
        }
        let a = UndoArgs::parse(arguments)?;
        let mut tasks = BTreeSet::new();
        for id in &a.changes {
            let (t, _) = change_id(id)?;
            if !scope.contains(&t) {
                return Err(ToolError::Invalid(format!(
                    "{id} is not a change you can undo (not from your thread{}); call changes_list",
                    if caller.as_str() == crate::components::NATIVE_AGENT {
                        ", your recent replies or their threads"
                    } else {
                        ""
                    }
                )));
            }
            tasks.insert(t);
        }
        tasks.into_iter().map(|t| cap(t, "undo")).collect()
    }

    /// `changes_list` : les changements du périmètre, du plus récent au plus
    /// ancien, groupés par fil.
    pub(crate) fn changes_list_tool(
        &self,
        caller: &ComponentId,
        task: TaskId,
        arguments: &Value,
    ) -> Result<ToolRun, ToolError> {
        let a = ChangesArgs::parse(arguments)?;
        let tasks = match a.thread {
            Some(thread) => self.thread_ids(thread),
            None => self.undo_scope(caller, task),
        };
        let mut changes: Vec<Change> = tasks
            .iter()
            .flat_map(|t| self.changes_of(*t, true))
            .collect();
        changes.sort_by(|x, y| y.ts_ms.cmp(&x.ts_ms).then(y.task.cmp(&x.task)));
        changes.truncate(MAX_LISTED);
        let mut groups: Vec<(TaskId, Value, Vec<Value>, Vec<Value>)> = Vec::new();
        for c in &changes {
            let root = self.thread_root(c.task).unwrap_or(c.task);
            let key = if self.tasks.get(&root).is_some_and(|t| self.is_thread(t)) {
                root
            } else {
                c.task
            };
            let i = match groups.iter().position(|g| g.0 == key) {
                Some(i) => i,
                None => {
                    groups.push((
                        key,
                        self.change_place(caller, task, c.task),
                        Vec::new(),
                        Vec::new(),
                    ));
                    groups.len() - 1
                }
            };
            match &c.undo {
                Some(entry) => groups[i].2.push(json!({
                    "id": format!("{}:{}", c.task, c.op),
                    "did": self.describe_change(entry),
                    "undone": c.undone,
                })),
                None => groups[i].3.push(json!({
                    "tool": c.tool,
                    "note": "can't be undone",
                })),
            }
        }
        let out: Vec<Value> = groups
            .into_iter()
            .map(|(_, mut place, can, cannot)| {
                place["changes"] = Value::Array(can);
                if !cannot.is_empty() {
                    place["cannot_undo"] = Value::Array(cannot);
                }
                place
            })
            .collect();
        let output = if out.is_empty() {
            json!({"changes": [], "note": "No change made here can be undone."})
        } else {
            json!({"changes": out, "note": "Undo with changes_undo and the ids. Changes already undone are marked undone."})
        };
        Ok(ToolRun {
            output: output.to_string(),
            labels: Labels::default(),
            undo: None,
        })
    }

    /// `changes_undo` : défait les changements donnés, du plus récent au plus
    /// ancien, et dit pour chacun s'il l'a été.
    pub(crate) fn changes_undo_tool(
        &mut self,
        caller: &ComponentId,
        task: TaskId,
        arguments: &Value,
    ) -> Result<ToolRun, ToolError> {
        let failed = |e: anyhow::Error| ToolError::Failed(format!("{e:#}"));
        let a = UndoArgs::parse(arguments)?;
        let scope = self.undo_scope(caller, task);
        let mut wanted: Vec<(String, TaskId, String)> = Vec::new();
        for id in &a.changes {
            let (t, op) = change_id(id)?;
            if !wanted.iter().any(|(_, wt, wo)| *wt == t && *wo == op) {
                wanted.push((id.trim().to_owned(), t, op));
            }
        }
        let mut found: Vec<(String, Change)> = Vec::new();
        let mut not_undone: Vec<Value> = Vec::new();
        for (id, t, op) in wanted {
            if !scope.contains(&t) {
                not_undone.push(json!({"id": id, "why": "not one of your changes"}));
                continue;
            }
            match self.changes_of(t, false).into_iter().find(|c| c.op == op) {
                Some(c) => found.push((id, c)),
                None => not_undone.push(json!({"id": id, "why": "no change with this id can be undone (unknown id, or nothing to undo)"})),
            }
        }
        // Du plus récent au plus ancien : l'app sort du hub avant que le hub
        // ne parte, un fichier revient avant son dossier.
        found.sort_by(|(_, x), (_, y)| y.ts_ms.cmp(&x.ts_ms).then(y.task.cmp(&x.task)));
        let mut undone: Vec<Value> = Vec::new();
        for (id, c) in found {
            let entry = c.undo.clone().expect("changement défaisable");
            let did = self.describe_change(&entry);
            if c.undone {
                not_undone.push(json!({"id": id, "did": did, "why": "already undone"}));
                continue;
            }
            // Le thread travaille-t-il encore (son tour en cours, pas celui
            // du changement) ? Sauf si c'est l'appelant qui défait le sien.
            let root = self.thread_root(c.task).map_err(failed)?;
            let busy = self
                .current_turn(root)
                .is_some_and(|cur| cur.id != task && !(cur.state.is_terminal() || cur.paused));
            if busy {
                not_undone.push(json!({"id": id, "did": did, "why": "its thread is still working: undo it once the thread has finished"}));
                continue;
            }
            if let Some(why) = self.undo_blocked(&c, &entry, true) {
                not_undone.push(json!({"id": id, "did": did, "why": why}));
                continue;
            }
            // Une erreur du journal ne cache pas ce qui est déjà défait.
            let (ok, message) = match self.undo_entry(caller.as_str(), c.task, &c.op, &entry) {
                Ok(r) => r,
                Err(e) => (false, format!("{e:#}")),
            };
            if ok {
                undone.push(json!({"id": id, "did": did, "result": message}));
            } else {
                not_undone.push(json!({"id": id, "did": did, "why": message}));
            }
        }
        // What the agent has just taken back of the work it was asked for.
        let own = undone.iter().any(|u| {
            u["id"]
                .as_str()
                .and_then(|id| change_id(id).ok())
                .is_some_and(|(t, _)| t == task)
        });
        let next = if own {
            "The changes in `undone` are NOT there any more. If the user asked for them, make them again, correctly, before you finish. Otherwise say plainly that they were undone. Never report them as done."
        } else if not_undone.is_empty() {
            "Tell the user what was undone."
        } else {
            "Tell the user what was undone, and plainly what was NOT undone and why. Never say something was undone if it is in not_undone."
        };
        Ok(ToolRun {
            output: json!({"undone": undone, "not_undone": not_undone, "next": next}).to_string(),
            labels: Labels::default(),
            undo: None,
        })
    }

    /// Pour l'utilisateur (`undo_task`) : la raison de laisser un changement
    /// en place, s'il y en a une.
    pub(crate) fn user_undo_blocked(
        &self,
        task: TaskId,
        op: &str,
        entry: &UndoEntry,
    ) -> Option<String> {
        let c = self
            .changes_of(task, false)
            .into_iter()
            .find(|c| c.op == op)?;
        self.undo_blocked(&c, entry, false)
    }
}
