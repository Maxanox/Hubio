//! Le catalogue de l'OS : **une carte de tout ce qui existe** (hubs, apps,
//! agents, services, threads, fichiers, docs) et des liens entre ces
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
//! - **Le contenu** des docs et des fichiers est à côté (`content.rs`) :
//!   chaque fichier du dossier personnel a sa ligne ici, et une recherche
//!   par le texte regarde aussi dedans.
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
use crate::hubs::{DOCS_DIR, is_doc_path};
use crate::index::{SearchIndex, fts_terms};

/// La version du schéma : une autre version refait le catalogue.
const VERSION: i64 = 3;
/// D'où vient une ligne : ce module ne touche qu'aux siennes.
const SOURCE: &str = "core";
/// Au plus 50 résultats.
pub const MAX_ITEMS: usize = 50;
/// Docs lues au plus dans le dossier des docs.
const MAX_DOCS: usize = 5000;
/// Ce qu'on garde d'un titre.
const MAX_TITLE: usize = 200;

/// Les genres du catalogue.
pub const KINDS: [&str; 9] = [
    "hub", "app", "agent", "service", "thread", "file", "doc",
    // Ce qu'une app donne à chercher (`app_index.rs`).
    "item", // The Web pages of the hubs' Web tabs (lot W4).
    "page",
];

/// Une chose de l'OS, telle que le catalogue la garde.
#[derive(Debug, Clone, Default, Hash)]
struct Item {
    /// `genre:clé` (`hub:lisbonne`, `doc:~/Documents/Docs/a.md`).
    reference: String,
    kind: &'static str,
    title: String,
    /// Du texte en plus, cherchable (la description d'un hub, ce qu'un
    /// agent sait faire). Jamais un chemin ni un identifiant : ils feraient
    /// sortir tous les docs pour « docs », tous les agents pour « hubio ».
    detail: String,
    /// `archived` (un hub), `disabled` (un composant), ou rien. Pas
    /// cherchable.
    state: &'static str,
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
    /// Par référence : l'identifiant, l'empreinte de la ligne et celle de
    /// son texte.
    known: HashMap<String, (i64, u64, u64)>,
    links: u64,
    /// La date du dossier des docs au dernier rapprochement : un doc
    /// créée, renommée ou effacée hors du cœur la change.
    docs_stamp: Option<std::time::SystemTime>,
}

fn hash_of<T: Hash>(v: &T) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}

/// L'identifiant opaque d'une chose, pour les agents : stable (il ne dépend
/// que de la référence), et il ne dit rien du nom. Seize chiffres
/// hexadécimaux ne portent pas une consigne.
pub(crate) fn handle_of(reference: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(reference.as_bytes());
    format!("x{}", &hex::encode(digest)[..16])
}

fn is_handle(id: &str) -> bool {
    id.len() == 17 && id.starts_with('x') && id[1..].bytes().all(|b| b.is_ascii_hexdigit())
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

fn doc_title(path: &str) -> String {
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
             handle TEXT NOT NULL,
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
             state TEXT NOT NULL,
             source TEXT NOT NULL,
             hash INTEGER NOT NULL,
             text_hash INTEGER NOT NULL
         );
         CREATE INDEX IF NOT EXISTS entity_kind ON entity (kind, updated_ms);
         CREATE INDEX IF NOT EXISTS entity_handle ON entity (handle);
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
        let known: HashMap<String, (i64, u64, u64)> = conn
            .prepare("SELECT ref, id, hash, text_hash FROM entity WHERE source = ?1")?
            .query_map([SOURCE], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    (
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)? as u64,
                        r.get::<_, i64>(3)? as u64,
                    ),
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
        // Un texte a été remplacé ou effacé : à effacer vraiment du fichier.
        let mut scrub = false;
        let result = (|| -> anyhow::Result<()> {
            let conn = self.conn()?;
            let tx = conn.unchecked_transaction()?;
            let mut seen: HashSet<&str> = HashSet::with_capacity(items.len());
            // Une chose neuve reçoit un identifiant : les liens qui la
            // nomment sont à écrire.
            let mut born = false;
            for item in &items {
                if !seen.insert(&item.reference) {
                    continue;
                }
                let hash = hash_of(item);
                let text_hash = hash_of(&(&item.title, &item.detail));
                let (id, same_text) = match known.get(&item.reference) {
                    Some((_, h, _)) if *h == hash => continue,
                    Some((id, _, t)) => (Some(*id), *t == text_hash),
                    None => (None, false),
                };
                tx.execute(
                    "INSERT INTO entity (id, ref, kind, title, detail, author, origin, private,
                         untrusted, scope, created_ms, updated_ms, used_ms, uses, state, source,
                         hash, text_hash, handle)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15,
                         ?16, ?17, ?18, ?19)
                     ON CONFLICT (ref) DO UPDATE SET
                         kind = excluded.kind, title = excluded.title, detail = excluded.detail,
                         author = excluded.author, origin = excluded.origin,
                         private = excluded.private, untrusted = excluded.untrusted,
                         scope = excluded.scope, created_ms = excluded.created_ms,
                         updated_ms = excluded.updated_ms, used_ms = excluded.used_ms,
                         uses = excluded.uses, state = excluded.state, source = excluded.source,
                         hash = excluded.hash, text_hash = excluded.text_hash",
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
                        item.state,
                        SOURCE,
                        hash as i64,
                        text_hash as i64,
                        handle_of(&item.reference),
                    ],
                )?;
                let id: i64 = tx.query_row(
                    "SELECT id FROM entity WHERE ref = ?1",
                    [&item.reference],
                    |r| r.get(0),
                )?;
                // Le texte n'est réécrit que s'il a changé (une date qui
                // bouge ne touche pas à FTS5).
                if !same_text {
                    if known.contains_key(&item.reference) {
                        tx.execute("DELETE FROM entity_text WHERE rowid = ?1", [id])?;
                        scrub = true;
                    } else {
                        born = true;
                    }
                    tx.execute(
                        "INSERT INTO entity_text (rowid, title, detail) VALUES (?1, ?2, ?3)",
                        rusqlite::params![id, item.title, item.detail],
                    )?;
                }
                known.insert(item.reference.clone(), (id, hash, text_hash));
                touched += 1;
            }
            let gone: Vec<String> = known
                .keys()
                .filter(|k| !seen.contains(k.as_str()))
                .cloned()
                .collect();
            for reference in &gone {
                let (id, ..) = known.remove(reference).expect("connue");
                tx.execute("DELETE FROM entity_text WHERE rowid = ?1", [id])?;
                tx.execute("DELETE FROM edge WHERE src = ?1 OR dst = ?1", [id])?;
                tx.execute("DELETE FROM entity WHERE id = ?1", [id])?;
                touched += 1;
                scrub = true;
            }
            // Les liens sont peu nombreux : réécrits ensemble quand l'un
            // d'eux change, qu'une chose a disparu ou qu'une autre est née
            // (un lien vers une chose pas encore connue n'était pas écrit).
            if links_hash != old_links || !gone.is_empty() || born {
                tx.execute("DELETE FROM edge WHERE source = ?1", [SOURCE])?;
                let mut stmt = tx.prepare(
                    "INSERT OR REPLACE INTO edge (src, rel, dst, ts, by, source)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                )?;
                for l in &links {
                    let (Some((src, ..)), Some((dst, ..))) = (known.get(&l.src), known.get(&l.dst))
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
            if scrub {
                // Le texte remplacé ne reste ni dans FTS5, ni dans le WAL
                // (comme `purge` pour les conversations).
                conn.execute_batch(
                    "INSERT INTO entity_text (entity_text) VALUES ('optimize');
                     PRAGMA wal_checkpoint(TRUNCATE);",
                )?;
            }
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

    /// Les fichiers que `content.rs` a parcourus : chemin et date.
    fn files(&mut self) -> anyhow::Result<Vec<(String, u64)>> {
        Ok(self
            .conn()?
            .prepare("SELECT path, mtime_ms FROM doc")?
            .query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as u64)))?
            .collect::<Result<_, _>>()?)
    }

    /// L'identifiant de ligne d'une chose, par sa référence (`genre:clé`)
    /// ou par son identifiant opaque.
    fn entity_id(&mut self, reference: &str) -> anyhow::Result<Option<i64>> {
        use rusqlite::OptionalExtension;
        let column = if is_handle(reference) {
            "handle"
        } else {
            "ref"
        };
        Ok(self
            .conn()?
            .query_row(
                &format!("SELECT id FROM entity WHERE {column} = ?1"),
                [reference],
                |r| r.get(0),
            )
            .optional()?)
    }
}

