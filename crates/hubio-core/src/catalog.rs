//! Le catalogue de l'OS : **une carte de tout ce qui existe** (hubs, apps,
//! agents, services, threads, fichiers, notes) et des liens entre ces
//! choses, dans `<state>/index.db`, à côté de l'index des conversations
//! (`index.rs`). Voir docs/catalogue.md, décision 37.
//!
//! - **Une vue, pas une source** : les hubs, les composants, les tâches et
//!   les fichiers restent la vérité. Le catalogue est recalculé depuis
//!   l'état du cœur et rapproché de la base (ce qui a changé est réécrit, ce
//!   qui a disparu est effacé) ; perdu, il se refait.
//! - **Toujours à jour** : toute requête au cœur marque le catalogue « à
//!   revoir » ; il est rapproché juste avant d'être interrogé. Aucun chemin
//!   d'écriture ne peut l'oublier.
//! - **Deux tables** : `entity` (une ligne par chose : sa référence
//!   `genre:clé`, son titre, ses dates, son auteur, sa provenance, ses
//!   étiquettes, sa portée) et `edge` (un lien typé entre deux choses), plus
//!   `entity_text` (FTS5) pour chercher par le texte.
//! - **Qui** : l'utilisateur (`os_search`, `os_related`). Les étiquettes et
//!   la portée de chaque ligne sont gardées pour borner ce qu'un agent
//!   pourra en voir.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{Hash, Hasher};

use hubio_manifest::Kind;
use hubio_protocol::protocol::{Labels, MemberKind, UseKind};
use rusqlite::Connection;
use serde_json::{Value, json};

use crate::core::Core;
use crate::hubs::{NOTES_APP, NOTES_DIR, is_note_path};
use crate::index::{SearchIndex, fts_terms};

/// La version du schéma : une autre version refait le catalogue.
const VERSION: i64 = 1;
/// D'où vient une ligne : ce module ne touche qu'aux siennes.
const SOURCE: &str = "core";
/// Au plus 50 résultats.
pub const MAX_ITEMS: usize = 50;
/// Notes lues au plus dans le dossier des notes.
const MAX_NOTES: usize = 5000;
/// Ce qu'on garde d'un titre.
const MAX_TITLE: usize = 200;

/// Les genres du catalogue.
pub const KINDS: [&str; 7] = ["hub", "app", "agent", "service", "thread", "file", "note"];

/// Une chose de l'OS, telle que le catalogue la garde.
#[derive(Debug, Clone, Default, Hash)]
struct Item {
    /// `genre:clé` (`hub:lisbonne`, `note:~/Documents/Notes/a.md`).
    reference: String,
    kind: &'static str,
    title: String,
    /// Du texte en plus, cherchable (une description, un chemin).
    detail: String,
    /// `user`, ou l'identifiant de l'agent ou de l'app.
    author: String,
    /// `system`, `user` ou `external`.
    origin: &'static str,
    private: bool,
    untrusted: bool,
    /// Ce qui sert à vérifier les droits : un chemin `~/…`, un hub, un
    /// composant.
    scope: String,
    created_ms: u64,
    updated_ms: u64,
    used_ms: u64,
    uses: u64,
}

/// Un lien typé d'une chose vers une autre.
#[derive(Debug, Clone, Hash, PartialEq, Eq, PartialOrd, Ord)]
struct Link {
    src: String,
    rel: &'static str,
    dst: String,
    ts: u64,
    by: String,
}

/// Ce que le catalogue garde en mémoire de la base : l'identifiant et
/// l'empreinte de chaque ligne, et l'empreinte des liens.
#[derive(Debug, Default)]
pub(crate) struct CatalogState {
    /// À revoir avant la prochaine recherche.
    pub(crate) dirty: bool,
    loaded: bool,
    known: HashMap<String, (i64, u64)>,
    links: u64,
    /// La date du dossier des notes au dernier rapprochement : une note
    /// créée, renommée ou effacée hors du cœur la change.
    notes_stamp: Option<std::time::SystemTime>,
}

fn hash_of<T: Hash>(v: &T) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}

fn clip(s: &str, max: usize) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &s[..end])
}

fn file_name(path: &str) -> &str {
    path.trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(path)
}

fn note_title(path: &str) -> String {
    let name = file_name(path);
    name.strip_suffix(".md")
        .or_else(|| name.strip_suffix(".markdown"))
        .unwrap_or(name)
        .to_owned()
}

