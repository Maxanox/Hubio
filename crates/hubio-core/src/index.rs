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
const VERSION: i64 = 2;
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

/// Les mots d'une recherche, pour FTS5 : chacun entre guillemets (rien n'est
/// pris pour un opérateur), cherché comme préfixe.
pub(crate) fn fts_terms(query: &str) -> Vec<String> {
    query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .take(12)
        .map(|w| format!("\"{w}\"*"))
        .collect()
}

/// Un texte à indexer.
struct Entry<'a> {
    text: &'a str,
    who: &'static str,
    task: TaskId,
    conv: TaskId,
    ts: u64,
}

/// Le meilleur texte d'une conversation.
struct Hit {
    conv: TaskId,
    task: TaskId,
    who: String,
    snippet: String,
    ts: u64,
}

#[derive(Default)]
pub struct SearchIndex {
    conn: Option<Connection>,
    /// Le catalogue de l'OS, dans la même base (`catalog.rs`).
    pub(crate) catalog: crate::catalog::CatalogState,
    /// Le contenu des fichiers, dans la même base (`content.rs`).
    pub(crate) content: crate::content::ContentState,
    /// Le fichier de la base ; rien si elle est en mémoire.
    path: Option<std::path::PathBuf>,
}

impl std::fmt::Debug for SearchIndex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SearchIndex")
            .field("open", &self.conn.is_some())
            .finish()
    }
}

fn prepare(conn: &Connection) -> rusqlite::Result<()> {
    // Ce qu'on efface s'efface vraiment du fichier (pages libres, WAL) :
    // le texte n'y est pas chiffré.
    conn.execute_batch(
        "PRAGMA secure_delete = ON;
         PRAGMA journal_mode = WAL;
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
    // `who` : user, hubio ou agent ; `conv` : la conversation (le thread,
    // ou 0 pour la conversation avec Hubio).
    conn.execute_batch(
        "CREATE VIRTUAL TABLE IF NOT EXISTS search USING fts5(
             text, who UNINDEXED, task UNINDEXED, conv UNINDEXED, ts UNINDEXED,
             tokenize = 'unicode61 remove_diacritics 2'
         );
         INSERT INTO search (search, rank) VALUES ('secure-delete', 1);",
    )?;
    crate::catalog::prepare(conn)?;
    crate::content::prepare(conn)?;
    crate::timeline::prepare(conn)?;
    // Le fil des fichiers écrit dans la même base : on attend son tour.
    conn.busy_timeout(Duration::from_secs(10))?;
    Ok(())
}

impl SearchIndex {
    pub(crate) fn conn(&mut self) -> anyhow::Result<&Connection> {
        if self.conn.is_none() {
            let conn = Connection::open_in_memory()?;
            prepare(&conn)?;
            self.conn = Some(conn);
        }
        Ok(self.conn.as_ref().expect("ouverte"))
    }