/// Une ligne lue de `entity`.
const COLUMNS: &str = "e.id, e.ref, e.kind, e.title, e.detail, e.author, e.origin, e.private, \
                       e.untrusted, e.scope, e.created_ms, e.updated_ms, e.used_ms, e.uses, \
                       e.state, e.handle";
/// Le nombre de colonnes de [`COLUMNS`] : la suivante porte ce numéro.
const NEXT: usize = 16;

fn row_json(r: &rusqlite::Row<'_>) -> rusqlite::Result<(i64, Value)> {
    let id: i64 = r.get(0)?;
    let labels = Labels {
        private: r.get(7)?,
        untrusted: r.get(8)?,
    };
    let kind: String = r.get(2)?;
    let mut v = json!({
        "ref": r.get::<_, String>(1)?,
        "title": r.get::<_, String>(3)?,
        "author": r.get::<_, String>(5)?,
        "origin": r.get::<_, String>(6)?,
        "labels": labels,
        "updated_ms": r.get::<_, i64>(11)?,
    });
    for (name, col) in [("detail", 4), ("state", 14)] {
        let text: String = r.get(col)?;
        if !text.is_empty() {
            v[name] = json!(text);
        }
    }
    if kind == "file" || kind == "doc" {
        v["path"] = json!(r.get::<_, String>(9)?);
    }
    v["kind"] = json!(kind);
    // L'identifiant qu'un agent reçoit (`<Item id="…"/>` dans une réponse).
    v["id"] = json!(r.get::<_, String>(15)?);
    v["scope"] = json!(r.get::<_, String>(9)?);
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
    /// Un agent cherche : dans le contenu, des mots entiers seulement, et
    /// rien de ce qui n'est pas fiable.
    pub agent: bool,
    /// Ce que l'agent d'un thread peut voir ; rien : tout.
    pub bound: Option<Bound>,
}

/// Ce que voit l'agent d'un thread (`os:task:read`) : le hub de sa tâche et
/// ce qu'il contient (pas ses autres threads : leur titre est la demande
/// d'un autre), et les fichiers que son manifeste lui laisse lire. Jamais la
/// carte entière.
#[derive(Debug, Default, Clone)]
pub(crate) struct Bound {
    /// Le hub de la tâche.
    pub hub: Option<String>,
    /// Les portées `fs:<chemin>:read` du manifeste que la politique de
    /// l'utilisateur autorise (`~`, `~/Documents`).
    pub paths: Vec<String>,
    /// Les dossiers que l'utilisateur ne laisse pas lire sans accord : rien
    /// de ce qu'ils contiennent ne sort, même rangé dans le hub.
    pub denied: Vec<String>,
}

type SqlValue = rusqlite::types::Value;

/// La condition SQL qui borne une requête sur `entity e` à ce que `bound`
/// laisse voir, et ses paramètres, numérotés à partir de `first`. `hub` :
/// la ligne du hub de la tâche.
fn bound_sql(bound: Option<&Bound>, hub: Option<i64>, first: usize) -> (String, Vec<SqlValue>) {
    let Some(bound) = bound else {
        return (String::new(), Vec::new());
    };
    let mut clauses = Vec::new();
    let mut values = Vec::new();
    if let Some(hub) = hub {
        let n = first + values.len();
        clauses.push(format!(
            "e.id = ?{n} OR e.id IN (SELECT dst FROM edge WHERE src = ?{n}
                 AND rel IN ('contains', 'tags'))"
        ));
        values.push(SqlValue::Integer(hub));
    }
    for path in &bound.paths {
        let base = path.trim_end_matches('/');
        if base == "~" {
            clauses.push("e.kind IN ('file', 'doc')".to_owned());
            continue;
        }
        let n = first + values.len();
        clauses.push(format!(
            "(e.kind IN ('file', 'doc') AND (e.scope = ?{n}
                 OR substr(e.scope, 1, length(?{m})) = ?{m}))",
            m = n + 1
        ));
        values.push(SqlValue::Text(base.to_owned()));
        values.push(SqlValue::Text(format!("{base}/")));
    }
    if clauses.is_empty() {
        return ("AND 0".to_owned(), values);
    }
    let mut sql = format!("AND ({})", clauses.join(" OR "));
    for path in &bound.denied {
        let base = path.trim_end_matches('/');
        if base == "~" {
            sql.push_str(" AND e.kind NOT IN ('file', 'doc')");
            continue;
        }
        let n = first + values.len();
        sql.push_str(&format!(
            " AND NOT (e.kind IN ('file', 'doc') AND (e.scope = ?{n}
                 OR substr(e.scope, 1, length(?{m})) = ?{m}))",
            m = n + 1
        ));
        values.push(SqlValue::Text(base.to_owned()));
        values.push(SqlValue::Text(format!("{base}/")));
    }
    (sql, values)
}