/// Les tables du catalogue (appelé par `index::prepare`).
pub(crate) fn prepare(conn: &Connection) -> rusqlite::Result<()> {
    let version: i64 = conn
        .query_row("SELECT value FROM meta WHERE key = 'catalog'", [], |r| {
            r.get(0)
        })
        .unwrap_or(0);
    if version != VERSION {
        conn.execute_batch(&format!(
            "DROP TABLE IF EXISTS entity_text;
             DROP TABLE IF EXISTS edge;
             DROP TABLE IF EXISTS entity;
             INSERT OR REPLACE INTO meta (key, value) VALUES ('catalog', {VERSION});"
        ))?;
    }
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS entity (
             id INTEGER PRIMARY KEY,
             ref TEXT NOT NULL UNIQUE,
             kind TEXT NOT NULL,
             title TEXT NOT NULL,
             detail TEXT NOT NULL,
             author TEXT NOT NULL,
             origin TEXT NOT NULL,
             private INTEGER NOT NULL,
             untrusted INTEGER NOT NULL,
             scope TEXT NOT NULL,
             created_ms INTEGER NOT NULL,
             updated_ms INTEGER NOT NULL,
             used_ms INTEGER NOT NULL,
             uses INTEGER NOT NULL,
             source TEXT NOT NULL,
             hash INTEGER NOT NULL
         );
         CREATE INDEX IF NOT EXISTS entity_kind ON entity (kind, updated_ms);
         CREATE TABLE IF NOT EXISTS edge (
             src INTEGER NOT NULL,
             rel TEXT NOT NULL,
             dst INTEGER NOT NULL,
             ts INTEGER NOT NULL,
             by TEXT NOT NULL,
             source TEXT NOT NULL,
             PRIMARY KEY (src, rel, dst)
         ) WITHOUT ROWID;
         CREATE INDEX IF NOT EXISTS edge_dst ON edge (dst, rel);
         CREATE VIRTUAL TABLE IF NOT EXISTS entity_text USING fts5(
             title, detail,
             tokenize = 'unicode61 remove_diacritics 2'
         );
         INSERT INTO entity_text (entity_text, rank) VALUES ('secure-delete', 1);",
    )
}

impl SearchIndex {
    /// Ce que la base garde déjà (au premier usage, et après un catalogue
    /// refait).
    fn load_catalog(&mut self) -> anyhow::Result<()> {
        if self.catalog.loaded {
            return Ok(());
        }
        let conn = self.conn()?;
        let known: HashMap<String, (i64, u64)> = conn
            .prepare("SELECT ref, id, hash FROM entity WHERE source = ?1")?
            .query_map([SOURCE], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    (r.get::<_, i64>(1)?, r.get::<_, i64>(2)? as u64),
                ))
            })?
            .collect::<Result<_, _>>()?;
        self.catalog.known = known;
        // Les liens sont réécrits au premier rapprochement.
        self.catalog.links = 0;
        self.catalog.loaded = true;
        Ok(())
    }

    /// Rapproche la base de `items` et `links` : écrit ce qui est neuf ou a
    /// changé, efface ce qui n'est plus. Rend le nombre de lignes touchées.
    fn reconcile(&mut self, items: Vec<Item>, mut links: Vec<Link>) -> anyhow::Result<usize> {
        self.load_catalog()?;
        links.sort();
        links.dedup_by(|a, b| a.src == b.src && a.rel == b.rel && a.dst == b.dst);
        let links_hash = hash_of(&links);
        let mut known = std::mem::take(&mut self.catalog.known);
        let old_links = self.catalog.links;
        let mut touched = 0;
        let result = (|| -> anyhow::Result<()> {
            let conn = self.conn()?;
            let tx = conn.unchecked_transaction()?;
            let mut seen: HashSet<&str> = HashSet::with_capacity(items.len());
            for item in &items {
                if !seen.insert(&item.reference) {
                    continue;
                }
                let hash = hash_of(item);
                let id = match known.get(&item.reference) {
                    Some((_, h)) if *h == hash => continue,
                    Some((id, _)) => {
                        tx.execute("DELETE FROM entity_text WHERE rowid = ?1", [id])?;
                        Some(*id)
                    }
                    None => None,
                };
                tx.execute(
                    "INSERT INTO entity (id, ref, kind, title, detail, author, origin, private,
                         untrusted, scope, created_ms, updated_ms, used_ms, uses, source, hash)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
                     ON CONFLICT (ref) DO UPDATE SET
                         kind = excluded.kind, title = excluded.title, detail = excluded.detail,
                         author = excluded.author, origin = excluded.origin,
                         private = excluded.private, untrusted = excluded.untrusted,
                         scope = excluded.scope, created_ms = excluded.created_ms,
                         updated_ms = excluded.updated_ms, used_ms = excluded.used_ms,
                         uses = excluded.uses, source = excluded.source, hash = excluded.hash",
                    rusqlite::params![
                        id,
                        item.reference,
                        item.kind,
                        item.title,
                        item.detail,
                        item.author,
                        item.origin,
                        item.private,
                        item.untrusted,
                        item.scope,
                        item.created_ms as i64,
                        item.updated_ms as i64,
                        item.used_ms as i64,
                        item.uses as i64,
                        SOURCE,
                        hash as i64,
                    ],
                )?;
                let id: i64 = tx.query_row(
                    "SELECT id FROM entity WHERE ref = ?1",
                    [&item.reference],
                    |r| r.get(0),
                )?;
                tx.execute(
                    "INSERT INTO entity_text (rowid, title, detail) VALUES (?1, ?2, ?3)",
                    rusqlite::params![id, item.title, item.detail],
                )?;
                known.insert(item.reference.clone(), (id, hash));
                touched += 1;
            }
            let gone: Vec<String> = known
                .keys()
                .filter(|k| !seen.contains(k.as_str()))
                .cloned()
                .collect();
            for reference in &gone {
                let (id, _) = known.remove(reference).expect("connue");
                tx.execute("DELETE FROM entity_text WHERE rowid = ?1", [id])?;
                tx.execute("DELETE FROM edge WHERE src = ?1 OR dst = ?1", [id])?;
                tx.execute("DELETE FROM entity WHERE id = ?1", [id])?;
                touched += 1;
            }
            // Les liens sont peu nombreux : réécrits ensemble quand l'un
            // d'eux change, ou qu'une chose a disparu.
            if links_hash != old_links || !gone.is_empty() {
                tx.execute("DELETE FROM edge WHERE source = ?1", [SOURCE])?;
                let mut stmt = tx.prepare(
                    "INSERT OR REPLACE INTO edge (src, rel, dst, ts, by, source)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                )?;
                for l in &links {
                    let (Some((src, _)), Some((dst, _))) = (known.get(&l.src), known.get(&l.dst))
                    else {
                        continue;
                    };
                    stmt.execute(rusqlite::params![
                        src,
                        l.rel,
                        dst,
                        l.ts as i64,
                        l.by,
                        SOURCE
                    ])?;
                }
            }
            tx.commit()?;
            Ok(())
        })();
        match result {
            Ok(()) => {
                self.catalog.known = known;
                self.catalog.links = links_hash;
                Ok(touched)
            }
            Err(e) => {
                // La transaction est annulée : on relira la base.
                self.catalog.loaded = false;
                Err(e)
            }
        }
    }

    fn entity_id(&mut self, reference: &str) -> anyhow::Result<Option<i64>> {
        use rusqlite::OptionalExtension;
        Ok(self
            .conn()?
            .query_row("SELECT id FROM entity WHERE ref = ?1", [reference], |r| {
                r.get(0)
            })
            .optional()?)
    }
}

