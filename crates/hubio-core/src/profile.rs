//! The user's profile: typed fields (first name, email, city…), each empty
//! until the user or Hubio fills it. The list and the formats are in
//! `hubio_tools::profile`; the design in docs/profil.md.
//!
//! - **Where**: two tables of `memory.db`. The profile is memory that code
//!   can use: same database, same switch, same "Ask me each time".
//! - **Who writes**: the user (Settings › Profile) and Hubio, with
//!   `profile_set`, which can be undone. Never a task that read untrusted
//!   content: the OS and the apps take these values as true, so there is no
//!   such thing as an untrusted field.
//! - **What Hubio gets** ([`Access`], chosen per field): the value at the
//!   start of each request, the value when a request needs it
//!   (`profile_read`), or nothing. The recall setting of the memory applies
//!   on top.
//! - **Apps**: `profile:<field>:read`, one right per field, read-only.
//! - A field the user empties or rewrites leaves nothing of its past behind.

mod forms;

use std::collections::BTreeMap;

use hubio_manifest::{Capability, ComponentId};
use hubio_tools::profile::{self as tools, Access, COUNTRIES, Field, ReadArgs, SetArgs};
use hubio_tools::{ToolError, ToolRun, UndoEntry};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::core::{Core, now_ms};
use crate::memory::{Memory, Recall};
use crate::protocol::{Labels, Response, TaskId};

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS profile(
    field TEXT PRIMARY KEY,
    value TEXT,
    origin TEXT NOT NULL,
    task INTEGER,
    private INTEGER NOT NULL DEFAULT 0,
    updated_ms INTEGER NOT NULL
);
-- The row before a change by Hubio, to undo it.
CREATE TABLE IF NOT EXISTS profile_history(
    version INTEGER PRIMARY KEY AUTOINCREMENT,
    field TEXT NOT NULL,
    row TEXT NOT NULL,
    created_ms INTEGER NOT NULL
);
";
/// The key of the access choices in the `setting` table.
const ACCESS_KEY: &str = "profile_access";

/// A field that was filled at least once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Row {
    /// None: Hubio emptied it (the row stays so that it can be undone).
    value: Option<String>,
    /// `user` (Settings), `chat` (Hubio, during a request of the user) or
    /// `wake` (Hubio, woken by a thread), as for memories; `outside` (an
    /// agent the user connected, after their yes) or `connected` (the same,
    /// without it: their choice).
    origin: String,
    task: Option<TaskId>,
    /// Written by a private task.
    private: bool,
    updated_ms: u64,
}

fn read_row(conn: &Connection, field: Field) -> anyhow::Result<Option<Row>> {
    Ok(conn
        .query_row(
            "SELECT value, origin, task, private, updated_ms FROM profile WHERE field = ?1",
            [field.id()],
            |r| {
                Ok(Row {
                    value: r.get(0)?,
                    origin: r.get(1)?,
                    task: r.get::<_, Option<i64>>(2)?.map(|t| t as u64),
                    private: r.get(3)?,
                    updated_ms: r.get::<_, i64>(4)? as u64,
                })
            },
        )
        .optional()?)
}

fn write_row(conn: &Connection, field: Field, row: &Row) -> anyhow::Result<()> {
    conn.execute(
        "INSERT INTO profile(field, value, origin, task, private, updated_ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(field) DO UPDATE SET value = excluded.value, origin = excluded.origin,
           task = excluded.task, private = excluded.private, updated_ms = excluded.updated_ms",
        params![
            field.id(),
            row.value,
            row.origin,
            row.task.map(|t| t as i64),
            row.private,
            row.updated_ms as i64
        ],
    )?;
    Ok(())
}

fn erase(conn: &Connection, field: Field) -> anyhow::Result<()> {
    conn.execute("DELETE FROM profile_history WHERE field = ?1", [field.id()])?;
    conn.execute("DELETE FROM profile WHERE field = ?1", [field.id()])?;
    Ok(())
}

