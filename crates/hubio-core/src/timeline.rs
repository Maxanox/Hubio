//! La ligne de temps de l'OS : **ce qui s'est passé, et quand**. Le journal
//! d'audit (chaque demande, décision et action) et ce que l'utilisateur a
//! ouvert, dans une table `moment` de `<state>/index.db`, cherchable par le
//! texte (FTS5), par date, par genre, par acteur, par thread et par hub.
//! Voir docs/catalogue.md, décision 40.
//!
//! - **Le journal d'audit reste la source** : `audit.jsonl`, chaîné, n'est
//!   pas touché. La table en est une vue, rattrapée par numéro d'entrée
//!   avant chaque question, et refaite si le journal a été remplacé.
//! - **Les ouvertures** (une app, un hub) n'ont pas d'autre trace : notées
//!   ici à chaque `note_use`, et effacées passé la durée de conservation
//!   des conversations (Settings › Privacy).
//! - **Qui** : l'utilisateur (`os_timeline`, tout, avec le texte). Hubio a
//!   un outil du même nom qui ne rend que des faits sans texte libre (quand,
//!   quoi, qui, quel thread, quel hub, quelle chose par son identifiant
//!   opaque) : un chemin ou une raison écrits par un agent n'entrent pas
//!   dans sa tâche. Les agents des threads n'y ont pas accès.

use std::time::Duration;

use hubio_protocol::protocol::UseKind;
use rusqlite::Connection;
use serde_json::{Value, json};

use crate::audit::Entry;
use crate::catalog::handle_of;
use crate::core::{Core, now_ms};
use crate::index::fts_terms;

/// Au plus 200 moments par réponse.
pub const MAX_MOMENTS: usize = 200;
/// Ce qu'on garde du texte d'une entrée, et de chacune de ses valeurs.
const MAX_TEXT: usize = 1200;
const MAX_VALUE: usize = 200;
/// La version du schéma.
const VERSION: &str = "1";
/// Ce qui n'est pas indexé : le texte des conversations et ce qu'un agent
/// rédige. Il a sa durée de conservation (Settings › Privacy), que cette
/// table ne suit pas. L'audit, lui, les range en blocs (`Core::audit`).
const PROSE: [&str; 9] = [
    "description",
    "summary",
    "reason",
    "detail",
    "text",
    "content",
    "question",
    "answer",
    "why",
];

/// Les tables de la ligne de temps (appelé par `index::prepare`).
pub(crate) fn prepare(conn: &Connection) -> rusqlite::Result<()> {
    // Sa propre version (la table `meta` de l'index est vidée quand l'index
    // des conversations change de version) : une autre refait la table.
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS moment_meta (key TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL);",
    )?;
    let version: String = conn
        .query_row(
            "SELECT value FROM moment_meta WHERE key = 'version'",
            [],
            |r| r.get(0),
        )
        .unwrap_or_default();
    if version != VERSION {
        conn.execute_batch(&format!(
            "DROP TABLE IF EXISTS moment_text;
             DROP TABLE IF EXISTS moment;
             DELETE FROM moment_meta;
             INSERT INTO moment_meta (key, value) VALUES ('version', '{VERSION}');"
        ))?;
    }
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS moment (
             id INTEGER PRIMARY KEY,
             ts INTEGER NOT NULL,
             seq INTEGER,
             request INTEGER,
             type TEXT NOT NULL,
             actor TEXT NOT NULL,
             task INTEGER,
             hub TEXT,
             tool TEXT,
             decision TEXT,
             target TEXT
         );
         CREATE INDEX IF NOT EXISTS moment_ts ON moment (ts);
         CREATE INDEX IF NOT EXISTS moment_seq ON moment (seq);
         CREATE INDEX IF NOT EXISTS moment_request ON moment (request);
         CREATE VIRTUAL TABLE IF NOT EXISTS moment_text USING fts5(
             text,
             tokenize = 'unicode61 remove_diacritics 2'
         );
         INSERT INTO moment_text (moment_text, rank) VALUES ('secure-delete', 1);",
    )
}

/// Ce qu'une question à la ligne de temps filtre.
#[derive(Debug, Default, Clone)]
pub struct TimelineQuery {
    /// Des mots (préfixes) dans le texte des entrées. L'utilisateur seul.
    pub query: String,
    pub from_ms: Option<u64>,
    pub to_ms: Option<u64>,
    /// Les genres voulus (`tool_called`, `opened`…). Vide : tous.
    pub types: Vec<String>,
    pub actor: Option<String>,
    /// Une tâche, ou un thread (toutes ses tâches).
    pub tasks: Vec<u64>,
    pub hub: Option<String>,
    /// Ce qui touche ce chemin (`~/…`).
    pub target: Option<String>,
    pub limit: Option<usize>,
}

