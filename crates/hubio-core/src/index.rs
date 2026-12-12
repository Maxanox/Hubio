//! L'index de recherche du cœur : le texte des conversations (demandes de
//! l'utilisateur, réponses des agents), cherchable en plein texte (SQLite
//! FTS5) depuis Super+K (`search`). Voir docs/stockage.md, décision 36.
//!
//! - **Une vue, pas une source** : le journal des tâches reste la source de
//!   vérité. L'index garde le numéro du dernier événement lu ; au
//!   démarrage, il lit ce qui manque, et un index perdu se reconstruit
//!   tout seul (tant que les blocs du journal sont là).
//! - **Où** : `<state>/index.db`, lisible du seul compte du cœur (le dossier
//!   d'état est en 0700). Sans `--state`, en mémoire.
//! - **Conservation** : comme les blocs du journal (Settings › Privacy,
//!   « Keep conversations ») ; ce qui est plus vieux s'efface de l'index en
//!   même temps que des blocs.
//! - **Qui** : l'utilisateur seul (audience `User`). Aucun agent ne cherche
//!   dans les conversations des autres.

use std::path::Path;
use std::time::Duration;

use rusqlite::Connection;
use serde_json::{Value, json};

use crate::core::{Core, now_ms};
use crate::journal::TaskEvent;
use crate::protocol::TaskId;

/// La version du schéma : une autre version reconstruit l'index.
const VERSION: i64 = 1;
/// Ce que l'index garde d'un texte : 16 Kio (une longue réponse reste
/// trouvable par son début).
const MAX_TEXT: usize = 16 * 1024;
/// Au plus 20 résultats.
pub const MAX_HITS: usize = 20;

/// Les événements dont le texte est indexé, et le champ qui le porte.
fn text_field(kind: &str) -> Option<&'static str> {
    match kind {
        // La demande (de l'utilisateur, ou de Hubio à un thread).
        "task_created" => Some("description"),
        // La réponse de l'agent.
        "task_completed" => Some("summary"),
        _ => None,
    }
}

#[derive(Default)]
pub struct SearchIndex {
    conn: Option<Connection>,
}

impl std::fmt::Debug for SearchIndex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SearchIndex")
            .field("open", &self.conn.is_some())
            .finish()
    }
}

fn prepare(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY NOT NULL, value INTEGER NOT NULL);",
    )?;
    let version: i64 = conn
        .query_row("SELECT value FROM meta WHERE key = 'version'", [], |r| {
            r.get(0)
        })
        .unwrap_or(0);
    if version != VERSION {
        conn.execute_batch(&format!(
            "DROP TABLE IF EXISTS search;
             DELETE FROM meta;
             INSERT INTO meta (key, value) VALUES ('version', {VERSION}), ('seq', 0);"
        ))?;
    }
    conn.execute_batch(
        "CREATE VIRTUAL TABLE IF NOT EXISTS search USING fts5(
             text, kind UNINDEXED, task UNINDEXED, ts UNINDEXED,
             tokenize = 'unicode61 remove_diacritics 2'
         );",
    )?;
    Ok(())
}

impl SearchIndex {
    fn conn(&mut self) -> anyhow::Result<&Connection> {
        if self.conn.is_none() {
            let conn = Connection::open_in_memory()?;
            prepare(&conn)?;
            self.conn = Some(conn);
        }
        Ok(self.conn.as_ref().expect("ouverte"))
    }

    fn open(&mut self, path: &Path) -> anyhow::Result<()> {
        let conn = Connection::open(path)?;
        if let Err(e) = prepare(&conn) {
            // Un index abîmé se refait : ce n'est qu'une vue du journal.
            eprintln!("hubiod: {} unusable ({e}), rebuilt", path.display());
            drop(conn);
            for ext in ["", "-wal", "-shm"] {
                let _ = std::fs::remove_file(format!("{}{ext}", path.display()));
            }
            let conn = Connection::open(path)?;
            prepare(&conn)?;
            self.conn = Some(conn);
            return Ok(());
        }
        self.conn = Some(conn);
        Ok(())
    }

    fn last_seq(&mut self) -> anyhow::Result<u64> {
        Ok(self
            .conn()?
            .query_row("SELECT value FROM meta WHERE key = 'seq'", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap_or(0) as u64)
    }

    fn add(&mut self, event: &TaskEvent, text: &str) -> anyhow::Result<()> {
        let mut end = text.len().min(MAX_TEXT);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO search (text, kind, task, ts) VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![
                &text[..end],
                event.kind,
                event.task as i64,
                event.ts_ms as i64
            ],
        )?;
        Ok(())
    }