    /// Le fichier de la base, si elle n'est pas en mémoire.
    pub(crate) fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    fn open(&mut self, path: &Path) -> anyhow::Result<()> {
        self.path = None;
        // Une autre base : ce que le catalogue croyait y avoir écrit ne
        // vaut plus.
        self.catalog = Default::default();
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
            self.path = Some(path.to_path_buf());
            return Ok(());
        }
        self.conn = Some(conn);
        self.path = Some(path.to_path_buf());
        Ok(())
    }

    fn last_seq(&mut self) -> anyhow::Result<u64> {
        Ok(self
            .conn()?
            .query_row("SELECT value FROM meta WHERE key = 'seq'", [], |r| {
                r.get::<_, i64>(0)
            })? as u64)
    }

    /// Vide l'index (un journal plus ancien que l'index : il est refait).
    fn reset(&mut self) -> anyhow::Result<()> {
        self.conn()?
            .execute_batch("DELETE FROM search; UPDATE meta SET value = 0 WHERE key = 'seq';")?;
        Ok(())
    }

    /// Ajoute un texte et avance le numéro lu, ensemble.
    fn add(&mut self, entry: Option<Entry<'_>>, seq: u64) -> anyhow::Result<()> {
        let conn = self.conn()?;
        let tx = conn.unchecked_transaction()?;
        if let Some(e) = entry {
            let mut end = e.text.len().min(MAX_TEXT);
            while !e.text.is_char_boundary(end) {
                end -= 1;
            }
            tx.execute(
                "INSERT INTO search (text, who, task, conv, ts) VALUES (?1, ?2, ?3, ?4, ?5)",
                rusqlite::params![
                    &e.text[..end],
                    e.who,
                    e.task as i64,
                    e.conv as i64,
                    e.ts as i64
                ],
            )?;
        }
        tx.execute(
            "UPDATE meta SET value = ?1 WHERE key = 'seq' AND value < ?1",
            [seq as i64],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Efface ce qui est plus vieux que `retention`.
    pub(crate) fn purge(&mut self, retention: Duration) -> anyhow::Result<usize> {
        let Some(cutoff) = (now_ms() as u128).checked_sub(retention.as_millis()) else {
            return Ok(0);
        };
        let conn = self.conn()?;
        let n = conn.execute("DELETE FROM search WHERE ts < ?1", [cutoff as i64])?;
        if n > 0 {
            // Le texte effacé ne reste ni dans l'index FTS5, ni dans le WAL.
            conn.execute_batch(
                "INSERT INTO search (search) VALUES ('optimize');
                 PRAGMA wal_checkpoint(TRUNCATE);",
            )?;
        }
        Ok(n)
    }

    /// Les conversations dont un texte contient tous les mots de `query`
    /// (préfixes) : le meilleur texte de chacune, `(conversation, tâche,
    /// qui, extrait, heure)`, les plus pertinentes d'abord.
    fn find(&mut self, query: &str, limit: usize) -> anyhow::Result<Vec<Hit>> {
        let terms = fts_terms(query);
        if terms.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.conn()?;
        let matched = terms.join(" ");
        // Le meilleur texte de chaque conversation (snippet() ne va pas avec
        // une fonction de fenêtre : deux temps).
        let best: Vec<i64> = conn
            .prepare(
                "SELECT id FROM (
                     SELECT rowid AS id, rank AS r,
                            row_number() OVER (PARTITION BY conv ORDER BY rank) AS n
                     FROM search WHERE search MATCH ?1
                 ) WHERE n = 1 ORDER BY r LIMIT ?2",
            )?
            .query_map(rusqlite::params![matched, limit as i64], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        let mut stmt = conn.prepare(
            "SELECT conv, task, who, snippet(search, 0, '', '', '…', 16), ts
             FROM search WHERE search MATCH ?1 AND rowid = ?2",
        )?;
        let mut hits = Vec::with_capacity(best.len());
        for id in best {
            hits.push(stmt.query_row(rusqlite::params![matched, id], |r| {
                Ok(Hit {
                    conv: r.get::<_, i64>(0)? as TaskId,
                    task: r.get::<_, i64>(1)? as TaskId,
                    who: r.get(2)?,
                    snippet: r.get(3)?,
                    ts: r.get::<_, i64>(4)? as u64,
                })
            })?);
        }
        Ok(hits)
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
        // Le catalogue aussi : un thread trop vieux n'y garde pas son titre.
        self.refresh_catalog_now();
        // La ligne de temps : rattrapée sur le journal d'audit, et sans les
        // ouvertures trop vieilles.
        if let Err(e) = self
            .refresh_timeline()
            .and_then(|()| self.purge_moments(retention))
        {
            eprintln!("hubiod: timeline not brought up to date: {e:#}");
        }
    }

    fn catch_up_index(&mut self) -> anyhow::Result<()> {
        let mut from = self.index.last_seq()?;
        // Un index plus avancé que le journal (journal remplacé ou perdu) :
        // il ne correspond plus, on le refait.
        if from > self.seq {
            self.index.reset()?;
            from = 0;
        }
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

    /// Ajoute à l'index le texte d'un événement (appelé à chaque `emit`,
    /// après `apply`). Une erreur ne bloque rien : l'index n'est qu'une vue.
    pub(crate) fn index_event(&mut self, event: &TaskEvent) {
        let text = text_field(&event.kind)
            // Un réveil par un thread est un message du système, qui
            // recopie la réponse du thread : déjà indexée.
            .filter(|_| event.body.get("wake").is_none_or(Value::is_null))
            // Un passage de Hubio sur le Home (`purpose`), ni la demande du
            // cœur ni son compte rendu ne sont une conversation.
            .filter(|_| {
                event.kind != "task_completed"
                    || self.task(event.task).is_ok_and(|t| t.purpose.is_none())
            })
            .filter(|_| event.body.get("purpose").is_none_or(Value::is_null))
            .and_then(|field| event.body.get(field))
            .and_then(|v| match v.get("$blob").and_then(Value::as_str) {
                Some(hash) => self.journal.get_blob(hash),
                None => v.as_str().map(str::to_owned),
            })
            .filter(|t| !t.trim().is_empty());
        let who = if event.kind == "task_completed" {
            "agent"
        } else {
            match event.body.get("written_by").and_then(Value::as_str) {
                Some("user") => "user",
                Some(_) => "hubio",
                // Une tâche confiée par Hubio (elle a un parent), ou une
                // demande de l'utilisateur.
                None if event.body.get("parent").is_some_and(|p| !p.is_null()) => "hubio",
                // A message Hubio sent from another hub.
                None if event.body.get("message").is_some_and(|m| !m.is_null()) => "hubio",
                None => "user",
            }
        };
        // La conversation : le thread (sa racine) ; 0, celle avec Hubio.
        let conv = self
            .thread_root(event.task)
            .ok()
            .filter(|root| self.task(*root).is_ok_and(|t| t.parent.is_some()))
            .unwrap_or(0);
        let entry = text.as_deref().map(|text| Entry {
            text,
            who,
            task: event.task,
            conv,
            ts: event.ts_ms,
        });
        if let Err(e) = self.index.add(entry, event.seq) {
            eprintln!("hubiod: event {} not indexed: {e:#}", event.seq);
        }
    }

    /// `search` : les conversations où l'on trouve `query`. Une entrée par
    /// conversation (la conversation avec Hubio, ou un thread), la plus
    /// pertinente d'abord, avec un extrait.
    pub(crate) fn search(&mut self, query: &str, limit: Option<usize>) -> anyhow::Result<Value> {
        let limit = limit.unwrap_or(8).clamp(1, MAX_HITS);
        let hits = self.index.find(query, limit)?;
        let mut out = Vec::new();
        for h in hits {
            let thread = (h.conv != 0).then_some(h.conv);
            let t = match thread {
                Some(root) => match self.task(root) {
                    Ok(t) => Some(t),
                    Err(_) => continue,
                },
                None => None,
            };
            let agent = t.and_then(|t| t.agent.clone());
            let agent_name = agent
                .as_ref()
                .and_then(|a| self.components.get(a))
                .map(|m| m.name.clone());
            out.push(json!({
                "thread": thread,
                "task": h.task,
                "about": t.map(|t| t.description.clone()),
                "agent": agent,
                "agent_name": agent_name,
                "hub": t.and_then(|t| t.hub.clone()),
                "from": h.who,
                "snippet": h.snippet,
                "ts_ms": h.ts,
            }));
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
    fn one_hit_per_conversation_and_purged_text_leaves_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("index.db");
        let mut index = SearchIndex::default();
        index.open(&path).unwrap();
        let mut seq = 0;
        for i in 0..40 {
            seq += 1;
            let text = format!("kyoto turn {i}");
            let e = Entry {
                text: &text,
                who: "user",
                task: i,
                conv: 0,
                ts: 1_000,
            };
            index.add(Some(e), seq).unwrap();
        }
        let e = Entry {
            text: "kyoto in a thread",
            who: "agent",
            task: 99,
            conv: 99,
            ts: now_ms(),
        };
        index.add(Some(e), seq + 1).unwrap();
        let hits = index.find("kyoto", 8).unwrap();
        assert_eq!(hits.len(), 2);
        assert!(hits.iter().any(|h| h.conv == 99));
        // Purgé : plus rien dans le fichier ni dans le WAL.
        assert_eq!(index.purge(Duration::from_secs(3600)).unwrap(), 40);
        drop(index);
        let mut raw = std::fs::read(&path).unwrap();
        raw.extend(std::fs::read(dir.path().join("index.db-wal")).unwrap_or_default());
        let needle = b"turn 1";
        assert!(!raw.windows(needle.len()).any(|w| w == needle));
    }

    #[test]
    fn purge_drops_old_entries() {
        let mut index = SearchIndex::default();
        let entry = |text, ts| Entry {
            text,
            who: "user",
            task: 1,
            conv: 0,
            ts,
        };
        index.add(Some(entry("ancient words", 1_000)), 1).unwrap();
        index.add(Some(entry("fresh words", now_ms())), 2).unwrap();
        // Une seule conversation : un seul résultat.
        assert_eq!(index.find("words", 10).unwrap().len(), 1);
        assert_eq!(index.purge(Duration::MAX).unwrap(), 0);
        assert_eq!(index.purge(Duration::from_secs(3600)).unwrap(), 1);
        assert_eq!(index.find("ancient", 10).unwrap().len(), 0);
        assert_eq!(index.find("fresh", 10).unwrap().len(), 1);
    }
}