/// Les mots cherchés dans le contenu des fichiers, pour FTS5 ; rien s'il
/// n'y a pas de quoi chercher. L'utilisateur cherche par préfixes (au moins
/// deux lettres en tout). Un agent, par mots entiers d'au moins trois
/// lettres : chercher par préfixes lui ferait deviner, lettre après lettre,
/// des mots qu'il ne connaît pas, sans jamais ouvrir le fichier.
fn content_terms(query: &str, agent: bool) -> Option<String> {
    let words: Vec<&str> = query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .take(12)
        .collect();
    if agent {
        if words.is_empty() || words.iter().any(|w| w.chars().count() < 3) {
            return None;
        }
        Some(
            words
                .iter()
                .map(|w| format!("\"{w}\""))
                .collect::<Vec<_>>()
                .join(" "),
        )
    } else {
        (words.iter().map(|w| w.chars().count()).sum::<usize>() >= 2)
            .then(|| fts_terms(query).join(" "))
    }
}

/// Les mots qui ne disent rien du sujet d'un hub (« my maths hub »).
const HUB_FILLER: &[&str] = &[
    "hub", "hubs", "the", "and", "for", "mon", "mes", "des", "les", "une", "dans", "pour", "sur",
    "with", "avec", "about", "this", "that", "from",
];

/// Un mot sans majuscules ni accents, pour comparer des noms.
pub(crate) fn fold(word: &str) -> String {
    word.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à' | 'â' | 'ä' | 'á' | 'ã' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' | 'í' | 'ì' => 'i',
            'ô' | 'ö' | 'ó' | 'ò' | 'õ' => 'o',
            'û' | 'ü' | 'ù' | 'ú' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            c => c,
        })
        .collect()
}

/// Les mots d'un texte qui peuvent désigner un sujet : au moins trois
/// lettres, sans les mots de remplissage.
fn loose_words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .map(fold)
        .filter(|w| w.chars().count() >= 3 && !HUB_FILLER.contains(&w.as_str()))
        .take(12)
        .collect()
}

/// Combien de mots cherchés ressemblent à un mot de `text` : même début sur
/// quatre lettres (« mathématiques » et « maths »), ou l'un commence l'autre.
fn loose_score(wanted: &[String], text: &str) -> usize {
    let words = loose_words(text);
    wanted
        .iter()
        .filter(|q| {
            words.iter().any(|w| {
                let same = q.chars().zip(w.chars()).take_while(|(a, b)| a == b).count();
                let short = q.chars().count().min(w.chars().count());
                // « maths » et « mathématiques », pas « computer » et
                // « comptabilité » : le plus court des deux y passe presque
                // en entier.
                same == short || (same >= 4 && same + 1 >= short)
            })
        })
        .count()
}

/// The two texts share a word that says what they are about.
pub(crate) fn same_subject(a: &str, b: &str) -> bool {
    loose_score(&loose_words(a), b) > 0
}

#[cfg(test)]
mod loose_tests {
    use super::{loose_score, loose_words};

    #[test]
    fn a_name_is_matched_loosely_but_not_any_shared_start() {
        let hit = |query: &str, name: &str| loose_score(&loose_words(query), name) > 0;
        assert!(hit("mathématiques", "Maths courses"));
        assert!(hit("mon hub de maths", "Maths courses"));
        assert!(hit("math", "Mathématiques"));
        assert!(hit("cours", "Maths courses"));
        assert!(!hit("computer", "Comptabilité"));
        assert!(!hit("contact list", "Contracts"));
        assert!(!hit("my hub", "Maths courses"));
    }
}

impl Filter {
    pub(crate) fn wants(&self, kind: &str) -> bool {
        self.kinds.is_empty() || self.kinds.iter().any(|k| k == kind)
    }
}

/// Les genres de `kinds`, vérifiés, en liste SQL (`'hub', 'doc'`) ; tous
/// si `kinds` est vide. Rien de l'appelant n'entre dans le SQL : seuls les
/// noms de [`KINDS`] y passent.
fn kinds_sql(kinds: &[String]) -> String {
    KINDS
        .iter()
        .filter(|k| kinds.is_empty() || kinds.iter().any(|x| x == *k))
        .map(|k| format!("'{k}'"))
        .collect::<Vec<_>>()
        .join(", ")
}

impl Core {
    /// Tout ce que le cœur sait, mis en lignes et en liens.
    fn catalog_snapshot(&self, files: &[(String, u64)]) -> (Vec<Item>, Vec<Link>) {
        let mut items: BTreeMap<String, Item> = BTreeMap::new();
        let mut links = Vec::new();
        // Une chose vue deux fois (un doc du dossier, puis étiqueté par
        // un hub) garde sa première ligne et additionne les étiquettes :
        // rangée une fois par un agent, elle est non fiable, quel que soit
        // l'ordre.
        let put =
            |items: &mut BTreeMap<String, Item>, item: Item| match items.get_mut(&item.reference) {
                Some(known) => {
                    known.private |= item.private;
                    known.untrusted |= item.untrusted;
                }
                None => {
                    items.insert(item.reference.clone(), item);
                }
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
            // Une app générée : l'agent qui l'a écrite a choisi son nom.
            let writer = (m.kind == Kind::App && self.is_user_app(id))
                .then(|| self.app_meta(id).author)
                .flatten();
            put(
                &mut items,
                Item {
                    reference: format!("{kind}:{id}"),
                    kind,
                    title: clip(&m.name, MAX_TITLE),
                    detail: m.provides.join(" "),
                    state: if self.is_enabled(id) { "" } else { "disabled" },
                    author: match &writer {
                        Some(agent) => agent.to_string(),
                        None => origin.into(),
                    },
                    origin,
                    // Un composant venu d'ailleurs : son nom n'est pas de
                    // l'utilisateur. (Une app générée, l'utilisateur l'a
                    // demandée et en approuve les droits sous ce nom.)
                    untrusted: origin == "external",
                    scope: id.to_string(),
                    ..Item::default()
                },
            );
        }

        // Les docs du dossier des docs, étiquetés ou non.
        let docs_dir = self
            .home_dir
            .as_ref()
            .map(|h| h.join(DOCS_DIR.trim_start_matches("~/")));
        if let Some(entries) = docs_dir.and_then(|d| std::fs::read_dir(d).ok()) {
            let docs = entries.flatten().filter_map(|entry| {
                let path = format!("{DOCS_DIR}/{}", entry.file_name().to_str()?);
                let meta = entry.metadata().ok()?;
                (is_doc_path(&path) && meta.is_file()).then_some((path, meta))
            });
            for (path, meta) in docs.take(MAX_DOCS) {
                let modified = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_millis() as u64);
                let mut item = self.path_item("doc", &path, "user", modified);
                item.created_ms = 0;
                put(&mut items, item);
            }
        }