    fn set_seq(&mut self, seq: u64) -> anyhow::Result<()> {
        self.conn()?.execute(
            "UPDATE meta SET value = ?1 WHERE key = 'seq' AND value < ?1",
            [seq as i64],
        )?;
        Ok(())
    }

    /// Efface ce qui est plus vieux que `retention`.
    pub(crate) fn purge(&mut self, retention: Duration) -> anyhow::Result<usize> {
        let Some(cutoff) = (now_ms() as u128).checked_sub(retention.as_millis()) else {
            return Ok(0);
        };
        Ok(self
            .conn()?
            .execute("DELETE FROM search WHERE ts < ?1", [cutoff as i64])?)
    }

    /// Les textes qui contiennent tous les mots de `query` (préfixes) :
    /// `(tâche, sorte, extrait, heure)`, les plus pertinents d'abord.
    fn find(
        &mut self,
        query: &str,
        limit: usize,
    ) -> anyhow::Result<Vec<(TaskId, String, String, u64)>> {
        // Chaque mot entre guillemets (rien n'est pris pour un opérateur
        // FTS5), cherché comme préfixe.
        let terms: Vec<String> = query
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .take(12)
            .map(|w| format!("\"{w}\"*"))
            .collect();
        if terms.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT task, kind, snippet(search, 0, '', '', '…', 16), ts
             FROM search WHERE search MATCH ?1 ORDER BY rank LIMIT ?2",
        )?;
        let rows = stmt.query_map(rusqlite::params![terms.join(" "), limit as i64], |r| {
            Ok((
                r.get::<_, i64>(0)? as TaskId,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)? as u64,
            ))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

impl Core {
    /// Ouvre `<state>/index.db` et y ajoute ce que le journal a de plus
    /// (appelé par `open_state`, après le rejeu).
    pub(crate) fn load_index(&mut self, state: &Path, retention: Duration) {
        if let Err(e) = self.index.open(&state.join("index.db")) {
            eprintln!("hubiod: search index not opened ({e:#}): kept in memory");
        }
        if let Err(e) = self.catch_up_index() {
            eprintln!("hubiod: search index not brought up to date: {e:#}");
        }
        if let Err(e) = self.index.purge(retention) {
            eprintln!("hubiod: search index not purged: {e:#}");
        }
    }

    fn catch_up_index(&mut self) -> anyhow::Result<()> {
        let from = self.index.last_seq()?;
        let mut pending: Vec<&TaskEvent> = self
            .events
            .values()
            .flatten()
            .filter(|e| e.seq > from)
            .collect();
        pending.sort_by_key(|e| e.seq);
        let pending: Vec<TaskEvent> = pending.into_iter().cloned().collect();
        let n = pending.len();
        for event in &pending {
            self.index_event(event);
        }
        if n > 0 {
            eprintln!("hubiod: search index: {n} event(s) read");
        }
        Ok(())
    }

    /// Ajoute à l'index le texte d'un événement (appelé à chaque `emit`).
    /// Une erreur ne bloque rien : l'index n'est qu'une vue.
    pub(crate) fn index_event(&mut self, event: &TaskEvent) {
        let text = text_field(&event.kind)
            .and_then(|field| event.body.get(field))
            .and_then(|v| match v.get("$blob").and_then(Value::as_str) {
                Some(hash) => self.journal.get_blob(hash),
                None => v.as_str().map(str::to_owned),
            })
            .filter(|t| !t.trim().is_empty());
        let result = match text {
            Some(text) => self.index.add(event, &text),
            None => Ok(()),
        }
        .and_then(|()| self.index.set_seq(event.seq));
        if let Err(e) = result {
            eprintln!("hubiod: event {} not indexed: {e:#}", event.seq);
        }
    }

    /// `search` : les conversations où l'on trouve `query`. Un résultat par
    /// conversation (la conversation avec Hubio, ou un thread), la plus
    /// pertinente d'abord, avec un extrait.
    pub(crate) fn search(&mut self, query: &str, limit: Option<usize>) -> anyhow::Result<Value> {
        let limit = limit.unwrap_or(8).clamp(1, MAX_HITS);
        let hits = self.index.find(query, limit * 4)?;
        let mut seen = std::collections::BTreeSet::new();
        let mut out = Vec::new();
        for (task, kind, snippet, ts) in hits {
            let Ok(root) = self.thread_root(task) else {
                continue;
            };
            let Ok(t) = self.task(root) else { continue };
            // La conversation avec Hubio : ses tours n'ont pas de parent.
            let thread = t.parent.map(|_| root);
            if !seen.insert(thread) {
                continue;
            }
            let agent_name = t
                .agent
                .as_ref()
                .and_then(|a| self.components.get(a))
                .map(|m| m.name.clone());
            out.push(json!({
                "thread": thread,
                "task": task,
                "about": if thread.is_some() { Some(t.description.clone()) } else { None },
                "agent": t.agent,
                "agent_name": agent_name,
                "hub": t.hub,
                "from": if kind == "task_completed" { "agent" } else { "user" },
                "snippet": snippet,
                "ts_ms": ts,
            }));
            if out.len() == limit {
                break;
            }
        }
        Ok(json!(out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit::AuditLog;
    use crate::identity::Peer;
    use crate::policy::Policy;
    use hubio_protocol::protocol::Request;

    fn core_at(state: &Path) -> Core {
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.load_components(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../components"))
            .unwrap();
        core.open_state(state, crate::journal::DEFAULT_RETENTION)
            .unwrap();
        core
    }

    fn call(core: &mut Core, method: &str, params: Value) -> Value {
        let req: Request =
            serde_json::from_value(json!({"method": method, "params": params})).unwrap();
        let r = core.handle_as(&Peer::User, req);
        assert!(r.ok, "{:?}", r.error);
        r.result.unwrap()
    }

    #[test]
    fn conversations_are_found_and_survive_a_restart() {
        let state = tempfile::tempdir().unwrap();
        {
            let mut core = core_at(state.path());
            call(
                &mut core,
                "create_task",
                json!({"description": "Plan the trip to Kyoto in April", "budget": 10}),
            );
            call(
                &mut core,
                "create_task",
                json!({"description": "Résumé des réunions de lundi", "budget": 10}),
            );
            let hits = call(&mut core, "search", json!({"query": "kyo"}));
            assert_eq!(hits.as_array().unwrap().len(), 1, "{hits}");
            assert!(hits[0]["snippet"].as_str().unwrap().contains("Kyoto"));
        }
        // Après un redémarrage, et sans accent.
        let mut core = core_at(state.path());
        let hits = call(&mut core, "search", json!({"query": "resume reunions"}));
        assert_eq!(hits.as_array().unwrap().len(), 1, "{hits}");
        // Un index perdu se refait depuis le journal.
        drop(core);
        std::fs::remove_file(state.path().join("index.db")).unwrap();
        let mut core = core_at(state.path());
        let hits = call(&mut core, "search", json!({"query": "april"}));
        assert_eq!(hits.as_array().unwrap().len(), 1, "{hits}");
        // Les opérateurs FTS5 ne passent pas.
        let none = call(&mut core, "search", json!({"query": "\"* OR NEAR("}));
        assert_eq!(none, json!([]));
    }

    #[test]
    fn keep_conversations_is_a_setting() {
        let state = tempfile::tempdir().unwrap();
        let mut core = core_at(state.path());
        core.open_settings(state.path().join("settings.json"))
            .unwrap();
        let v = call(
            &mut core,
            "set_settings",
            json!({"history": {"keep_days": 365}}),
        );
        assert_eq!(v["history"]["keep_days"], 365);
        let saved = crate::settings::Settings::load(&state.path().join("settings.json")).unwrap();
        assert_eq!(saved.history.unwrap().keep_days, 365);
        let v = call(
            &mut core,
            "set_settings",
            json!({"history": {"keep_days": 0}}),
        );
        assert_eq!(v["history"]["keep_days"], 0);
    }

    #[test]
    fn purge_drops_old_entries() {
        let mut index = SearchIndex::default();
        let event = |seq, ts_ms| TaskEvent {
            seq,
            ts_ms,
            task: 1,
            kind: "task_created".into(),
            op: None,
            body: json!({}),
        };
        index.add(&event(1, 1_000), "ancient words").unwrap();
        index.add(&event(2, now_ms()), "fresh words").unwrap();
        assert_eq!(index.find("words", 10).unwrap().len(), 2);
        assert_eq!(index.purge(Duration::MAX).unwrap(), 0);
        assert_eq!(index.purge(Duration::from_secs(3600)).unwrap(), 1);
        assert_eq!(index.find("words", 10).unwrap().len(), 1);
    }
}