/// Les valeurs simples d'un événement, à plat, pour la recherche par le
/// texte (sans les blocs chiffrés ni les empreintes).
fn flatten(v: &Value, depth: usize, out: &mut String) {
    if out.len() >= MAX_TEXT || depth > 4 {
        return;
    }
    match v {
        Value::String(s) => {
            let mut end = s.len().min(MAX_VALUE);
            while !s.is_char_boundary(end) {
                end -= 1;
            }
            out.push_str(&s[..end]);
            out.push(' ');
        }
        Value::Number(n) => {
            out.push_str(&n.to_string());
            out.push(' ');
        }
        Value::Array(a) => a.iter().for_each(|x| flatten(x, depth + 1, out)),
        Value::Object(o) if !o.contains_key("$blob") => o
            .iter()
            .filter(|(k, _)| !matches!(k.as_str(), "hash" | "prev") && !PROSE.contains(&k.as_str()))
            .for_each(|(_, x)| flatten(x, depth + 1, out)),
        _ => {}
    }
}

fn clip(mut s: String, max: usize) -> String {
    if s.len() > max {
        let mut end = max;
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        s.truncate(end);
    }
    s
}

/// Le chemin `~/…` qu'un événement touche, s'il en nomme un : `path`, le
/// membre d'un hub, ou la première capability de fichiers.
fn target_of(event: &Value) -> Option<String> {
    let home = |s: &str| (s == "~" || s.starts_with("~/")).then(|| s.to_owned());
    let direct = ["path", "from", "to", "note"]
        .iter()
        .filter_map(|k| event[k].as_str())
        .find_map(home);
    direct
        .or_else(|| event["member"]["target"].as_str().and_then(home))
        .or_else(|| {
            event["capabilities"]
                .as_array()
                .into_iter()
                .flatten()
                .chain(std::iter::once(&event["capability"]))
                .filter_map(Value::as_str)
                .filter_map(|c| c.strip_prefix("fs:"))
                .filter_map(|c| c.rsplit_once(':'))
                .find_map(|(scope, _)| home(scope))
        })
}

fn text_of(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Null => None,
        other => Some(other.to_string().trim_matches('"').to_owned()),
    }
}

/// `2026-12-12T15:04:05Z`.
pub(crate) fn iso(ts_ms: u64) -> String {
    let secs = ts_ms / 1000;
    let (days, rem) = (secs / 86_400, secs % 86_400);
    // Jours depuis 1970 vers une date civile (Howard Hinnant).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

fn insert(conn: &Connection, e: &Entry) -> rusqlite::Result<()> {
    use rusqlite::OptionalExtension;
    let event = &e.event;
    // L'acteur et le genre d'abord : ils se cherchent aussi.
    let mut text = format!(
        "{} {} ",
        e.actor,
        event["type"].as_str().unwrap_or_default()
    );
    flatten(event, 0, &mut text);
    let request = event["request"].as_u64().map(|r| r as i64);
    let mut task = event["task"]
        .as_u64()
        .or_else(|| event["thread"].as_u64())
        .map(|t| t as i64);
    let mut tool = event["tool"].as_str().map(str::to_owned);
    let mut target = target_of(event);
    // Une décision ne nomme que sa demande : la tâche, l'outil et la cible
    // sont ceux de l'appel qui l'a faite.
    if let (Some(request), None) = (request, task)
        && let Some((t, tl, tg)) = conn
            .query_row(
                "SELECT task, tool, target FROM moment
                 WHERE request = ?1 AND task IS NOT NULL ORDER BY id DESC LIMIT 1",
                [request],
                |r| {
                    Ok((
                        r.get::<_, Option<i64>>(0)?,
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, Option<String>>(2)?,
                    ))
                },
            )
            .optional()?
    {
        task = t;
        tool = tool.or(tl);
        target = target.or(tg);
    }
    conn.execute(
        "INSERT INTO moment (ts, seq, request, type, actor, task, hub, tool, decision, target)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        rusqlite::params![
            e.ts_ms as i64,
            e.seq as i64,
            request,
            event["type"].as_str().unwrap_or("event"),
            e.actor,
            task,
            event["hub"].as_str(),
            tool,
            text_of(&event["decision"]),
            target,
        ],
    )?;
    conn.execute(
        "INSERT INTO moment_text (rowid, text) VALUES (?1, ?2)",
        rusqlite::params![conn.last_insert_rowid(), clip(text, MAX_TEXT)],
    )?;
    Ok(())
}