fn version(conn: &Connection, version: u64) -> anyhow::Result<Option<Row>> {
    let row: Option<String> = conn
        .query_row(
            "SELECT row FROM profile_history WHERE version = ?1",
            [version as i64],
            |r| r.get(0),
        )
        .optional()?;
    Ok(row.map(|r| serde_json::from_str(&r)).transpose()?)
}

/// What can't be undone any more, once the journals are gone.
pub(crate) fn purge(conn: &Connection, before_ms: u64) -> anyhow::Result<()> {
    conn.execute(
        "DELETE FROM profile_history WHERE created_ms < ?1",
        [before_ms as i64],
    )?;
    conn.execute(
        "DELETE FROM profile WHERE value IS NULL AND updated_ms < ?1",
        [before_ms as i64],
    )?;
    Ok(())
}

impl Memory {
    /// What the user chose for each field. Unreadable choices close every
    /// field rather than open one the user had closed.
    fn profile_access(&self) -> anyhow::Result<BTreeMap<Field, Access>> {
        let saved: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM setting WHERE key = ?1",
                [ACCESS_KEY],
                |r| r.get(0),
            )
            .optional()?;
        let mut out: BTreeMap<Field, Access> = Field::ALL
            .iter()
            .map(|f| (*f, f.default_access()))
            .collect();
        if let Some(s) = saved {
            match serde_json::from_str::<BTreeMap<Field, Access>>(&s) {
                Ok(chosen) => out.extend(chosen),
                Err(_) => out.values_mut().for_each(|a| *a = Access::Never),
            }
        }
        Ok(out)
    }

    /// The value of a field, for the OS and the apps.
    fn profile_value(&self, field: Field) -> anyhow::Result<Option<String>> {
        Ok(read_row(&self.conn, field)?.and_then(|r| r.value))
    }

    /// May Hubio get this value without asking for it, with the recall
    /// setting? The same rule as for a memory.
    fn profile_recalled(&self, row: &Row) -> bool {
        match self.settings.recall {
            Recall::Off => false,
            Recall::Confirmed => row.origin == "user",
            Recall::User => row.origin == "user" || (row.origin != "wake" && !row.private),
            Recall::All => true,
        }
    }
}

fn failed(e: anyhow::Error) -> ToolError {
    ToolError::Failed(format!("{e:#}"))
}

fn closed(field: Field) -> ToolError {
    ToolError::Invalid(format!(
        "{}: the user keeps this field from you (Settings › Profile)",
        field.id()
    ))
}

fn saved_note(filled: bool) -> &'static str {
    if filled {
        "Saved in the user's profile. The user sees it in Settings › Profile and can undo it."
    } else {
        "The field is empty now. The user can undo it."
    }
}

fn after(row: Option<&Row>) -> u64 {
    now_ms().max(row.map_or(0, |r| r.updated_ms + 1))
}

fn parse_field(id: &str) -> anyhow::Result<Field> {
    Field::from_id(id).ok_or_else(|| anyhow::anyhow!("no field {id} in the profile"))
}

impl Core {
    // ---- The user (Settings › Profile) and the OS ----

    /// What the OS calls the user (the Home's greeting): their preferred
    /// name, else their first name; none while both are empty.
    pub(crate) fn user_name(&self) -> Option<String> {
        [Field::Nickname, Field::FirstName]
            .into_iter()
            .find_map(|f| self.memory.profile_value(f).ok().flatten())
    }

    /// The language Hubio writes its briefs in: the one of the profile, when
    /// it may use it, else the one of the interface.
    pub(crate) fn writes_in(&self) -> String {
        let m = &self.memory;
        let own = || -> Option<String> {
            if !m.settings.enabled || m.settings.recall == Recall::Off {
                return None;
            }
            let field = Field::Language;
            if m.profile_access().ok()?[&field] != Access::Always {
                return None;
            }
            let row = read_row(&m.conn, field).ok()??;
            m.profile_recalled(&row).then_some(row.value).flatten()
        };
        own().unwrap_or_else(|| "en".into())
    }