/// Une ligne lue de `entity`.
const COLUMNS: &str = "e.id, e.ref, e.kind, e.title, e.detail, e.author, e.origin, e.private, \
                       e.untrusted, e.scope, e.created_ms, e.updated_ms, e.used_ms, e.uses";

fn row_json(r: &rusqlite::Row<'_>) -> rusqlite::Result<(i64, Value)> {
    let id: i64 = r.get(0)?;
    let labels = Labels {
        private: r.get(7)?,
        untrusted: r.get(8)?,
    };
    let mut v = json!({
        "ref": r.get::<_, String>(1)?,
        "kind": r.get::<_, String>(2)?,
        "title": r.get::<_, String>(3)?,
        "author": r.get::<_, String>(5)?,
        "origin": r.get::<_, String>(6)?,
        "labels": labels,
        "updated_ms": r.get::<_, i64>(11)?,
    });
    let detail: String = r.get(4)?;
    if !detail.is_empty() {
        v["detail"] = json!(detail);
    }
    for (name, col) in [("created_ms", 10), ("used_ms", 12), ("uses", 13)] {
        let n: i64 = r.get(col)?;
        if n > 0 {
            v[name] = json!(n);
        }
    }
    Ok((id, v))
}

/// Ce qu'une recherche dans le catalogue filtre.
#[derive(Debug, Default, Clone)]
pub(crate) struct Filter {
    pub kinds: Vec<String>,
    /// Seulement ce qui est lié à ce hub.
    pub hub: Option<String>,
}

impl Filter {
    fn wants(&self, kind: &str) -> bool {
        self.kinds.is_empty() || self.kinds.iter().any(|k| k == kind)
    }
}