impl Core {
    /// Les tâches du thread de `task` (sa tâche de départ et ses suites).
    pub(crate) fn thread_ids(&self, task: u64) -> Vec<u64> {
        let root = self.thread_root(task).unwrap_or(task);
        let mut ids: Vec<u64> = self.thread_turns(root).iter().map(|t| t.id).collect();
        if ids.is_empty() {
            ids.push(task);
        }
        ids
    }

    /// Ajoute à la table ce que le journal d'audit a de plus. Un journal
    /// plus court que la table (remplacé, ou en mémoire après un
    /// redémarrage) : ses moments sont refaits.
    pub(crate) fn refresh_timeline(&mut self) -> anyhow::Result<()> {
        let entries = self.audit.tail(usize::MAX);
        let next = entries.last().map_or(0, |e| e.seq + 1);
        let conn = self.index.conn()?;
        let known: Option<i64> = conn.query_row("SELECT max(seq) FROM moment", [], |r| r.get(0))?;
        let mut from = known.map_or(0, |s| s as u64 + 1);
        // La dernière entrée lue est-elle encore celle du journal ? Sinon
        // c'est un autre journal : tout est refait.
        let last: String = conn
            .query_row(
                "SELECT value FROM moment_meta WHERE key = 'last'",
                [],
                |r| r.get(0),
            )
            .unwrap_or_default();
        let same = known.is_none_or(|seq| {
            let i = entries.partition_point(|e| e.seq < seq as u64);
            entries
                .get(i)
                .is_some_and(|e| e.seq == seq as u64 && e.hash == last)
        });
        if same && from == next {
            return Ok(());
        }
        let tx = conn.unchecked_transaction()?;
        if !same || from > next {
            tx.execute_batch(
                "DELETE FROM moment_text WHERE rowid IN (SELECT id FROM moment WHERE seq IS NOT NULL);
                 DELETE FROM moment WHERE seq IS NOT NULL;",
            )?;
            from = 0;
        }
        let start = entries.partition_point(|e| e.seq < from);
        for e in &entries[start..] {
            insert(&tx, e)?;
        }
        if let Some(e) = entries.last() {
            tx.execute(
                "INSERT OR REPLACE INTO moment_meta (key, value) VALUES ('last', ?1)",
                [&e.hash],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Note qu'une app ou un hub vient d'être ouvert (appelé par
    /// `note_use`). Une erreur ne bloque rien.
    pub(crate) fn note_moment(&mut self, kind: UseKind, id: &str) {
        let kind = match kind {
            UseKind::App => "app",
            UseKind::Hub => "hub",
            UseKind::Native => "page",
            UseKind::Tool => "tool",
        };
        let done = (|| -> anyhow::Result<()> {
            let conn = self.index.conn()?;
            conn.execute(
                "INSERT INTO moment (ts, type, actor, hub, target) VALUES (?1, 'opened', 'user', ?2, ?3)",
                rusqlite::params![
                    now_ms() as i64,
                    (kind == "hub").then_some(id),
                    format!("{kind}:{id}")
                ],
            )?;
            conn.execute(
                "INSERT INTO moment_text (rowid, text) VALUES (?1, ?2)",
                rusqlite::params![conn.last_insert_rowid(), format!("opened {kind} {id}")],
            )?;
            Ok(())
        })();
        if let Err(e) = done {
            eprintln!("hubiod: use not added to the timeline: {e:#}");
        }
    }

    /// Efface les ouvertures plus vieilles que `retention` (comme le texte
    /// des conversations). Le journal d'audit, lui, est gardé à part.
    pub(crate) fn purge_moments(&mut self, retention: Duration) -> anyhow::Result<()> {
        let Some(cutoff) = (now_ms() as u128).checked_sub(retention.as_millis()) else {
            return Ok(());
        };
        let conn = self.index.conn()?;
        let tx = conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM moment_text WHERE rowid IN
                 (SELECT id FROM moment WHERE seq IS NULL AND ts < ?1)",
            [cutoff as i64],
        )?;
        let n = tx.execute(
            "DELETE FROM moment WHERE seq IS NULL AND ts < ?1",
            [cutoff as i64],
        )?;
        tx.commit()?;
        if n > 0 {
            // Ce qui est effacé ne reste pas dans le WAL.
            let _ = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
        }
        Ok(())
    }

    /// Les moments qui correspondent, les plus récents d'abord :
    /// `(identifiant, heure, numéro d'audit, genre, acteur, tâche, hub,
    /// outil, décision, cible)`.
    pub(crate) fn moments(&mut self, q: &TimelineQuery) -> anyhow::Result<Vec<Value>> {
        self.refresh_timeline()?;
        let terms = fts_terms(&q.query);
        if terms.is_empty() && !q.query.trim().is_empty() {
            return Ok(Vec::new());
        }
        type V = rusqlite::types::Value;
        let mut wheres: Vec<String> = Vec::new();
        let mut values: Vec<V> = Vec::new();
        let mut add = |sql: &str, v: V, values: &mut Vec<V>| {
            values.push(v);
            wheres.push(sql.replace('?', &format!("?{}", values.len())));
        };
        if !terms.is_empty() {
            add(
                "m.id IN (SELECT rowid FROM moment_text WHERE moment_text MATCH ?)",
                V::Text(terms.join(" ")),
                &mut values,
            );
        }
        if let Some(from) = q.from_ms {
            add("m.ts >= ?", V::Integer(from as i64), &mut values);
        }
        if let Some(to) = q.to_ms {
            add("m.ts <= ?", V::Integer(to as i64), &mut values);
        }
        if let Some(actor) = &q.actor {
            add("m.actor = ?", V::Text(actor.clone()), &mut values);
        }
        if let Some(hub) = &q.hub {
            add("m.hub = ?", V::Text(hub.clone()), &mut values);
        }
        if let Some(target) = &q.target {
            add("m.target = ?", V::Text(target.clone()), &mut values);
        }
        for (column, list) in [
            (
                "m.type",
                q.types
                    .iter()
                    .map(|t| V::Text(t.clone()))
                    .collect::<Vec<_>>(),
            ),
            (
                "m.task",
                q.tasks.iter().map(|t| V::Integer(*t as i64)).collect(),
            ),
        ] {
            if list.is_empty() {
                continue;
            }
            let marks: Vec<String> = list
                .into_iter()
                .take(5000)
                .map(|v| {
                    values.push(v);
                    format!("?{}", values.len())
                })
                .collect();
            wheres.push(format!("{column} IN ({})", marks.join(", ")));
        }
        let limit = q.limit.unwrap_or(50).clamp(1, MAX_MOMENTS);
        values.push(V::Integer(limit as i64));
        let filter = if wheres.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", wheres.join(" AND "))
        };
        let conn = self.index.conn()?;
        let rows = conn
            .prepare(&format!(
                "SELECT m.id, m.ts, m.seq, m.type, m.actor, m.task, m.hub, m.tool, m.decision,
                        m.target
                 FROM moment m {filter} ORDER BY m.ts DESC, m.id DESC LIMIT ?{}",
                values.len()
            ))?
            .query_map(rusqlite::params_from_iter(values), |r| {
                Ok(json!({
                    "id": r.get::<_, i64>(0)?,
                    "ts_ms": r.get::<_, i64>(1)?,
                    "seq": r.get::<_, Option<i64>>(2)?,
                    "type": r.get::<_, String>(3)?,
                    "actor": r.get::<_, String>(4)?,
                    "task": r.get::<_, Option<i64>>(5)?,
                    "hub": r.get::<_, Option<String>>(6)?,
                    "tool": r.get::<_, Option<String>>(7)?,
                    "decision": r.get::<_, Option<String>>(8)?,
                    "target": r.get::<_, Option<String>>(9)?,
                }))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// `os_timeline` de l'utilisateur : chaque moment avec l'entrée d'audit
    /// entière (`event`), les plus récents d'abord.
    pub(crate) fn os_timeline(&mut self, q: &TimelineQuery) -> anyhow::Result<Value> {
        let moments = self.moments(q)?;
        let entries = self.audit.tail(usize::MAX);
        let out: Vec<Value> = moments
            .into_iter()
            .map(|mut m| {
                let event = m["seq"]
                    .as_u64()
                    .and_then(|seq| {
                        let i = entries.partition_point(|e| e.seq < seq);
                        entries.get(i).filter(|e| e.seq == seq)
                    })
                    .map(|e| self.journal.render(&e.event));
                let event =
                    event.unwrap_or_else(|| json!({"type": m["type"], "opened": m["target"]}));
                m["event"] = event;
                m
            })
            .collect();
        Ok(json!({"moments": out}))
    }

    /// L'acteur, pour un agent : `user`, `core`, l'identifiant d'un
    /// composant du système ou de l'utilisateur ; pour un composant venu
    /// d'ailleurs ou qui n'est plus là (son identifiant est du texte choisi
    /// par un autre), l'identifiant opaque.
    fn actor_for_agent(&mut self, actor: &str) -> Value {
        if matches!(actor, "user" | "core") {
            return json!(actor);
        }
        let trusted = actor
            .parse::<hubio_manifest::ComponentId>()
            .is_ok_and(|id| {
                self.components.contains_key(&id)
                    && !matches!(self.origin_of(&id), crate::agents::Origin::External)
            });
        if trusted {
            return json!(actor);
        }
        let reference = ["agent", "app", "service"]
            .iter()
            .map(|k| format!("{k}:{actor}"))
            .find(|r| self.catalog_item(r).is_ok())
            .unwrap_or_else(|| format!("component:{actor}"));
        json!(handle_of(&reference))
    }

    /// Does this moment tell something of the hub `kept`: it, what is in it,
    /// or one of its threads?
    fn moment_in(&mut self, m: &Value, kept: &crate::connections::KeptHub) -> bool {
        let thread_hub = m["task"]
            .as_u64()
            .and_then(|t| self.tasks.get(&t))
            .and_then(|t| t.hub.as_deref().or(t.conversation.as_deref()));
        if [m["hub"].as_str(), thread_hub]
            .into_iter()
            .flatten()
            .any(|h| kept.is(h))
        {
            return true;
        }
        let Some(target) = m["target"].as_str() else {
            return false;
        };
        let references = if target.starts_with('~') {
            vec![format!("doc:{target}"), format!("file:{target}")]
        } else {
            vec![target.to_owned()]
        };
        kept.touches(target)
            || references
                .iter()
                .filter_map(|r| self.catalog_item(r).ok())
                .any(|item| kept.holds(&item))
    }

    /// Les moments, pour Hubio : des faits, jamais de texte libre. La chose
    /// touchée est rendue par son identifiant opaque (`<Item id="…"/>`).
    /// Rien de ce qui touche aux hubs `kept` (gardés sur la machine).
    pub(crate) fn timeline_for_agent(
        &mut self,
        q: &TimelineQuery,
        kept: &[crate::connections::KeptHub],
    ) -> anyhow::Result<Value> {
        // Asked for more than shown, so that a short answer doesn't tell how
        // many were left out.
        let shown = q.limit.unwrap_or(50).clamp(1, MAX_MOMENTS);
        let mut wide = q.clone();
        if !kept.is_empty() {
            wide.limit = Some(MAX_MOMENTS);
        }
        let moments = self.moments(&wide)?;
        let mut out = Vec::with_capacity(shown);
        for m in moments {
            if out.len() == shown {
                break;
            }
            if kept.iter().any(|k| self.moment_in(&m, k)) {
                continue;
            }
            let mut v = json!({
                "at": iso(m["ts_ms"].as_u64().unwrap_or(0)),
                "type": m["type"],
                "actor": self.actor_for_agent(m["actor"].as_str().unwrap_or_default()),
            });
            // Le thread (sa racine), pour le citer.
            if let Some(task) = m["task"].as_u64() {
                v["thread"] = json!(self.thread_root(task).unwrap_or(task));
            }
            if let Some(hub) = m["hub"].as_str().filter(|h| self.hub(h).is_ok()) {
                v["hub"] = self.hub_for_agent(hub);
            }
            for field in ["tool", "decision"] {
                if !m[field].is_null() {
                    v[field] = m[field].clone();
                }
            }
            // Un fichier ou une note connus du catalogue : leur identifiant.
            if let Some(target) = m["target"].as_str() {
                let known = if target.starts_with('~') {
                    ["doc", "file"]
                        .iter()
                        .map(|k| format!("{k}:{target}"))
                        .find(|r| self.catalog_item(r).is_ok())
                } else {
                    Some(target.to_owned()).filter(|r| self.catalog_item(r).is_ok())
                };
                if let Some(reference) = known {
                    v["item"] = json!(handle_of(&reference));
                }
            }
            out.push(v);
        }
        Ok(json!({"now": iso(now_ms()), "moments": out}))
    }
}