        // Les fichiers du dossier personnel (`content.rs` les a parcourus).
        for (path, modified) in files {
            let kind = if is_doc_path(path) { "doc" } else { "file" };
            let mut item = self.path_item(kind, path, "user", *modified);
            item.created_ms = 0;
            put(&mut items, item);
        }

        // Les hubs, ce qu'ils contiennent et les docs qu'ils étiquettent.
        for (id, hub) in &self.hubs.hubs {
            let href = format!("hub:{id}");
            put(
                &mut items,
                Item {
                    reference: href.clone(),
                    kind: "hub",
                    title: clip(&hub.name, MAX_TITLE),
                    detail: clip(&hub.description, 600),
                    state: if hub.archived { "archived" } else { "" },
                    author: hub.created_by.clone(),
                    origin: "user",
                    untrusted: hub.named_by_agent(),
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
                    MemberKind::File | MemberKind::Doc => {
                        let kind = if is_doc_path(&m.target) {
                            "doc"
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
            for n in &hub.docs {
                let item = self.path_item("doc", &n.path, &n.added_by, n.added_ms);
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

        // The open Web pages of the hubs (and of Home, without a hub). Their
        // titles come from the sites, and Hubio's names from those titles:
        // untrusted.
        for p in &self.web_pages.open {
            let reference = format!("page:{}", p.id);
            let group = p
                .group
                .as_ref()
                .and_then(|g| self.web_pages.groups.iter().find(|x| x.id == *g))
                .map(|g| g.name.clone())
                .unwrap_or_default();
            let site = p.sites.last().cloned().unwrap_or_default();
            put(
                &mut items,
                Item {
                    reference: reference.clone(),
                    kind: "page",
                    title: clip(
                        if p.name.is_empty() { &p.title } else { &p.name },
                        MAX_TITLE,
                    ),
                    detail: clip(&format!("{site} {} {group}", p.title), 600),
                    author: "user".into(),
                    origin: "user",
                    untrusted: true,
                    scope: p.hub.clone(),
                    created_ms: p.opened_ms,
                    updated_ms: p.used_ms,
                    used_ms: p.used_ms,
                    ..Item::default()
                },
            );
            if !p.hub.is_empty() {
                links.push(Link {
                    src: format!("hub:{}", p.hub),
                    rel: "has_page",
                    dst: reference,
                    ts: p.opened_ms,
                    by: "user".into(),
                });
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
        // Ce qui est plus vieux que la durée de conservation n'a plus de
        // texte (Settings › Privacy) : le titre d'un thread, c'est sa
        // demande.
        let cutoff = (crate::core::now_ms() as u128)
            .checked_sub(self.history.retention().as_millis())
            .map_or(0, |c| c as u64);
        for t in self.tasks.values() {
            if t.follows.is_some() || !self.is_thread(t) {
                continue;
            }
            let (more, later) = turns.get(&t.id).copied().unwrap_or_default();
            let parent = t.parent.and_then(|p| self.tasks.get(&p));
            // Le titre est écrit par la tâche qui a lancé le thread : il en
            // porte les étiquettes.
            let labels = t
                .labels
                .union(more)
                .union(parent.map(|p| p.labels).unwrap_or_default());
            let (created, updated) = self.task_times(t.id);
            let updated = updated.max(later);
            let agent_name = t
                .agent
                .as_ref()
                .and_then(|a| self.components.get(a))
                .map(|m| m.name.clone());
            let reference = format!("thread:{}", t.id);
            let title = if t.description.trim().is_empty() || updated < cutoff {
                format!("Thread {}", t.id)
            } else {
                clip(&t.description, MAX_TITLE)
            };
            // The work of a connected agent is its own.
            let by = parent
                .or(Some(t).filter(|t| self.is_connected_work(t)))
                .and_then(|p| p.agent.as_ref())
                .map_or_else(|| "hubio".to_owned(), |a| a.to_string());
            put(
                &mut items,
                Item {
                    reference: reference.clone(),
                    kind: "thread",
                    title,
                    detail: agent_name.unwrap_or_default(),
                    author: by.clone(),
                    origin: "user",
                    private: labels.private,
                    // An agent outside Hubio wrote its title and its summary,
                    // and nobody here knows what it had read.
                    untrusted: labels.untrusted || self.is_connected_work(t),
                    scope: t.hub.as_ref().map(|h| h.to_string()).unwrap_or_default(),
                    created_ms: created,
                    updated_ms: updated,
                    ..Item::default()
                },
            );
            if let Some(hub) = &t.hub {
                links.push(Link {
                    src: format!("hub:{hub}"),
                    rel: "has_thread",
                    dst: reference.clone(),
                    ts: created,
                    by: by.clone(),
                });
            }
            if let Some(agent) = &t.agent {
                links.push(Link {
                    src: format!("agent:{agent}"),
                    rel: "runs",
                    dst: reference,
                    ts: created,
                    by,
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
        (items.into_values().collect(), links)
    }

    /// Un fichier ou un doc sous `~`, avec les étiquettes de son chemin.
    /// Son chemin est sa portée ; seul son nom est cherchable.
    fn path_item(&self, kind: &'static str, path: &str, by: &str, ts: u64) -> Item {
        let labels = self.labels.of_path(path);
        Item {
            reference: format!("{kind}:{path}"),
            kind,
            title: clip(
                &if kind == "doc" {
                    doc_title(path)
                } else {
                    file_name(path).to_owned()
                },
                MAX_TITLE,
            ),
            author: by.to_owned(),
            origin: "user",
            private: labels.private,
            // Le nom d'un fichier qui existe vaut ce que vaut son chemin :
            // téléchargé, ou écrit par une tâche non fiable
            // (`labels.written`), il n'est pas de l'utilisateur ; qui l'a
            // rangé dans un hub n'a pas choisi son nom. Un chemin qui
            // n'existe pas est du texte libre de celui qui l'a rangé.
            untrusted: labels.untrusted || (by != "user" && !self.path_exists(path)),
            scope: path.to_owned(),
            created_ms: ts,
            updated_ms: ts,
            ..Item::default()
        }
    }

    fn path_exists(&self, path: &str) -> bool {
        self.home_dir.as_ref().is_some_and(|h| {
            h.join(path.trim_start_matches("~/"))
                .symlink_metadata()
                .is_ok()
        })
    }

    /// Le premier et le dernier événement d'une tâche.
    fn task_times(&self, task: u64) -> (u64, u64) {
        let events = self.events.get(&task);
        (
            events.and_then(|e| e.first()).map_or(0, |e| e.ts_ms),
            // Seeing a thread (`thread_seen`) is not activity.
            events
                .and_then(|e| e.iter().rev().find(|e| e.kind != "thread_seen"))
                .map_or(0, |e| e.ts_ms),
        )
    }

    /// Met le catalogue à jour s'il est à revoir. Une erreur ne bloque
    /// rien : le catalogue n'est qu'une vue.
    pub(crate) fn refresh_catalog(&mut self) {
        let stamp = self
            .home_dir
            .as_ref()
            .and_then(|h| std::fs::metadata(h.join(DOCS_DIR.trim_start_matches("~/"))).ok())
            .and_then(|m| m.modified().ok());
        // Le fil des fichiers a vu quelque chose changer.
        let generation = self
            .index
            .content
            .generation
            .load(std::sync::atomic::Ordering::SeqCst);
        let state = &self.index.catalog;
        if !state.dirty
            && state.loaded
            && state.docs_stamp == stamp
            && self.index.content.seen == generation
        {
            return;
        }
        self.index.catalog.docs_stamp = stamp;
        // La liste illisible : on garde le catalogue tel qu'il est (le
        // rapprocher d'une liste vide effacerait tous les fichiers).
        let files = match self.index.files() {
            Ok(files) => files,
            Err(e) => {
                eprintln!("hubiod: files not listed, catalog kept as it is: {e:#}");
                return;
            }
        };
        let (items, links) = self.catalog_snapshot(&files);
        match self.index.reconcile(items, links) {
            Ok(_) => {
                self.index.catalog.dirty = false;
                self.index.content.seen = generation;
                // Ce qu'a donné une app qui n'est plus là part avec elle.
                if let Err(e) = self.drop_orphan_items() {
                    eprintln!("hubiod: items of removed apps not dropped: {e:#}");
                }
            }
            Err(e) => eprintln!("hubiod: catalog not brought up to date: {e:#}"),
        }
    }

    /// Rapproche le catalogue tout de suite : au démarrage et quand la
    /// durée de conservation change, pour que le titre d'un thread trop
    /// vieux quitte la base sans attendre une recherche.
    pub(crate) fn refresh_catalog_now(&mut self) {
        self.index.catalog.dirty = true;
        self.refresh_catalog();
    }

    /// Les hubs (non archivés) liés à chaque chose de `ids` : `[{id, name}]`.
    fn hubs_of(&mut self, ids: &[i64]) -> anyhow::Result<HashMap<i64, Vec<Value>>> {
        let mut out: HashMap<i64, Vec<Value>> = HashMap::new();
        let conn = self.index.conn()?;
        let mut stmt = conn.prepare(
            "SELECT h.ref, h.title, h.untrusted, h.handle FROM edge g JOIN entity h ON h.id = g.src
             WHERE g.dst = ?1 AND h.kind = 'hub' AND h.state = '' ORDER BY g.ts",
        )?;
        for id in ids {
            let hubs: Vec<Value> = stmt
                .query_map([id], |r| {
                    let reference: String = r.get(0)?;
                    Ok(json!({
                        "id": reference.strip_prefix("hub:").unwrap_or(&reference),
                        "name": r.get::<_, String>(1)?,
                        "untrusted": r.get::<_, bool>(2)?,
                        "handle": r.get::<_, String>(3)?,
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
    /// texte, les plus récentes ; filtrées par genre et par hub. Un hub
    /// archivé n'en sort pas.
    pub(crate) fn catalog_find(
        &mut self,
        query: &str,
        filter: &Filter,
        limit: usize,
    ) -> anyhow::Result<Vec<Value>> {
        self.refresh_catalog();
        let terms = fts_terms(query);
        // Du texte, mais aucun mot (« ?? ») : rien ne correspond.
        if terms.is_empty() && !query.trim().is_empty() {
            return Ok(Vec::new());
        }
        let hub = match &filter.hub {
            // Le hub par son identifiant, ou par l'identifiant opaque que le
            // catalogue rend à un agent.
            Some(h) => {
                let by_slug = self.index.entity_id(&format!("hub:{h}"))?;
                let found = match by_slug {
                    Some(id) => Some(id),
                    None if is_handle(h) => self.index.entity_id(h)?,
                    None => None,
                };
                let is_hub = |index: &mut SearchIndex, id: i64| -> anyhow::Result<bool> {
                    Ok(index.conn()?.query_row(
                        "SELECT kind = 'hub' FROM entity WHERE id = ?1",
                        [id],
                        |r| r.get(0),
                    )?)
                };
                match found {
                    Some(id) if is_hub(&mut self.index, id)? => Some(id),
                    _ => anyhow::bail!("unknown hub: {h}"),
                }
            }
            None => None,
        };
        let kinds = kinds_sql(&filter.kinds);
        if kinds.is_empty() {
            return Ok(Vec::new());
        }
        let hub_sql = if hub.is_some() {
            "AND e.id IN (SELECT dst FROM edge WHERE src = ?2)"
        } else {
            "AND ?2 IS NULL"
        };
        let own_hub = match filter.bound.as_ref().and_then(|b| b.hub.as_ref()) {
            Some(h) => self.index.entity_id(&format!("hub:{h}"))?,
            None => None,
        };
        // L'agent d'un thread ne filtre que par son hub : un autre n'existe
        // pas pour lui (même réponse que pour un hub inconnu).
        if let (Some(_), Some(asked)) = (&filter.bound, hub)
            && Some(asked) != own_hub
        {
            anyhow::bail!("unknown hub: {}", filter.hub.as_deref().unwrap_or_default());
        }
        // Ce qu'une app a donné ne sort pour un agent que s'il le demande
        // (des milliers de choses bavardes rempliraient ses résultats).
        // The same for the Web pages of the hubs (lot W4): hundreds of
        // untrusted titles would push out notes, files and threads.
        let items_sql = match (
            filter.agent && !filter.kinds.iter().any(|k| k == "item"),
            filter.agent && !filter.kinds.iter().any(|k| k == "page"),
        ) {
            (true, true) => "AND e.kind NOT IN ('item', 'page')",
            (true, false) => "AND e.kind != 'item'",
            (false, true) => "AND e.kind != 'page'",
            (false, false) => "",
        };
        let (bound, extra) = bound_sql(filter.bound.as_ref(), own_hub, 4);
        // Un thread voit qu'un hub existe (son nom, sa description), jamais
        // ce qu'il contient : sans cela il répond « ce hub n'existe pas » à
        // l'utilisateur qui lui en parle (décision 41).
        let bound = if filter.bound.is_some() {
            // Pas un hub au nom non fiable : il le devinerait par préfixes.
            format!("AND ((e.kind = 'hub' AND e.untrusted = 0) OR (1 {bound}))")
        } else {
            bound
        };
        let keep =
            format!("e.kind IN ({kinds}) AND e.state != 'archived' {hub_sql} {items_sql} {bound}");
        // `?1` le texte, `?2` le hub demandé, `?3` la limite, puis la borne.
        let params = |text: Option<String>, limit: usize| {
            let mut all = vec![
                text.map_or(SqlValue::Null, SqlValue::Text),
                hub.map_or(SqlValue::Null, SqlValue::Integer),
                SqlValue::Integer(limit as i64),
            ];
            all.extend(extra.iter().cloned());
            rusqlite::params_from_iter(all)
        };
        let conn = self.index.conn()?;
        let rows: Vec<(i64, Value)> = if terms.is_empty() {
            conn.prepare(&format!(
                "SELECT {COLUMNS} FROM entity e
                 WHERE ?1 IS NULL AND {keep}
                 ORDER BY max(e.updated_ms, e.used_ms) DESC, e.title LIMIT ?3"
            ))?
            .query_map(params(None, limit), row_json)?
            .collect::<Result<_, _>>()?
        } else {
            // FTS5 d'abord (CROSS JOIN impose l'ordre : sinon SQLite
            // parcourt `entity` et interroge FTS5 à chaque ligne). Le titre
            // compte bien plus que le détail.
            conn.prepare(&format!(
                "SELECT {COLUMNS} FROM entity_text CROSS JOIN entity e ON e.id = entity_text.rowid
                 WHERE entity_text MATCH ?1 AND {keep}
                 ORDER BY bm25(entity_text, 8.0, 1.0), e.title LIMIT ?3"
            ))?
            .query_map(params(Some(terms.join(" ")), limit), row_json)?
            .collect::<Result<_, _>>()?
        };
        let mut rows = rows;
        // Les hubs dont le nom ressemble à ce qui est cherché passent
        // sortent aussi : « mathématiques » ou « hub de maths » trouvent
        // « Maths courses », que les préfixes de FTS5 ne trouvent pas.
        if !terms.is_empty() && hub.is_none() && filter.wants("hub") {
            let wanted = loose_words(query);
            let mut close: Vec<(usize, i64, Value)> = Vec::new();
            if !wanted.is_empty() {
                let mut stmt = conn.prepare(&format!(
                    "SELECT {COLUMNS} FROM entity e
                     WHERE e.kind = 'hub' AND e.state != 'archived'
                     ORDER BY max(e.updated_ms, e.used_ms) DESC, e.title LIMIT 200"
                ))?;
                for row in stmt.query_map([], row_json)? {
                    let (id, v) = row?;
                    // Un agent ne devine rien du nom qu'il ne reçoit pas.
                    if filter.agent && v["labels"]["untrusted"] == true {
                        continue;
                    }
                    let text = format!(
                        "{} {}",
                        v["title"].as_str().unwrap_or_default(),
                        v["detail"].as_str().unwrap_or_default()
                    );
                    let score = loose_score(&wanted, &text);
                    if score > 0 && !rows.iter().any(|(known, _)| *known == id) {
                        close.push((score, id, v));
                    }
                }
            }
            close.sort_by_key(|c| std::cmp::Reverse(c.0));
            close.truncate(limit.min(5));
            let mut close: Vec<(i64, Value)> =
                close.into_iter().map(|(_, id, v)| (id, v)).collect();
            // Devant quand ce sont des hubs qu'on cherche ; sinon après ce
            // qui correspond exactement, sans rien en chasser.
            if filter.kinds.iter().any(|k| k == "hub") {
                close.append(&mut rows);
                close.truncate(limit);
                rows = close;
            } else {
                close.truncate(limit.saturating_sub(rows.len()));
                rows.append(&mut close);
            }
        }
        // Ce qui correspond par son contenu (docs et fichiers texte), après
        // ce qui correspond par son nom ; au plus la moitié des résultats si
        // les noms suffisent à les remplir.
        if let Some(matched) = content_terms(query, filter.agent) {
            // Un agent n'apprend rien du contenu de ce qui n'est pas fiable.
            let trusted = if filter.agent {
                "AND e.untrusted = 0"
            } else {
                ""
            };
            // Les meilleurs d'abord, sans extrait (snippet() serait calculé
            // pour chaque texte qui correspond avant la limite) ; une chose
            // déjà trouvée par son nom n'est pas reprise.
            let named: HashSet<i64> = rows.iter().map(|(id, _)| *id).collect();
            let mut inside: Vec<(i64, i64, Value)> = Vec::new();
            {
                let mut stmt = conn.prepare(&format!(
                    "SELECT {COLUMNS}, d.id
                     FROM doc_text CROSS JOIN doc d ON d.id = doc_text.rowid
                     CROSS JOIN entity e ON e.ref IN ('doc:' || d.path, 'file:' || d.path)
                     WHERE doc_text MATCH ?1 AND {keep} {trusted}
                     ORDER BY doc_text.rank, e.title LIMIT ?3"
                ))?;
                let found = stmt.query_map(
                    params(Some(matched.clone()), limit + named.len() + 8),
                    |r| {
                        let (id, v) = row_json(r)?;
                        Ok((id, r.get::<_, i64>(NEXT)?, v))
                    },
                )?;
                let mut docs: HashSet<i64> = HashSet::new();
                for row in found {
                    let (id, doc, v) = row?;
                    // Un fichier connu comme doc et comme fichier : une fois.
                    if !named.contains(&id) && docs.insert(doc) && inside.len() < limit {
                        inside.push((id, doc, v));
                    }
                }
            }
            rows.truncate(limit - inside.len().min(limit / 2));
            let room = limit - rows.len();
            let mut snippet = conn.prepare(
                "SELECT snippet(doc_text, 0, '', '', '…', 16) FROM doc_text
                 WHERE doc_text MATCH ?1 AND rowid = ?2",
            )?;
            for (id, doc, mut v) in inside.into_iter().take(room) {
                v["match"] = json!("content");
                // L'extrait est pour l'utilisateur : un agent ouvre la chose.
                if !filter.agent {
                    let text: String = snippet
                        .query_row(rusqlite::params![matched, doc], |r| r.get(0))
                        .unwrap_or_default();
                    v["snippet"] = json!(clip(&text, 240));
                }
                rows.push((id, v));
            }
        }
        let ids: Vec<i64> = rows.iter().map(|(id, _)| *id).collect();
        let mut hubs = self.hubs_of(&ids)?;
        // L'agent d'un thread ne voit que son hub parmi ceux d'une chose.
        let own = filter.bound.as_ref().map(|b| b.hub.clone());
        Ok(rows
            .into_iter()
            .map(|(id, mut v)| {
                if let Some(mut h) = hubs.remove(&id) {
                    if let Some(own) = &own {
                        h.retain(|x| x["id"].as_str() == own.as_deref());
                    }
                    if !h.is_empty() {
                        v["hubs"] = json!(h);
                    }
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
        let filter = Filter {
            kinds,
            hub,
            agent: false,
            bound: None,
        };
        let items = self.catalog_find(query, &filter, limit)?;
        let conversations = if filter.wants("conversation") && !query.trim().is_empty() {
            // Le hub filtre avant la limite : on demande tout ce que
            // l'index rend.
            let wide = if filter.hub.is_some() {
                crate::index::MAX_HITS
            } else {
                limit
            };
            let mut found = self.search(query, Some(wide))?;
            if let Some(list) = found.as_array_mut() {
                if let Some(hub) = &filter.hub {
                    list.retain(|h| h["hub"].as_str() == Some(hub.as_str()));
                }
                list.truncate(limit);
            }
            found
        } else {
            json!([])
        };
        Ok(json!({"items": items, "conversations": conversations}))
    }

    /// Une chose du catalogue, par sa référence ou son identifiant opaque.
    pub(crate) fn catalog_item(&mut self, id: &str) -> anyhow::Result<Value> {
        // The page in a visit is nowhere in the catalogue (nothing of it is
        // kept): what it showed is given while it is fresh.
        if id == crate::web_pages::VISIT {
            anyhow::ensure!(self.visit_text().is_some(), "{id} is gone");
            return Ok(
                json!({"id": id, "ref": id, "kind": "page", "scope": "", "origin": "user",
                             "labels": {"untrusted": true}}),
            );
        }
        self.refresh_catalog();
        let Some(row) = self.index.entity_id(id)? else {
            anyhow::bail!("nothing is known as {id}: use an id returned by os_search");
        };
        Ok(self.index.conn()?.query_row(
            &format!("SELECT {COLUMNS} FROM entity e WHERE e.id = ?1"),
            [row],
            |r| row_json(r).map(|(_, v)| v),
        )?)
    }

    /// Vrai si `bound` laisse voir la chose `id` (référence ou identifiant
    /// opaque).
    pub(crate) fn catalog_sees(&mut self, bound: &Bound, id: &str) -> anyhow::Result<bool> {
        self.refresh_catalog();
        let Some(row) = self.index.entity_id(id)? else {
            return Ok(false);
        };
        let own_hub = match &bound.hub {
            Some(h) => self.index.entity_id(&format!("hub:{h}"))?,
            None => None,
        };
        let (sql, extra) = bound_sql(Some(bound), own_hub, 2);
        let mut all = vec![SqlValue::Integer(row)];
        all.extend(extra);
        Ok(self.index.conn()?.query_row(
            &format!("SELECT count(*) FROM entity e WHERE e.id = ?1 {sql}"),
            rusqlite::params_from_iter(all),
            |r| r.get::<_, i64>(0),
        )? > 0)
    }

    /// `os_related` : ce qui est lié à une chose, dans les deux sens. Chaque
    /// lien : `rel`, `direction` (`out` : de la chose vers l'autre ; `in` :
    /// de l'autre vers elle), `ts_ms`, `by`, et l'autre chose (`item`), les
    /// plus récents d'abord.
    pub(crate) fn os_related(
        &mut self,
        reference: &str,
        rel: Option<String>,
        kinds: Vec<String>,
        limit: Option<usize>,
        bound: Option<&Bound>,
    ) -> anyhow::Result<Value> {
        for k in &kinds {
            anyhow::ensure!(
                KINDS.contains(&k.as_str()),
                "unknown kind: {k} (one of {})",
                KINDS.join(", ")
            );
        }
        // Ce que l'appelant ne voit pas n'existe pas pour lui.
        if let Some(b) = bound
            && !self.catalog_sees(b, reference)?
        {
            anyhow::bail!("nothing is known as {reference}");
        }
        let own_hub = match bound.and_then(|b| b.hub.as_ref()) {
            Some(h) => self.index.entity_id(&format!("hub:{h}"))?,
            None => None,
        };
        let (bound_sql, extra) = bound_sql(bound, own_hub, 4);
        self.refresh_catalog();
        let limit = limit.unwrap_or(MAX_ITEMS).clamp(1, 200);
        let Some(id) = self.index.entity_id(reference)? else {
            anyhow::bail!("nothing is known as {reference}");
        };
        let kinds = kinds_sql(&kinds);
        let conn = self.index.conn()?;
        let item = conn.query_row(
            &format!("SELECT {COLUMNS} FROM entity e WHERE e.id = ?1"),
            [id],
            |r| row_json(r).map(|(_, v)| v),
        )?;
        let mut links: Vec<(i64, Value)> = Vec::new();
        for (direction, near, far) in [("out", "src", "dst"), ("in", "dst", "src")] {
            let mut stmt = conn.prepare(&format!(
                "SELECT {COLUMNS}, g.rel, g.ts, g.by FROM edge g JOIN entity e ON e.id = g.{far}
                 WHERE g.{near} = ?1 AND (?2 IS NULL OR g.rel = ?2) AND e.kind IN ({kinds})
                 {bound_sql}
                 ORDER BY g.ts DESC, e.title LIMIT ?3"
            ))?;
            let mut all = vec![
                SqlValue::Integer(id),
                rel.clone().map_or(SqlValue::Null, SqlValue::Text),
                SqlValue::Integer(limit as i64),
            ];
            all.extend(extra.iter().cloned());
            let rows = stmt.query_map(rusqlite::params_from_iter(all), |r| {
                let (_, other) = row_json(r)?;
                let ts: i64 = r.get(NEXT + 1)?;
                Ok((
                    ts,
                    json!({
                        "rel": r.get::<_, String>(NEXT)?,
                        "direction": direction,
                        "ts_ms": ts,
                        "by": r.get::<_, String>(NEXT + 2)?,
                        "item": other,
                    }),
                ))
            })?;
            for row in rows {
                links.push(row?);
            }
        }
        // Les deux sens ensemble, les plus récents d'abord.
        links.sort_by_key(|(ts, _)| std::cmp::Reverse(*ts));
        links.truncate(limit);
        let links: Vec<Value> = links.into_iter().map(|(_, v)| v).collect();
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
        std::fs::create_dir_all(home.join("Documents/Docs")).unwrap();
        std::fs::create_dir_all(home.join("Documents/Maths")).unwrap();
        std::fs::create_dir_all(&state).unwrap();
        std::fs::write(home.join("Documents/Docs/Riemann sums.md"), "# Riemann").unwrap();
        std::fs::write(home.join("Documents/Docs/Groceries.md"), "milk").unwrap();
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
            json!({"id": id, "member": {"kind": "doc", "target": "~/Documents/Docs/Riemann sums.md"}}),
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
            "doc:~/Documents/Docs/Riemann sums.md",
            "file:~/Documents/Maths/exam.pdf",
            "app:org.hubio.docs",
        ] {
            assert!(got.iter().any(|r| r == wanted), "{wanted} missing: {got:?}");
        }
        assert!(!got.iter().any(|r| r.contains("Groceries")), "{got:?}");
        // Par le texte et par genre, dans tout l'OS.
        let docs = call(
            &mut core,
            "os_search",
            json!({"query": "riem", "kinds": ["doc"]}),
        );
        assert_eq!(refs(&docs), ["doc:~/Documents/Docs/Riemann sums.md"]);
        assert_eq!(docs["items"][0]["hubs"][0]["name"], "Maths");
        assert_eq!(docs["items"][0]["labels"]["private"], true);
        // Un doc sans étiquette se trouve aussi, sans hub.
        let milk = call(&mut core, "os_search", json!({"query": "groceries"}));
        assert_eq!(refs(&milk), ["doc:~/Documents/Docs/Groceries.md"]);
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
            // Un doc créé hors du cœur est vue à la recherche suivante.
            std::fs::write(f.home.join("Documents/Docs/Fourier.md"), "x").unwrap();
            let fourier = call(&mut core, "os_search", json!({"query": "fourier"}));
            assert_eq!(refs(&fourier).len(), 1);
        }
        // Après un redémarrage : même catalogue, sans rien réécrire.
        let mut core = core_at(&f);
        core.refresh_catalog();
        let (items, links) = core.catalog_snapshot(&[]);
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
            rels.contains(&("tags", "doc:~/Documents/Docs/Riemann sums.md")),
            "{rels:?}"
        );
        assert!(
            rels.contains(&("contains", "file:~/Documents/Maths/exam.pdf")),
            "{rels:?}"
        );
        // Depuis le doc : le hub qui l'étiquette.
        let of_doc = call(
            &mut core,
            "os_related",
            json!({"ref": "doc:~/Documents/Docs/Riemann sums.md"}),
        );
        assert_eq!(of_doc["links"][0]["direction"], "in");
        assert_eq!(of_doc["links"][0]["item"]["ref"], format!("hub:{hub}"));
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
    fn only_names_match_and_archived_hubs_stay_out() {
        let f = fixture();
        let mut core = core_at(&f);
        let hub = maths(&mut core);
        // Ni le chemin ni l'identifiant ne sont cherchables.
        for word in ["docs", "documents", "md", "org", "??", "--"] {
            let found = call(
                &mut core,
                "os_search",
                json!({"query": word, "kinds": ["doc", "file"]}),
            );
            assert_eq!(refs(&found), Vec::<String>::new(), "{word}");
        }
        let org = call(
            &mut core,
            "os_search",
            json!({"query": "org", "kinds": ["agent", "app"]}),
        );
        assert_eq!(refs(&org), Vec::<String>::new());
        // Le chemin reste rendu.
        let doc = call(&mut core, "os_search", json!({"query": "riemann"}));
        assert_eq!(doc["items"][0]["path"], "~/Documents/Docs/Riemann sums.md");
        // Archivé : ni le hub, ni son nom sur ses docs.
        call(
            &mut core,
            "update_hub",
            json!({"id": hub, "archived": true}),
        );
        let found = call(&mut core, "os_search", json!({"query": "maths"}));
        assert_eq!(refs(&found), Vec::<String>::new());
        let doc = call(&mut core, "os_search", json!({"query": "riemann"}));
        assert!(doc["items"][0].get("hubs").is_none(), "{doc}");
    }

    #[test]
    fn a_link_is_written_when_its_end_appears_later() {
        let mut index = SearchIndex::default();
        let item = |reference: &str, kind: &'static str| Item {
            reference: reference.into(),
            kind,
            title: reference.into(),
            ..Item::default()
        };
        let link = || Link {
            src: "hub:h".into(),
            rel: "contains",
            dst: "app:x".into(),
            ts: 1,
            by: "user".into(),
        };
        let edges = |index: &mut SearchIndex| -> i64 {
            index
                .conn()
                .unwrap()
                .query_row("SELECT count(*) FROM edge", [], |r| r.get(0))
                .unwrap()
        };
        index
            .reconcile(vec![item("hub:h", "hub")], vec![link()])
            .unwrap();
        assert_eq!(edges(&mut index), 0);
        let both = || vec![item("hub:h", "hub"), item("app:x", "app")];
        index.reconcile(both(), vec![link()]).unwrap();
        assert_eq!(edges(&mut index), 1);
        // Parti puis revenu.
        index
            .reconcile(vec![item("hub:h", "hub")], vec![link()])
            .unwrap();
        assert_eq!(edges(&mut index), 0);
        index.reconcile(both(), vec![link()]).unwrap();
        assert_eq!(edges(&mut index), 1);
    }

    #[test]
    fn a_thread_title_leaves_the_file_with_its_conversation() {
        let f = fixture();
        let mut core = core_at(&f);
        core.open_settings(f.state.join("settings.json")).unwrap();
        let parent = call(
            &mut core,
            "create_task",
            json!({"description": "ask", "budget": 10, "agent": "org.hubio.assistant"}),
        );
        let parent = parent["id"].as_u64().unwrap();
        let hubio = Peer::Agent("org.hubio.assistant".parse().unwrap());
        let req: Request = serde_json::from_value(json!({"method": "call_tool", "params": {
            "task": parent, "op": "1", "name": "task_delegate", "reason": "test",
            "arguments": {"agent": "org.hubio.general-agent", "description": "Zanzibarsecret diagnosis letter"},
        }}))
        .unwrap();
        let r = core.handle_as(&hubio, req);
        assert!(r.ok, "{:?}", r.error);
        let thread = core.tasks.keys().copied().max().unwrap();
        assert_ne!(thread, parent);
        let found = call(
            &mut core,
            "os_search",
            json!({"query": "zanzibarsecret", "kinds": ["thread"]}),
        );
        assert_eq!(refs(&found), [format!("thread:{thread}")]);
        // Tout est plus vieux qu'une conservation nulle : simulé en datant
        // les événements du thread d'il y a deux jours.
        for e in core.events.get_mut(&thread).unwrap() {
            e.ts_ms -= 2 * 86_400_000;
        }
        core.index
            .conn()
            .unwrap()
            .execute("UPDATE search SET ts = ts - 2 * 86400000", [])
            .unwrap();
        call(
            &mut core,
            "set_settings",
            json!({"history": {"keep_days": 1}}),
        );
        let found = call(
            &mut core,
            "os_search",
            json!({"query": "zanzibarsecret", "kinds": ["thread"]}),
        );
        assert_eq!(refs(&found), Vec::<String>::new());
        let mut raw = std::fs::read(f.state.join("index.db")).unwrap();
        raw.extend(std::fs::read(f.state.join("index.db-wal")).unwrap_or_default());
        let needle = b"Zanzibarsecret";
        assert!(!raw.windows(needle.len()).any(|w| w == needle));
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