impl Core {
    /// Tout ce que le cœur sait, mis en lignes et en liens.
    fn catalog_snapshot(&self) -> (Vec<Item>, Vec<Link>) {
        let mut items: BTreeMap<String, Item> = BTreeMap::new();
        let mut links = Vec::new();
        let put = |items: &mut BTreeMap<String, Item>, item: Item| {
            items.entry(item.reference.clone()).or_insert(item);
        };

        // Les composants : apps, agents, services.
        for (id, m) in &self.components {
            let kind = match m.kind {
                Kind::App => "app",
                Kind::Agent => "agent",
                Kind::Service => "service",
            };
            let origin = match self.origin_of(id) {
                crate::agents::Origin::System => "system",
                crate::agents::Origin::User => "user",
                crate::agents::Origin::External => "external",
            };
            let mut detail = vec![id.to_string()];
            detail.extend(m.provides.iter().cloned());
            if !self.is_enabled(id) {
                detail.push("disabled".into());
            }
            put(
                &mut items,
                Item {
                    reference: format!("{kind}:{id}"),
                    kind,
                    title: clip(&m.name, MAX_TITLE),
                    detail: detail.join(" "),
                    author: origin.into(),
                    origin,
                    // Un composant venu d'ailleurs : son nom n'est pas de
                    // l'utilisateur.
                    untrusted: origin == "external",
                    scope: id.to_string(),
                    ..Item::default()
                },
            );
        }

        // Les notes du dossier des notes, étiquetées ou non.
        let notes_dir = self
            .home_dir
            .as_ref()
            .map(|h| h.join(NOTES_DIR.trim_start_matches("~/")));
        if let Some(entries) = notes_dir.and_then(|d| std::fs::read_dir(d).ok()) {
            for entry in entries.flatten().take(MAX_NOTES) {
                let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                    continue;
                };
                let path = format!("{NOTES_DIR}/{name}");
                if !is_note_path(&path) {
                    continue;
                }
                let meta = entry.metadata().ok();
                if meta.as_ref().is_some_and(|m| !m.is_file()) {
                    continue;
                }
                let modified = meta
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_millis() as u64);
                put(&mut items, self.path_item("note", &path, "user", modified));
            }
        }

        // Les hubs, ce qu'ils contiennent et les notes qu'ils étiquettent.
        for (id, hub) in &self.hubs.hubs {
            let href = format!("hub:{id}");
            let mut detail = clip(&hub.description, 600);
            if hub.archived {
                detail.push_str(" archived");
            }
            put(
                &mut items,
                Item {
                    reference: href.clone(),
                    kind: "hub",
                    title: clip(&hub.name, MAX_TITLE),
                    detail: detail.trim().to_owned(),
                    author: hub.created_by.clone(),
                    origin: "user",
                    untrusted: hub.agent_written,
                    scope: id.to_string(),
                    created_ms: hub.created_ms,
                    updated_ms: hub.updated_ms,
                    ..Item::default()
                },
            );
            for m in &hub.members {
                let dst = match m.kind {
                    MemberKind::App => format!("app:{}", m.target),
                    MemberKind::Agent => format!("agent:{}", m.target),
                    // Une vue : le hub contient son app.
                    MemberKind::View => {
                        format!("app:{}", m.target.split('#').next().unwrap_or(&m.target))
                    }
                    MemberKind::File | MemberKind::Note => {
                        let kind = if is_note_path(&m.target) {
                            "note"
                        } else {
                            "file"
                        };
                        let item = self.path_item(kind, &m.target, &m.added_by, m.added_ms);
                        let reference = item.reference.clone();
                        put(&mut items, item);
                        reference
                    }
                };
                links.push(Link {
                    src: href.clone(),
                    rel: "contains",
                    dst,
                    ts: m.added_ms,
                    by: m.added_by.clone(),
                });
            }
            for n in &hub.notes {
                let item = self.path_item("note", &n.path, &n.added_by, n.added_ms);
                links.push(Link {
                    src: href.clone(),
                    rel: "tags",
                    dst: item.reference.clone(),
                    ts: n.added_ms,
                    by: n.added_by.clone(),
                });
                put(&mut items, item);
            }
        }

        // Les threads : la tâche de départ de chacun, et ses suites.
        let mut turns: BTreeMap<u64, (Labels, u64)> = BTreeMap::new();
        for t in self.tasks.values() {
            let Some(root) = t.follows else { continue };
            let e = turns.entry(root).or_default();
            e.0 = e.0.union(t.labels);
            e.1 = e.1.max(self.task_times(t.id).1);
        }
        for t in self.tasks.values() {
            if t.parent.is_none() || t.follows.is_some() {
                continue;
            }
            let (more, later) = turns.get(&t.id).copied().unwrap_or_default();
            let labels = t.labels.union(more);
            let (created, updated) = self.task_times(t.id);
            let agent_name = t
                .agent
                .as_ref()
                .and_then(|a| self.components.get(a))
                .map(|m| m.name.clone());
            let reference = format!("thread:{}", t.id);
            let title = if t.description.trim().is_empty() {
                format!("Thread {}", t.id)
            } else {
                clip(&t.description, MAX_TITLE)
            };
            put(
                &mut items,
                Item {
                    reference: reference.clone(),
                    kind: "thread",
                    title,
                    detail: agent_name.unwrap_or_default(),
                    author: "hubio".into(),
                    origin: "user",
                    private: labels.private,
                    untrusted: labels.untrusted,
                    scope: t.hub.as_ref().map(|h| h.to_string()).unwrap_or_default(),
                    created_ms: created,
                    updated_ms: updated.max(later),
                    ..Item::default()
                },
            );
            if let Some(hub) = &t.hub {
                links.push(Link {
                    src: format!("hub:{hub}"),
                    rel: "has_thread",
                    dst: reference.clone(),
                    ts: created,
                    by: "hubio".into(),
                });
            }
            if let Some(agent) = &t.agent {
                links.push(Link {
                    src: format!("agent:{agent}"),
                    rel: "runs",
                    dst: reference,
                    ts: created,
                    by: "hubio".into(),
                });
            }
        }

        // Ce que l'utilisateur a ouvert dernièrement.
        for u in &self.recent.uses {
            let reference = match u.kind {
                UseKind::App => format!("app:{}", u.id),
                UseKind::Hub => format!("hub:{}", u.id),
                UseKind::Native | UseKind::Tool => continue,
            };
            if let Some(item) = items.get_mut(&reference) {
                item.used_ms = u.at_ms;
                item.uses = u.count;
            }
        }
        // Une note étiquetée fait venir l'app Notes dans le hub : rien de
        // plus à lier ici (`contains` le dit déjà).
        let _ = NOTES_APP;
        (items.into_values().collect(), links)
    }

    /// Un fichier ou une note sous `~`, avec les étiquettes de son chemin.
    fn path_item(&self, kind: &'static str, path: &str, by: &str, ts: u64) -> Item {
        let labels = self.labels.of_path(path);
        Item {
            reference: format!("{kind}:{path}"),
            kind,
            title: clip(
                &if kind == "note" {
                    note_title(path)
                } else {
                    file_name(path).to_owned()
                },
                MAX_TITLE,
            ),
            detail: path.to_owned(),
            author: by.to_owned(),
            origin: "user",
            private: labels.private,
            // Un fichier qu'un agent ou une app a rangé là : son nom n'est
            // pas de l'utilisateur.
            untrusted: labels.untrusted || by != "user",
            scope: path.to_owned(),
            created_ms: ts,
            updated_ms: ts,
            ..Item::default()
        }
    }

    /// Le premier et le dernier événement d'une tâche.
    fn task_times(&self, task: u64) -> (u64, u64) {
        let events = self.events.get(&task);
        (
            events.and_then(|e| e.first()).map_or(0, |e| e.ts_ms),
            events.and_then(|e| e.last()).map_or(0, |e| e.ts_ms),
        )
    }

    /// Met le catalogue à jour s'il est à revoir. Une erreur ne bloque
    /// rien : le catalogue n'est qu'une vue.
    pub(crate) fn refresh_catalog(&mut self) {
        let stamp = self
            .home_dir
            .as_ref()
            .and_then(|h| std::fs::metadata(h.join(NOTES_DIR.trim_start_matches("~/"))).ok())
            .and_then(|m| m.modified().ok());
        let state = &self.index.catalog;
        if !state.dirty && state.loaded && state.notes_stamp == stamp {
            return;
        }
        self.index.catalog.notes_stamp = stamp;
        let (items, links) = self.catalog_snapshot();
        match self.index.reconcile(items, links) {
            Ok(_) => self.index.catalog.dirty = false,
            Err(e) => eprintln!("hubiod: catalog not brought up to date: {e:#}"),
        }
    }

    /// Les hubs liés à chaque chose de `ids` : `[{id, name}]`.
    fn hubs_of(&mut self, ids: &[i64]) -> anyhow::Result<HashMap<i64, Vec<Value>>> {
        let mut out: HashMap<i64, Vec<Value>> = HashMap::new();
        let conn = self.index.conn()?;
        let mut stmt = conn.prepare(
            "SELECT h.ref, h.title FROM edge g JOIN entity h ON h.id = g.src
             WHERE g.dst = ?1 AND h.kind = 'hub' ORDER BY g.ts",
        )?;
        for id in ids {
            let hubs: Vec<Value> = stmt
                .query_map([id], |r| {
                    let reference: String = r.get(0)?;
                    Ok(json!({
                        "id": reference.strip_prefix("hub:").unwrap_or(&reference),
                        "name": r.get::<_, String>(1)?,
                    }))
                })?
                .collect::<Result<_, _>>()?;
            if !hubs.is_empty() {
                out.insert(*id, hubs);
            }
        }
        Ok(out)
    }

    /// Les choses du catalogue qui correspondent : par le texte (`query`,
    /// mots cherchés comme préfixes dans le titre puis le détail) ou, sans
    /// texte, les plus récentes ; filtrées par genre et par hub.
    pub(crate) fn catalog_find(
        &mut self,
        query: &str,
        filter: &Filter,
        limit: usize,
    ) -> anyhow::Result<Vec<Value>> {
        self.refresh_catalog();
        let terms = fts_terms(query);
        let hub = match &filter.hub {
            Some(h) => match self.index.entity_id(&format!("hub:{h}"))? {
                Some(id) => Some(id),
                None => anyhow::bail!("unknown hub: {h}"),
            },
            None => None,
        };
        let kinds: Vec<&str> = KINDS.iter().copied().filter(|k| filter.wants(k)).collect();
        if kinds.is_empty() {
            return Ok(Vec::new());
        }
        // Les genres viennent de `KINDS` : rien de l'appelant dans le SQL.
        let kinds_sql = kinds
            .iter()
            .map(|k| format!("'{k}'"))
            .collect::<Vec<_>>()
            .join(", ");
        let hub_sql = if hub.is_some() {
            "AND e.id IN (SELECT dst FROM edge WHERE src = ?2)"
        } else {
            "AND ?2 IS NULL"
        };
        let conn = self.index.conn()?;
        let rows: Vec<(i64, Value, Option<String>)> = if terms.is_empty() {
            conn.prepare(&format!(
                "SELECT {COLUMNS} FROM entity e
                 WHERE e.kind IN ({kinds_sql}) AND ?1 IS NULL {hub_sql}
                 ORDER BY max(e.updated_ms, e.used_ms) DESC, e.title LIMIT ?3"
            ))?
            .query_map(rusqlite::params![None::<String>, hub, limit as i64], |r| {
                row_json(r).map(|(id, v)| (id, v, None))
            })?
            .collect::<Result<_, _>>()?
        } else {
            // Le titre compte bien plus que le détail ; à pertinence égale,
            // ce qui a servi dernièrement passe devant.
            conn.prepare(&format!(
                "SELECT {COLUMNS}, snippet(entity_text, 1, '', '', '…', 12)
                 FROM entity_text JOIN entity e ON e.id = entity_text.rowid
                 WHERE entity_text MATCH ?1 AND e.kind IN ({kinds_sql}) {hub_sql}
                 ORDER BY bm25(entity_text, 8.0, 1.0), max(e.updated_ms, e.used_ms) DESC
                 LIMIT ?3"
            ))?
            .query_map(rusqlite::params![terms.join(" "), hub, limit as i64], |r| {
                let (id, v) = row_json(r)?;
                Ok((id, v, r.get(14)?))
            })?
            .collect::<Result<_, _>>()?
        };
        let ids: Vec<i64> = rows.iter().map(|(id, ..)| *id).collect();
        let mut hubs = self.hubs_of(&ids)?;
        Ok(rows
            .into_iter()
            .map(|(id, mut v, _)| {
                if let Some(h) = hubs.remove(&id) {
                    v["hubs"] = json!(h);
                }
                v
            })
            .collect())
    }

    /// `os_search` : tout ce que l'OS contient et qui correspond. `items`,
    /// les choses du catalogue ; `conversations`, ce que l'index trouve dans
    /// le texte des conversations (comme `search`).
    pub(crate) fn os_search(
        &mut self,
        query: &str,
        kinds: Vec<String>,
        hub: Option<String>,
        limit: Option<usize>,
    ) -> anyhow::Result<Value> {
        for k in &kinds {
            anyhow::ensure!(
                KINDS.contains(&k.as_str()) || k == "conversation",
                "unknown kind: {k} (one of {}, conversation)",
                KINDS.join(", ")
            );
        }
        let limit = limit.unwrap_or(20).clamp(1, MAX_ITEMS);
        let filter = Filter { kinds, hub };
        let items = self.catalog_find(query, &filter, limit)?;
        let conversations = if filter.wants("conversation") && !query.trim().is_empty() {
            let mut found = self.search(query, Some(limit))?;
            if let (Some(hub), Some(list)) = (&filter.hub, found.as_array_mut()) {
                list.retain(|h| h["hub"].as_str() == Some(hub.as_ref()));
            }
            found
        } else {
            json!([])
        };
        Ok(json!({"items": items, "conversations": conversations}))
    }

    /// `os_related` : ce qui est lié à une chose, dans les deux sens. Chaque
    /// lien : `rel`, `direction` (`out` : de la chose vers l'autre ; `in` :
    /// de l'autre vers elle), `ts_ms`, `by`, et l'autre chose (`item`).
    pub(crate) fn os_related(
        &mut self,
        reference: &str,
        rel: Option<String>,
        kinds: Vec<String>,
        limit: Option<usize>,
    ) -> anyhow::Result<Value> {
        for k in &kinds {
            anyhow::ensure!(
                KINDS.contains(&k.as_str()),
                "unknown kind: {k} (one of {})",
                KINDS.join(", ")
            );
        }
        self.refresh_catalog();
        let limit = limit.unwrap_or(MAX_ITEMS).clamp(1, 200);
        let Some(id) = self.index.entity_id(reference)? else {
            anyhow::bail!("nothing is known as {reference}");
        };
        let conn = self.index.conn()?;
        let item = conn.query_row(
            &format!("SELECT {COLUMNS} FROM entity e WHERE e.id = ?1"),
            [id],
            |r| row_json(r).map(|(_, v)| v),
        )?;
        let mut links = Vec::new();
        for (direction, near, far) in [("out", "src", "dst"), ("in", "dst", "src")] {
            let mut stmt = conn.prepare(&format!(
                "SELECT {COLUMNS}, g.rel, g.ts, g.by FROM edge g JOIN entity e ON e.id = g.{far}
                 WHERE g.{near} = ?1 AND (?2 IS NULL OR g.rel = ?2)
                 ORDER BY g.ts DESC, e.title LIMIT ?3"
            ))?;
            let rows = stmt.query_map(rusqlite::params![id, rel, limit as i64], |r| {
                let (_, other) = row_json(r)?;
                Ok(json!({
                    "rel": r.get::<_, String>(14)?,
                    "direction": direction,
                    "ts_ms": r.get::<_, i64>(15)?,
                    "by": r.get::<_, String>(16)?,
                    "item": other,
                }))
            })?;
            for row in rows {
                let row = row?;
                let kind = row["item"]["kind"].as_str().unwrap_or_default();
                if kinds.is_empty() || kinds.iter().any(|k| k == kind) {
                    links.push(row);
                }
            }
        }
        links.truncate(limit);
        Ok(json!({"item": item, "links": links}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit::AuditLog;
    use crate::identity::Peer;
    use crate::policy::Policy;
    use hubio_protocol::protocol::Request;
    use std::path::Path;

    struct Fixture {
        _dir: tempfile::TempDir,
        home: std::path::PathBuf,
        state: std::path::PathBuf,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let state = dir.path().join("state");
        std::fs::create_dir_all(home.join("Documents/Notes")).unwrap();
        std::fs::create_dir_all(home.join("Documents/Maths")).unwrap();
        std::fs::create_dir_all(&state).unwrap();
        std::fs::write(home.join("Documents/Notes/Riemann sums.md"), "# Riemann").unwrap();
        std::fs::write(home.join("Documents/Notes/Groceries.md"), "milk").unwrap();
        std::fs::write(home.join("Documents/Maths/exam.pdf"), "pdf").unwrap();
        Fixture {
            _dir: dir,
            home,
            state,
        }
    }

    fn core_at(f: &Fixture) -> Core {
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        core.load_components(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../components"))
            .unwrap();
        core.set_home(&f.home).unwrap();
        core.open_state(&f.state, crate::journal::DEFAULT_RETENTION)
            .unwrap();
        core
    }

    fn call(core: &mut Core, method: &str, params: Value) -> Value {
        let req: Request =
            serde_json::from_value(json!({"method": method, "params": params})).unwrap();
        let r = core.handle_as(&Peer::User, req);
        assert!(r.ok, "{method}: {:?}", r.error);
        r.result.unwrap()
    }

    fn refs(v: &Value) -> Vec<String> {
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["ref"].as_str().unwrap().to_owned())
            .collect()
    }

    fn maths(core: &mut Core) -> String {
        let hub = call(core, "create_hub", json!({"name": "Maths"}));
        let id = hub["id"].as_str().unwrap().to_owned();
        call(
            core,
            "add_to_hub",
            json!({"id": id, "member": {"kind": "note", "target": "~/Documents/Notes/Riemann sums.md"}}),
        );
        call(
            core,
            "add_to_hub",
            json!({"id": id, "member": {"kind": "file", "target": "~/Documents/Maths/exam.pdf"}}),
        );
        id
    }

    #[test]
    fn everything_in_a_hub_in_one_query() {
        let f = fixture();
        let mut core = core_at(&f);
        let hub = maths(&mut core);
        call(
            &mut core,
            "create_task",
            json!({"description": "Riemann revision sheet", "budget": 10, "hub": hub}),
        );
        // Sans texte : tout ce que le hub contient.
        let all = call(&mut core, "os_search", json!({"hub": hub}));
        let got = refs(&all);
        for wanted in [
            "note:~/Documents/Notes/Riemann sums.md",
            "file:~/Documents/Maths/exam.pdf",
            "app:org.hubio.notes",
        ] {
            assert!(got.iter().any(|r| r == wanted), "{wanted} missing: {got:?}");
        }
        assert!(!got.iter().any(|r| r.contains("Groceries")), "{got:?}");
        // Par le texte et par genre, dans tout l'OS.
        let notes = call(
            &mut core,
            "os_search",
            json!({"query": "riem", "kinds": ["note"]}),
        );
        assert_eq!(refs(&notes), ["note:~/Documents/Notes/Riemann sums.md"]);
        assert_eq!(notes["items"][0]["hubs"][0]["name"], "Maths");
        assert_eq!(notes["items"][0]["labels"]["private"], true);
        // Une note sans étiquette se trouve aussi, sans hub.
        let milk = call(&mut core, "os_search", json!({"query": "groceries"}));
        assert_eq!(refs(&milk), ["note:~/Documents/Notes/Groceries.md"]);
        assert!(milk["items"][0].get("hubs").is_none());
        // Le texte des conversations vient avec.
        let conv = call(&mut core, "os_search", json!({"query": "revision"}));
        assert_eq!(conv["conversations"].as_array().unwrap().len(), 1, "{conv}");
        // Un genre inconnu est refusé.
        let req: Request =
            serde_json::from_value(json!({"method": "os_search", "params": {"kinds": ["secret"]}}))
                .unwrap();
        assert!(!core.handle_as(&Peer::User, req).ok);
    }

    #[test]
    fn the_catalog_follows_every_change_and_survives_a_restart() {
        let f = fixture();
        let hub;
        {
            let mut core = core_at(&f);
            hub = maths(&mut core);
            let found = call(
                &mut core,
                "os_search",
                json!({"query": "maths", "kinds": ["hub"]}),
            );
            assert_eq!(refs(&found), [format!("hub:{hub}")]);
            // Renommé : l'ancien nom ne trouve plus rien.
            call(
                &mut core,
                "update_hub",
                json!({"id": hub, "name": "Analysis"}),
            );
            let old = call(
                &mut core,
                "os_search",
                json!({"query": "maths", "kinds": ["hub"]}),
            );
            assert_eq!(refs(&old), Vec::<String>::new());
            let new = call(&mut core, "os_search", json!({"query": "analysis"}));
            assert_eq!(refs(&new), [format!("hub:{hub}")]);
            // Retiré du hub : le lien part, le fichier n'est plus connu.
            call(
                &mut core,
                "remove_from_hub",
                json!({"id": hub, "member": {"kind": "file", "target": "~/Documents/Maths/exam.pdf"}}),
            );
            let all = call(&mut core, "os_search", json!({"hub": hub}));
            assert!(!refs(&all).iter().any(|r| r.contains("exam.pdf")), "{all}");
            // Une note créée hors du cœur est vue à la recherche suivante.
            std::fs::write(f.home.join("Documents/Notes/Fourier.md"), "x").unwrap();
            let fourier = call(&mut core, "os_search", json!({"query": "fourier"}));
            assert_eq!(refs(&fourier).len(), 1);
        }
        // Après un redémarrage : même catalogue, sans rien réécrire.
        let mut core = core_at(&f);
        core.refresh_catalog();
        let (items, links) = core.catalog_snapshot();
        assert_eq!(core.index.reconcile(items, links).unwrap(), 0);
        let new = call(&mut core, "os_search", json!({"query": "analysis"}));
        assert_eq!(refs(&new), [format!("hub:{hub}")]);
        // Un catalogue perdu se refait.
        drop(core);
        std::fs::remove_file(f.state.join("index.db")).unwrap();
        let mut core = core_at(&f);
        let new = call(&mut core, "os_search", json!({"query": "riemann"}));
        assert_eq!(refs(&new).len(), 1);
    }

    #[test]
    fn links_are_followed_both_ways() {
        let f = fixture();
        let mut core = core_at(&f);
        let hub = maths(&mut core);
        let of_hub = call(
            &mut core,
            "os_related",
            json!({"ref": format!("hub:{hub}")}),
        );
        assert_eq!(of_hub["item"]["title"], "Maths");
        let rels: Vec<(&str, &str)> = of_hub["links"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| {
                (
                    l["rel"].as_str().unwrap(),
                    l["item"]["ref"].as_str().unwrap(),
                )
            })
            .collect();
        assert!(
            rels.contains(&("tags", "note:~/Documents/Notes/Riemann sums.md")),
            "{rels:?}"
        );
        assert!(
            rels.contains(&("contains", "file:~/Documents/Maths/exam.pdf")),
            "{rels:?}"
        );
        // Depuis la note : le hub qui l'étiquette.
        let of_note = call(
            &mut core,
            "os_related",
            json!({"ref": "note:~/Documents/Notes/Riemann sums.md"}),
        );
        assert_eq!(of_note["links"][0]["direction"], "in");
        assert_eq!(of_note["links"][0]["item"]["ref"], format!("hub:{hub}"));
        // Par genre.
        let files = call(
            &mut core,
            "os_related",
            json!({"ref": format!("hub:{hub}"), "kinds": ["file"]}),
        );
        assert_eq!(files["links"].as_array().unwrap().len(), 1);
        let req: Request =
            serde_json::from_value(json!({"method": "os_related", "params": {"ref": "hub:none"}}))
                .unwrap();
        assert!(!core.handle_as(&Peer::User, req).ok);
    }

    #[test]
    fn agents_cannot_read_the_catalog() {
        let f = fixture();
        let mut core = core_at(&f);
        let req: Request =
            serde_json::from_value(json!({"method": "os_search", "params": {"query": "x"}}))
                .unwrap();
        let peer = Peer::Agent("org.hubio.assistant".parse().unwrap());
        assert!(!core.handle_as(&peer, req).ok);
    }
}