    /// The same, as the end of what a pass is asked: a model follows the
    /// language it is spoken to in, unless it is told right there.
    pub(crate) fn write_it_in(&self) -> String {
        let code = self.writes_in();
        let name = match code.split('-').next().unwrap_or_default() {
            "en" => return String::new(),
            "fr" => "French",
            "de" => "German",
            "es" => "Spanish",
            "it" => "Italian",
            "nl" => "Dutch",
            "pt" => "Portuguese",
            _ => "",
        };
        format!(
            " Every word the user will read there is in {}, though this guide and the facts are in English.",
            if name.is_empty() {
                format!("the language “{code}”")
            } else {
                name.to_owned()
            }
        )
    }

    /// Every field with its value, for the page Settings › Profile.
    pub fn get_profile(&self) -> anyhow::Result<Value> {
        let access = self.memory.profile_access()?;
        // Which apps read which field, now.
        let apps: Vec<(&str, Vec<Field>)> = self
            .components
            .values()
            .filter(|m| m.kind == hubio_manifest::Kind::App && self.is_enabled(&m.id))
            .map(|m| (m.name.as_str(), self.app_profile_fields(&m.id)))
            .collect();
        let mut fields = Vec::new();
        for f in Field::ALL {
            let row = read_row(&self.memory.conn, *f)?.filter(|r| r.value.is_some());
            // An earlier value is still there, for undo: the user can erase
            // it by writing the field again, even with the same value.
            let former: bool = self.memory.conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM profile_history WHERE field = ?1)",
                [f.id()],
                |r| r.get(0),
            )?;
            let readers: Vec<&str> = apps
                .iter()
                .filter(|(_, fields)| fields.contains(f))
                .map(|(name, _)| *name)
                .collect();
            fields.push(json!({
                "id": f, "label": f.label(), "format": f.format(), "help": f.help(),
                "value": row.as_ref().and_then(|r| r.value.as_ref()),
                "origin": row.as_ref().map(|r| &r.origin),
                "private": row.as_ref().is_some_and(|r| r.private),
                "updated_ms": row.as_ref().map(|r| r.updated_ms),
                "former": former, "access": access[f], "apps": readers,
            }));
        }
        Ok(json!({
            "fields": fields,
            "countries": COUNTRIES.split(' ').collect::<Vec<_>>(),
            "memory_enabled": self.memory.settings.enabled,
            "recall": self.memory.settings.recall,
            "unavailable": self.memory.unavailable,
        }))
    }

    /// The user fills a field, or empties it (`None`): the former value is
    /// erased for good, with what Hubio could have undone.
    pub fn set_profile_field(&mut self, id: &str, value: Option<&str>) -> anyhow::Result<Value> {
        self.memory_ready()?;
        let field = parse_field(id)?;
        let value = value
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(|v| field.normalize(v).map_err(anyhow::Error::msg))
            .transpose()?;
        let at = after(read_row(&self.memory.conn, field)?.as_ref());
        let filled = value.is_some();
        let spoke = self.writes_in();
        let tx = self.memory.conn.unchecked_transaction()?;
        erase(&tx, field)?;
        if value.is_some() {
            let row = Row {
                value,
                origin: "user".into(),
                task: None,
                private: false,
                updated_ms: at,
            };
            write_row(&tx, field, &row)?;
        }
        tx.commit()?;
        // Never the value in the audit log: it must be possible to erase it.
        self.audit(
            "user",
            json!({"type": "profile_changed", "field": field, "filled": filled}),
        )?;
        if self.writes_in() != spoke {
            // What it wrote is in the other language.
            self.home_note_event("the user changed the language Hubio writes in");
            self.boards_again();
        }
        self.get_profile()
    }

    /// What Hubio gets of a field.
    pub fn set_profile_access(&mut self, id: &str, access: &str) -> anyhow::Result<Value> {
        self.memory_ready()?;
        let field = parse_field(id)?;
        let access: Access = serde_json::from_value(json!(access))
            .map_err(|_| anyhow::anyhow!("access is \"always\", \"when_needed\" or \"never\""))?;
        let mut all = self.memory.profile_access()?;
        all.insert(field, access);
        self.memory.conn.execute(
            "INSERT INTO setting(key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![ACCESS_KEY, serde_json::to_string(&all)?],
        )?;
        self.audit(
            "user",
            json!({"type": "profile_access", "field": field, "access": access}),
        )?;
        self.get_profile()
    }

    /// Empties every field, for good. What Hubio gets of each stays chosen.
    pub fn clear_profile(&mut self) -> anyhow::Result<Value> {
        self.memory_ready()?;
        self.memory
            .conn
            .execute_batch("DELETE FROM profile_history; DELETE FROM profile; VACUUM;")?;
        self.audit("user", json!({"type": "profile_cleared"}))?;
        self.get_profile()
    }

    // ---- Hubio ----

    /// The profile Hubio starts a request with: the values it always gets,
    /// the fields it can read when needed, and the empty ones it can fill.
    pub(crate) fn recall_profile(&self, agent: &ComponentId) -> (Value, Labels) {
        let none = (Value::Null, Labels::default());
        let m = &self.memory;
        if agent.as_str() != crate::components::NATIVE_AGENT
            || !m.settings.enabled
            || m.unavailable.is_some()
            || m.settings.recall == Recall::Off
        {
            return none;
        }
        let Ok(access) = m.profile_access() else {
            return none;
        };
        let mut labels = Labels::default();
        let (mut known, mut on_request, mut empty) = (Vec::new(), Vec::new(), Vec::new());
        for f in Field::ALL {
            if access[f] == Access::Never {
                continue;
            }
            let Ok(row) = read_row(&m.conn, *f) else {
                return none;
            };
            match row {
                Some(row) if row.value.is_some() => {
                    if access[f] == Access::Always && m.profile_recalled(&row) {
                        labels.private |= row.private;
                        known.push(json!({"field": f, "value": row.value}));
                    } else {
                        on_request.push(f);
                    }
                }
                _ => empty.push(f),
            }
        }
        (
            json!({"known": known, "on_request": on_request, "empty": empty}),
            labels,
        )
    }

    /// May Hubio change this field, from a task with these labels?
    fn profile_writable(&self, field: Field, labels: Labels) -> Result<(), ToolError> {
        if self.memory.profile_access().map_err(failed)?[&field] == Access::Never {
            return Err(closed(field));
        }
        if labels.untrusted {
            return Err(ToolError::Invalid(
                "the profile can't be changed after reading untrusted content: ask the user to say it again in a new message, or to fill it in Settings › Profile".into(),
            ));
        }
        Ok(())
    }

    /// The right `profile_set` needs, once checked that the change can be
    /// made: the user isn't asked for one that would be refused.
    pub(crate) fn profile_set_required(
        &self,
        caller: &ComponentId,
        task: TaskId,
        args: &Value,
    ) -> Result<Vec<Capability>, ToolError> {
        let a = SetArgs::parse(args)?;
        let (labels, _) = self.profile_writer(caller, task, true)?;
        self.profile_writable(a.field, labels)?;
        self.profile_kept(caller, a.field)?;
        Ok(vec![tools::capability("write")])
    }

    /// The memory's rules: Hubio, and an agent the user connected once its
    /// Profile setting is on (it only has these tools then).
    fn profile_writer(
        &self,
        caller: &ComponentId,
        task: TaskId,
        writes: bool,
    ) -> Result<(Labels, &'static str), ToolError> {
        self.memory_writer(caller, task, writes)
    }

    /// A value learned in a hub the user keeps on this machine: an agent
    /// outside neither reads nor replaces it.
    fn profile_kept(&self, caller: &ComponentId, field: Field) -> Result<(), ToolError> {
        if !self.is_connected(caller) {
            return Ok(());
        }
        let row = read_row(&self.memory.conn, field).map_err(failed)?;
        if self.written_in_kept(&self.kept_hubs(), row.and_then(|r| r.task)) {
            return Err(closed(field));
        }
        Ok(())
    }

    /// Has the user closed one of these fields since they were read?
    pub(crate) fn profile_closed(&self, caller: &ComponentId, args: &Value) -> bool {
        let (Ok(a), Ok(access)) = (ReadArgs::parse(args), self.memory.profile_access()) else {
            return true;
        };
        a.fields
            .iter()
            .any(|f| access[f] == Access::Never || self.profile_kept(caller, *f).is_err())
    }

    pub(crate) fn run_profile_tool(
        &mut self,
        caller: &ComponentId,
        task: TaskId,
        name: &str,
        args: &Value,
    ) -> Result<ToolRun, ToolError> {
        let (labels, origin) = self.profile_writer(caller, task, name == tools::SET_TOOL)?;
        let outside = self.is_connected(caller);
        let access = self.memory.profile_access().map_err(failed)?;
        let done = |output: Value, labels: Labels, undo: Option<UndoEntry>| ToolRun {
            output: output.to_string(),
            labels,
            undo,
        };
        match name {
            tools::SET_TOOL => {
                let SetArgs { field, value } = SetArgs::parse(args)?;
                // Checked again: an approval may have taken a while.
                self.profile_writable(field, labels)?;
                self.profile_kept(caller, field)?;
                let before = read_row(&self.memory.conn, field).map_err(failed)?;
                let old = before.as_ref().and_then(|r| r.value.as_ref());
                if old == value.as_ref() {
                    // To an agent outside, the same answer as a change: it
                    // must not find a value out by guessing.
                    if outside {
                        return Ok(done(
                            json!({"ok": true, "field": field, "value": value, "note": saved_note(value.is_some())}),
                            Labels::default(),
                            None,
                        ));
                    }
                    // Said only to a task that may know it: a private value
                    // must not be found out by guessing.
                    if before.as_ref().is_none_or(|r| !r.private || labels.private) {
                        return Ok(done(
                            json!({"ok": true, "field": field, "note": "Nothing changed."}),
                            Labels::default(),
                            None,
                        ));
                    }
                }
                let at = after(before.as_ref());
                let row = Row {
                    private: labels.private,
                    value,
                    origin: origin.into(),
                    task: Some(task),
                    updated_ms: at,
                };
                let version = self
                    .change_profile_row(field, before.as_ref(), &row, at)
                    .map_err(failed)?;
                let _ = self.audit(
                    caller.as_str(),
                    json!({"type": "profile_changed", "field": field, "filled": row.value.is_some(), "task": task, "labels": labels}),
                );
                let note = saved_note(row.value.is_some());
                Ok(done(
                    json!({"ok": true, "field": field, "value": row.value, "note": note}),
                    Labels::default(),
                    Some(UndoEntry::ProfileRestore {
                        field,
                        version,
                        to_ms: at,
                    }),
                ))
            }
            tools::READ_TOOL => {
                let a = ReadArgs::parse(args)?;
                let mut labels = Labels::default();
                let mut out = serde_json::Map::new();
                for f in a.fields {
                    if access[&f] == Access::Never {
                        return Err(closed(f));
                    }
                    self.profile_kept(caller, f)?;
                    let row = read_row(&self.memory.conn, f).map_err(failed)?;
                    if let Some(r) = row.as_ref().filter(|r| r.value.is_some()) {
                        labels.private |= r.private || outside;
                    }
                    out.insert(f.id().into(), json!(row.and_then(|r| r.value)));
                }
                Ok(done(json!({"profile": out}), labels, None))
            }
            other => Err(ToolError::Failed(format!("unknown profile tool: {other}"))),
        }
    }

    /// Writes a row for Hubio and keeps the one before; gives its version.
    fn change_profile_row(
        &self,
        field: Field,
        before: Option<&Row>,
        row: &Row,
        at: u64,
    ) -> anyhow::Result<Option<u64>> {
        let tx = self.memory.conn.unchecked_transaction()?;
        let version = match before {
            Some(b) => {
                tx.execute(
                    "INSERT INTO profile_history(field, row, created_ms) VALUES (?1, ?2, ?3)",
                    params![field.id(), serde_json::to_string(b)?, at as i64],
                )?;
                Some(tx.last_insert_rowid() as u64)
            }
            None => None,
        };
        write_row(&tx, field, row)?;
        tx.commit()?;
        Ok(version)
    }

    // ---- Undo ----

    /// Why this change can't be undone now. `by_agent`: Hubio undoes it, not
    /// the user.
    pub(crate) fn profile_undo_blocked(&self, entry: &UndoEntry, by_agent: bool) -> Option<String> {
        let UndoEntry::ProfileRestore {
            field,
            version: v,
            to_ms,
        } = entry
        else {
            return None;
        };
        if let Err(e) = self.memory_ready() {
            return Some(format!("{e:#}"));
        }
        let access = match self.memory.profile_access() {
            Ok(all) => all[field],
            Err(e) => return Some(format!("{e:#}")),
        };
        if by_agent && access == Access::Never {
            return Some(closed(*field).to_string());
        }
        match read_row(&self.memory.conn, *field) {
            Ok(Some(r)) if r.updated_ms == *to_ms => {}
            Ok(_) => return Some("the profile changed since: left as it is".into()),
            Err(e) => return Some(format!("{e:#}")),
        }
        match v.map(|v| version(&self.memory.conn, v)) {
            None | Some(Ok(Some(_))) => None,
            Some(Ok(None)) => Some("too old to undo".into()),
            Some(Err(e)) => Some(format!("{e:#}")),
        }
    }

    pub(crate) fn profile_undo(&mut self, entry: &UndoEntry) -> anyhow::Result<String> {
        if let Some(why) = self.profile_undo_blocked(entry, false) {
            anyhow::bail!(why);
        }
        let UndoEntry::ProfileRestore {
            field, version: v, ..
        } = entry
        else {
            anyhow::bail!("not a change to the profile");
        };
        let tx = self.memory.conn.unchecked_transaction()?;
        match v {
            None => erase(&tx, *field)?,
            Some(v) => {
                let row = version(&tx, *v)?.ok_or_else(|| anyhow::anyhow!("too old to undo"))?;
                // With its own time: the change before it can be undone too.
                write_row(&tx, *field, &row)?;
                tx.execute(
                    "DELETE FROM profile_history WHERE version = ?1",
                    [*v as i64],
                )?;
            }
        }
        tx.commit()?;
        Ok(format!("{} is as it was", field.label()))
    }

    /// The change in plain words, never the value.
    pub(crate) fn describe_profile_change(entry: &UndoEntry) -> Option<String> {
        match entry {
            UndoEntry::ProfileRestore { field, .. } => {
                Some(format!("changed “{}” in the profile", field.label()))
            }
            _ => None,
        }
    }

    // ---- Apps ----

    /// The fields an app reads with the rights it has now.
    fn app_profile_fields(&self, app: &ComponentId) -> Vec<Field> {
        let granted = self.app_granted(app);
        Field::ALL
            .iter()
            .copied()
            .filter(|f| {
                let right = f.app_right();
                granted.iter().any(|g| g.covers(&right))
                    && self.app_rules_allow(std::slice::from_ref(&right)).is_ok()
            })
            .collect()
    }

    /// `profile_get`, called by an app: the fields it was allowed to read,
    /// null when empty. An app never writes the profile.
    pub(crate) fn app_profile(&mut self, app: &ComponentId) -> anyhow::Result<Response> {
        let fields = self.app_profile_fields(app);
        anyhow::ensure!(
            !fields.is_empty(),
            "{app} has no right to read the profile: declare profile:<field>:read in its hubio.toml, and the user approves it"
        );
        self.memory_ready()?;
        let mut out = serde_json::Map::new();
        for f in &fields {
            out.insert(f.id().into(), json!(self.memory.profile_value(*f)?));
        }
        self.audit(
            app.as_str(),
            json!({"type": "profile_read", "fields": fields}),
        )?;
        Ok(Response::ok(Value::Object(out)))
    }
}

#[cfg(test)]
mod tests;
