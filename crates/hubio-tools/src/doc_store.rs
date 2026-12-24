//! La base des documents : des blocs à identifiants stables, gardés par le
//! cœur (`<état>/docs.db`, décision 50).
//!
//! Un document reste aussi un fichier Markdown à son chemin (les hubs, la
//! recherche, l'app Docs et l'utilisateur le lisent là). La base garde, pour
//! chaque document :
//!
//! - **ses blocs, chacun avec un identifiant qui ne change plus** : un bloc
//!   modifié (par un agent ou par l'utilisateur) garde le sien ; seul un
//!   bloc neuf en reçoit un. De quoi accrocher plus tard un commentaire, une
//!   section « en attente », un surlignage ;
//! - **ses versions** (les [`KEEP_VERSIONS`] dernières), avec qui les a
//!   faites : un agent (sa tâche) ou un changement venu d'ailleurs.
//!
//! Le fichier est rapproché de la base à chaque lecture (`sync`) : s'il a
//! changé hors des outils (l'utilisateur dans Docs, un autre programme),
//! ses blocs sont mis en regard des blocs connus ([`reconcile`]) pour garder
//! les identifiants de ce qui n'a pas bougé ou a été retouché sur place.
//! Un fichier déplacé ou renommé est retrouvé par son contenu.
//!
//! La base sait aussi ce que chaque tâche a lu (`see`, en mémoire) : un
//! agent ne remplace ni ne supprime un bloc qu'il n'a pas lu tel qu'il est
//! maintenant. C'est ce qui garde « l'utilisateur gagne » maintenant que les
//! identifiants ne viennent plus du contenu.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Mutex;

use rusqlite::{Connection, OptionalExtension, params};

/// What the user writes in Docs is saved line by line. The last version of
/// each of these times stands for the others, by the clock: writing for an hour
/// leaves more than its last version.
const WRITING_MS: u64 = 5 * 60 * 1000;
/// Its author, in the base only: it is the user everywhere else.
const WRITING: &str = "writing";
/// Versions gardées par document.
pub const KEEP_VERSIONS: i64 = 50;
/// Un document retrouvé par son contenu après un déplacement : au moins
/// autant de caractères (un doc vide ou un gabarit court ne suffit pas).
const MIN_REBIND: usize = 64;
/// Tâches dont on garde ce qu'elles ont lu (en mémoire seulement).
const SEEN_TASKS: usize = 512;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS doc(
    doc TEXT PRIMARY KEY,
    path TEXT NOT NULL UNIQUE,
    digest TEXT NOT NULL,
    lead TEXT NOT NULL DEFAULT '',
    rev INTEGER NOT NULL,
    created_ms INTEGER NOT NULL,
    updated_ms INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS doc_digest ON doc(digest);
CREATE TABLE IF NOT EXISTS block(
    doc TEXT NOT NULL,
    pos INTEGER NOT NULL,
    id TEXT NOT NULL,
    raw TEXT NOT NULL,
    sep TEXT NOT NULL,
    rev INTEGER NOT NULL,
    PRIMARY KEY(doc, pos)
);
CREATE TABLE IF NOT EXISTS meta(
    doc TEXT NOT NULL,
    key TEXT NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY(doc, key)
);
CREATE TABLE IF NOT EXISTS version(
    doc TEXT NOT NULL,
    rev INTEGER NOT NULL,
    ts_ms INTEGER NOT NULL,
    author TEXT NOT NULL,
    task INTEGER,
    text TEXT NOT NULL,
    PRIMARY KEY(doc, rev)
);
";

/// Un bloc tel que la base le garde : son identifiant, son texte, les
/// lignes vides qui le suivent, la version où il a changé pour la dernière
/// fois.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredBlock {
    pub id: String,
    pub raw: String,
    pub sep: String,
    pub rev: i64,
    /// Qui l'a changé en dernier (`import`, `outside`, `agent`, `user`),
    /// gardé avec le bloc : les versions, elles, finissent par partir.
    pub author: String,
    pub task: Option<u64>,
}

/// Qui a fait une version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Author {
    /// Le document entre dans la base (première lecture, import des docs).
    Import,
    /// Le fichier a changé hors des outils : l'utilisateur, une app.
    Outside,
    /// Un agent, par `doc_edit`, pour cette tâche.
    Task(u64),
    /// L'utilisateur, dans une app qui écrit par blocs (Docs).
    User,
    /// The same, line by line while writing: the versions of a few minutes
    /// count as one in the history (`Version::writing`).
    Writing,
}

impl Author {
    fn name(self) -> &'static str {
        match self {
            Author::Import => "import",
            Author::Outside => "outside",
            Author::Task(_) => "agent",
            Author::User => "user",
            Author::Writing => WRITING,
        }
    }
    fn task(self) -> Option<i64> {
        match self {
            Author::Task(t) => Some(t as i64),
            _ => None,
        }
    }
}

/// Une version d'un document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub rev: i64,
    pub ts_ms: u64,
    pub author: String,
    pub task: Option<u64>,
    pub text: String,
    /// Les identifiants de ses blocs, dans l'ordre (versions écrites depuis
    /// qu'on les garde) : pour suivre un bloc d'une version à l'autre sans
    /// deviner d'après le texte.
    pub ids: Option<Vec<String>>,
}

/// Le document tel qu'il était à une version passée ([`DocStore::since`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Since {
    pub text: String,
    /// Les identifiants de ses blocs, s'ils ont été gardés.
    pub ids: Option<Vec<String>>,
    /// Les versions d'après, la plus ancienne d'abord.
    pub later: Vec<Version>,
}

pub struct DocStore {
    conn: Mutex<Connection>,
    /// Le dossier personnel, pour savoir si l'ancien chemin d'un document
    /// existe encore (un fichier déplacé est retrouvé par son contenu).
    home: Option<PathBuf>,
    /// Ce que chaque tâche a lu : (tâche, chemin) → identifiant → empreinte.
    seen: Mutex<BTreeMap<(u64, String), BTreeMap<String, String>>>,
    counter: std::sync::atomic::AtomicU64,
    /// Les chemins en cours de lecture ou d'écriture ([`DocStore::hold`]).
    busy: Mutex<BTreeSet<String>>,
    freed: std::sync::Condvar,
}

impl std::fmt::Debug for DocStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DocStore")
            .field("home", &self.home)
            .finish()
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// L'empreinte d'un bloc pour savoir s'il a changé (sans les espaces de fin).
pub fn block_digest(raw: &str) -> String {
    crate::doc::digest(raw.trim_end())
}

/// Met les blocs d'un nouveau texte (`new`) en regard des blocs connus
/// (`old`, identifiant et texte) : rend, pour chaque nouveau bloc,
/// l'identifiant qu'il garde, ou `None` pour un bloc neuf.
///
/// D'abord ce qui est identique, dans l'ordre (plus longue sous-suite
/// commune) ; puis, entre deux blocs identiques, les blocs changés sont
/// appariés dans l'ordre : un paragraphe retouché sur place garde son
/// identifiant. Chaque ancien identifiant sert au plus une fois.
pub fn reconcile(old: &[(String, String)], new: &[&str]) -> Vec<Option<String>> {
    let same = |o: usize, n: usize| old[o].1.trim_end() == new[n].trim_end();
    let (n_old, n_new) = (old.len(), new.len());
    // Début et fin communs, sans tableau.
    let mut head = 0;
    while head < n_old && head < n_new && same(head, head) {
        head += 1;
    }
    let mut tail = 0;
    while tail < n_old - head && tail < n_new - head && same(n_old - 1 - tail, n_new - 1 - tail) {
        tail += 1;
    }
    let (o0, o1, n0, n1) = (head, n_old - tail, head, n_new - tail);
    // Les paires identiques (ancien, nouveau), dans l'ordre.
    let mut pairs: Vec<(usize, usize)> = (0..head).map(|i| (i, i)).collect();
    let (a, b) = (o1 - o0, n1 - n0);
    if a > 0 && b > 0 && a.saturating_mul(b) <= 4_000_000 {
        // Plus longue sous-suite commune du milieu.
        let mut t = vec![vec![0u32; b + 1]; a + 1];
        for i in (0..a).rev() {
            for j in (0..b).rev() {
                t[i][j] = if same(o0 + i, n0 + j) {
                    t[i + 1][j + 1] + 1
                } else {
                    t[i + 1][j].max(t[i][j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < a && j < b {
            if same(o0 + i, n0 + j) {
                pairs.push((o0 + i, n0 + j));
                i += 1;
                j += 1;
            } else if t[i + 1][j] >= t[i][j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    pairs.extend((0..tail).map(|k| (o1 + k, n1 + k)));
    let mut out: Vec<Option<String>> = vec![None; n_new];
    // Entre deux paires : les blocs changés, appariés dans l'ordre.
    let mut prev = (0usize, 0usize);
    let mut bounds = pairs.clone();
    bounds.push((n_old, n_new));
    for (po, pn) in bounds {
        let olds = prev.0..po;
        let news = prev.1..pn;
        for (o, n) in olds.zip(news) {
            out[n] = Some(old[o].0.clone());
        }
        if po < n_old && pn < n_new {
            out[pn] = Some(old[po].0.clone());
        }
        prev = (po + 1, pn + 1);
    }
    // Un bloc déplacé tel quel garde aussi le sien.
    let used: BTreeSet<String> = out.iter().flatten().cloned().collect();
    let mut free: BTreeMap<&str, std::collections::VecDeque<usize>> = BTreeMap::new();
    for (o, (id, raw)) in old.iter().enumerate() {
        if !used.contains(id) {
            free.entry(raw.trim_end()).or_default().push_back(o);
        }
    }
    for (n, slot) in out.iter_mut().enumerate() {
        if slot.is_none()
            && let Some(o) = free.get_mut(new[n].trim_end()).and_then(|q| q.pop_front())
        {
            *slot = Some(old[o].0.clone());
        }
    }
    out
}

impl DocStore {
    /// Ouvre (ou crée) la base ; `None` : en mémoire (essais).
    pub fn open(path: Option<PathBuf>, home: Option<PathBuf>) -> anyhow::Result<Self> {
        let conn = match &path {
            Some(p) => {
                let conn = Connection::open(p)?;
                // Le texte des docs : pour l'utilisateur seul.
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o600))?;
                }
                conn
            }
            None => Connection::open_in_memory()?,
        };
        // Le texte des docs : pas de WAL, ce qui est effacé ne traîne pas.
        conn.execute_batch("PRAGMA journal_mode=DELETE; PRAGMA secure_delete=ON;")?;
        conn.execute_batch(SCHEMA)?;
        // Une base d'avant l'auteur par bloc : les colonnes s'ajoutent.
        if let Err(e) = conn.execute("ALTER TABLE version ADD COLUMN ids TEXT", [])
            && !e.to_string().contains("duplicate column")
        {
            return Err(e.into());
        }
        for column in ["author TEXT NOT NULL DEFAULT 'import'", "task INTEGER"] {
            if let Err(e) = conn.execute(&format!("ALTER TABLE block ADD COLUMN {column}"), [])
                && !e.to_string().contains("duplicate column")
            {
                return Err(e.into());
            }
        }
        Ok(Self {
            conn: Mutex::new(conn),
            home,
            seen: Mutex::new(BTreeMap::new()),
            counter: std::sync::atomic::AtomicU64::new(0),
            busy: Mutex::new(BTreeSet::new()),
            freed: std::sync::Condvar::new(),
        })
    }

    /// Un identifiant neuf (`b` + 6 chiffres hexadécimaux), absent de `taken`.
    pub fn fresh_id(&self, path: &str, taken: &BTreeSet<String>) -> String {
        loop {
            let n = self
                .counter
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let seed = format!("{path}\u{0}{}\u{0}{n}", now_ms());
            // Deux passes : les bits de poids faible de FNV se ressemblent
            // d'une graine à la suivante.
            let mixed = crate::doc::digest(&crate::doc::digest(&seed));
            let id = format!("b{}", &mixed[..6]);
            if !taken.contains(&id) {
                return id;
            }
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Rapproche le fichier (`text`, découpé en `lead` et `blocks` : texte et
    /// lignes vides d'après) de la base, et rend l'identifiant de chaque
    /// bloc. Un document inconnu entre dans la base (`Import`) ; un fichier
    /// changé ailleurs fait une version `Outside`.
    pub fn sync(
        &self,
        path: &str,
        text: &str,
        lead: &str,
        blocks: &[(&str, &str)],
        first: Author,
    ) -> anyhow::Result<Vec<String>> {
        let digest = crate::doc::digest(text);
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let mut known: Option<(String, String, i64)> = tx
            .query_row(
                "SELECT doc, digest, rev FROM doc WHERE path = ?1",
                params![path],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        if known.is_none() {
            // Déplacé ou renommé : le même contenu sous un chemin qui
            // n'existe plus.
            let mut stmt = tx.prepare("SELECT doc, path, rev FROM doc WHERE digest = ?1")?;
            let candidates: Vec<(String, String, i64)> = stmt
                .query_map(params![digest], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<Result<_, _>>()?;
            drop(stmt);
            // Seulement un contenu assez long pour être reconnu (jamais une
            // doc vide ou un gabarit court), un seul candidat dont le
            // chemin a disparu, et les mêmes blocs.
            let gone: Vec<(String, String, i64)> = match &self.home {
                Some(home) if text.trim().len() >= MIN_REBIND => candidates
                    .into_iter()
                    .filter(|(_, p, _)| {
                        p.strip_prefix("~/").is_some_and(|rel| {
                            matches!(
                                std::fs::symlink_metadata(home.join(rel)),
                                Err(e) if e.kind() == std::io::ErrorKind::NotFound
                            )
                        })
                    })
                    .collect(),
                _ => Vec::new(),
            };
            if let [(doc, _, rev)] = gone.as_slice()
                && same_blocks(&load_blocks(&tx, doc)?, blocks)
            {
                let (doc, rev) = (doc.clone(), *rev);
                tx.execute(
                    "UPDATE doc SET path = ?1 WHERE doc = ?2",
                    params![path, doc],
                )?;
                known = Some((doc, digest.clone(), rev));
            }
        }
        let ids = match known {
            Some((doc, old_digest, rev)) => {
                let stored = load_blocks(&tx, &doc)?;
                if old_digest == digest && same_blocks(&stored, blocks) {
                    stored.into_iter().map(|b| b.id).collect()
                } else {
                    let old: Vec<(String, String)> = stored
                        .iter()
                        .map(|b| (b.id.clone(), b.raw.clone()))
                        .collect();
                    let raws: Vec<&str> = blocks.iter().map(|(r, _)| *r).collect();
                    let kept = reconcile(&old, &raws);
                    let ids = self.fill(path, kept);
                    let rev = rev + 1;
                    write_doc(
                        &tx,
                        &doc,
                        path,
                        text,
                        lead,
                        (blocks, &ids),
                        &stored,
                        rev,
                        Author::Outside,
                    )?;
                    add_version(&tx, &doc, rev, Author::Outside, text, &ids)?;
                    ids
                }
            }
            None => {
                let n = self
                    .counter
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let doc = format!(
                    "d{}",
                    crate::doc::digest(&crate::doc::digest(&format!(
                        "{path}\u{0}{}\u{0}{n}",
                        now_ms()
                    )))
                );
                let ids = self.fill(path, vec![None; blocks.len()]);
                let now = now_ms() as i64;
                tx.execute(
                    "INSERT INTO doc(doc, path, digest, lead, rev, created_ms, updated_ms) VALUES (?1, ?2, ?3, ?4, 1, ?5, ?5)",
                    params![doc, path, digest, lead, now],
                )?;
                write_blocks(&tx, &doc, (blocks, &ids), &[], 1, first)?;
                add_version(&tx, &doc, 1, first, text, &ids)?;
                ids
            }
        };
        tx.commit()?;
        Ok(ids)
    }

    /// Complète des identifiants : un neuf pour chaque `None`.
    fn fill(&self, path: &str, kept: Vec<Option<String>>) -> Vec<String> {
        let mut taken: BTreeSet<String> = kept.iter().flatten().cloned().collect();
        kept.into_iter()
            .map(|k| {
                k.unwrap_or_else(|| {
                    let id = self.fresh_id(path, &taken);
                    taken.insert(id.clone());
                    id
                })
            })
            .collect()
    }

    /// Enregistre ce qu'un agent vient d'écrire : `blocks` (texte, lignes
    /// vides d'après) avec, pour chacun, l'identifiant qu'il garde (`None` :
    /// neuf). Rend les identifiants complétés.
    pub fn commit(
        &self,
        path: &str,
        text: &str,
        lead: &str,
        blocks: &[(&str, &str)],
        kept: Vec<Option<String>>,
        author: Author,
    ) -> anyhow::Result<Vec<String>> {
        let ids = self.fill(path, kept);
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let (doc, rev): (String, i64) = tx.query_row(
            "SELECT doc, rev FROM doc WHERE path = ?1",
            params![path],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let stored = load_blocks(&tx, &doc)?;
        let rev = rev + 1;
        write_doc(
            &tx,
            &doc,
            path,
            text,
            lead,
            (blocks, &ids),
            &stored,
            rev,
            author,
        )?;
        add_version(&tx, &doc, rev, author, text, &ids)?;
        tx.commit()?;
        Ok(ids)
    }

    /// Les blocs du document tels que la base les garde.
    pub fn blocks(&self, path: &str) -> anyhow::Result<Option<(i64, Vec<StoredBlock>)>> {
        let conn = self.lock();
        let Some((doc, rev)) = conn
            .query_row(
                "SELECT doc, rev FROM doc WHERE path = ?1",
                params![path],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
            )
            .optional()?
        else {
            return Ok(None);
        };
        Ok(Some((rev, load_blocks(&conn, &doc)?)))
    }

    /// Les versions du document, la plus récente d'abord.
    pub fn versions(&self, path: &str) -> anyhow::Result<Vec<Version>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT v.rev, v.ts_ms, v.author, v.task, v.text, v.ids FROM version v JOIN doc d ON d.doc = v.doc
             WHERE d.path = ?1 ORDER BY v.rev DESC",
        )?;
        let out = stmt
            .query_map(params![path], |r| {
                Ok(Version {
                    rev: r.get(0)?,
                    ts_ms: r.get::<_, i64>(1)? as u64,
                    author: author(r.get(2)?),
                    task: r.get::<_, Option<i64>>(3)?.map(|t| t as u64),
                    text: r.get(4)?,
                    ids: version_ids(r.get::<_, Option<String>>(5)?),
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(out)
    }

    /// The versions to show: one per few minutes of writing.
    pub fn history(&self, path: &str) -> anyhow::Result<Vec<Version>> {
        let written: BTreeSet<i64> = {
            let conn = self.lock();
            let mut stmt = conn.prepare(
                "SELECT v.rev FROM version v JOIN doc d ON d.doc = v.doc
                 WHERE d.path = ?1 AND v.author = ?2",
            )?;
            stmt.query_map(params![path, WRITING], |r| r.get(0))?
                .collect::<Result<_, _>>()?
        };
        let time = |v: &Version| written.contains(&v.rev).then_some(v.ts_ms / WRITING_MS);
        let mut next = None;
        let mut list = self.versions(path)?;
        list.retain(|v| {
            let time = time(v);
            let stands = time.is_some() && time == next;
            next = time;
            !stands
        });
        Ok(list)
    }

    /// Le document à la version `since` (la dernière version gardée qui ne
    /// la dépasse pas, sinon la plus ancienne gardée) et les versions qui ont
    /// suivi, dans l'ordre : de quoi montrer ce qu'un agent a changé depuis.
    /// `None` pour un document que la base ne connaît pas.
    pub fn since(&self, path: &str, since: i64) -> anyhow::Result<Option<Since>> {
        let conn = self.lock();
        let Some(doc) = conn
            .query_row("SELECT doc FROM doc WHERE path = ?1", params![path], |r| {
                r.get::<_, String>(0)
            })
            .optional()?
        else {
            return Ok(None);
        };
        // La version vue, ou, si elle est partie (purgée, jamais vue), la plus
        // ancienne gardée : on montre au moins ce qui a changé depuis.
        let at = |sql: &str| {
            conn.query_row(sql, params![doc, since], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    version_ids(r.get::<_, Option<String>>(2)?),
                ))
            })
            .optional()
        };
        let Some((base, text, ids)) = at(
            "SELECT rev, text, ids FROM version WHERE doc = ?1 AND rev <= ?2 ORDER BY rev DESC LIMIT 1",
        )?
        .or(at(
            "SELECT rev, text, ids FROM version WHERE doc = ?1 AND ?2 = ?2 ORDER BY rev LIMIT 1",
        )?) else {
            return Ok(None);
        };
        let since = base;
        let mut stmt = conn.prepare(
            "SELECT rev, ts_ms, author, task, text, ids FROM version WHERE doc = ?1 AND rev > ?2 ORDER BY rev",
        )?;
        let later = stmt
            .query_map(params![doc, since], |r| {
                Ok(Version {
                    rev: r.get(0)?,
                    ts_ms: r.get::<_, i64>(1)? as u64,
                    author: author(r.get(2)?),
                    task: r.get::<_, Option<i64>>(3)?.map(|t| t as u64),
                    text: r.get(4)?,
                    ids: version_ids(r.get::<_, Option<String>>(5)?),
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(Some(Since { text, ids, later }))
    }

    /// Une donnée attachée au document (le schéma d'une table), qui le suit
    /// s'il est déplacé ; `None` si le document ou la clé est inconnu.
    pub fn meta(&self, path: &str, key: &str) -> anyhow::Result<Option<String>> {
        let conn = self.lock();
        Ok(conn
            .query_row(
                "SELECT m.value FROM meta m JOIN doc d ON d.doc = m.doc WHERE d.path = ?1 AND m.key = ?2",
                params![path, key],
                |r| r.get::<_, String>(0),
            )
            .optional()?)
    }

    /// Attache une donnée au document (déjà dans la base).
    pub fn set_meta(&self, path: &str, key: &str, value: &str) -> anyhow::Result<()> {
        let conn = self.lock();
        let doc: Option<String> = conn
            .query_row("SELECT doc FROM doc WHERE path = ?1", params![path], |r| {
                r.get(0)
            })
            .optional()?;
        let doc = doc.ok_or_else(|| anyhow::anyhow!("{path} is not in the store"))?;
        conn.execute(
            "INSERT INTO meta(doc, key, value) VALUES(?1, ?2, ?3)
             ON CONFLICT(doc, key) DO UPDATE SET value = excluded.value",
            params![doc, key, value],
        )?;
        Ok(())
    }

    /// Retient que la tâche a lu ces blocs (identifiant, texte).
    pub fn see<'a>(&self, task: u64, path: &str, blocks: impl Iterator<Item = (&'a str, &'a str)>) {
        let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        if seen.len() >= SEEN_TASKS && !seen.contains_key(&(task, path.to_owned())) {
            // Les plus anciennes tâches d'abord (identifiants croissants).
            let oldest = seen.keys().next().cloned();
            if let Some(k) = oldest {
                seen.remove(&k);
            }
        }
        let entry = seen.entry((task, path.to_owned())).or_default();
        for (id, raw) in blocks {
            entry.insert(id.to_owned(), block_digest(raw));
        }
    }

    /// Ce que la tâche a lu de ce document : identifiant → empreinte.
    pub fn seen(&self, task: u64, path: &str) -> Option<BTreeMap<String, String>> {
        let seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        seen.get(&(task, path.to_owned())).cloned()
    }

    /// Remplace ce que la tâche sait du document.
    pub fn set_seen(&self, task: u64, path: &str, known: BTreeMap<String, String>) {
        let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        while seen.len() >= SEEN_TASKS && !seen.contains_key(&(task, path.to_owned())) {
            let Some(k) = seen.keys().next().cloned() else {
                break;
            };
            seen.remove(&k);
        }
        seen.insert((task, path.to_owned()), known);
    }

    /// Réserve un document le temps de le lire ou de l'écrire : relecture,
    /// écriture du fichier et enregistrement dans la base ne se mêlent pas
    /// à ceux d'un autre appel sur le même chemin.
    pub fn hold(&self, path: &str) -> Held<'_> {
        let mut busy = self.busy.lock().unwrap_or_else(|e| e.into_inner());
        while busy.contains(path) {
            busy = self.freed.wait(busy).unwrap_or_else(|e| e.into_inner());
        }
        busy.insert(path.to_owned());
        Held {
            store: self,
            path: path.to_owned(),
        }
    }

    /// Le ménage du démarrage : oublie les documents dont le fichier n'existe
    /// plus (leur texte ne reste pas dans la base), et les versions plus
    /// vieilles que `keep_days` (0 : toutes gardées), sauf la dernière de
    /// chaque document. Rend le nombre de documents oubliés.
    pub fn prune(&self, keep_days: u32) -> anyhow::Result<usize> {
        let Some(home) = &self.home else {
            return Ok(0);
        };
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let paths: Vec<(String, String)> = tx
            .prepare("SELECT doc, path FROM doc")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        let mut gone = 0;
        for (doc, path) in paths {
            // Absent, dans un dossier qui existe : un dossier pas encore
            // monté (ou le dossier personnel lui-même) ne vide pas la base.
            let missing = path.strip_prefix("~/").is_some_and(|rel| {
                let file = home.join(rel);
                file.parent().is_some_and(|dir| dir.is_dir())
                    && matches!(
                        std::fs::symlink_metadata(&file),
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound
                    )
            });
            if missing {
                for table in ["block", "version", "meta", "doc"] {
                    tx.execute(&format!("DELETE FROM {table} WHERE doc = ?1"), params![doc])?;
                }
                gone += 1;
            }
        }
        if keep_days > 0 {
            let before = now_ms().saturating_sub(u64::from(keep_days) * 86_400_000) as i64;
            tx.execute(
                "DELETE FROM version WHERE ts_ms < ?1
                 AND rev < (SELECT d.rev FROM doc d WHERE d.doc = version.doc)",
                params![before],
            )?;
        }
        tx.commit()?;
        Ok(gone)
    }
}

/// Un document réservé par [`DocStore::hold`], libéré à la fin.
pub struct Held<'a> {
    store: &'a DocStore,
    path: String,
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        let mut busy = self.store.busy.lock().unwrap_or_else(|e| e.into_inner());
        busy.remove(&self.path);
        self.store.freed.notify_all();
    }
}

/// Les blocs gardés sont-ils exactement ceux du texte ?
fn same_blocks(stored: &[StoredBlock], blocks: &[(&str, &str)]) -> bool {
    stored.len() == blocks.len()
        && stored
            .iter()
            .zip(blocks)
            .all(|(s, (raw, sep))| s.raw == *raw && s.sep == *sep)
}

fn load_blocks(conn: &Connection, doc: &str) -> rusqlite::Result<Vec<StoredBlock>> {
    let mut stmt = conn
        .prepare("SELECT id, raw, sep, rev, author, task FROM block WHERE doc = ?1 ORDER BY pos")?;
    stmt.query_map(params![doc], |r| {
        Ok(StoredBlock {
            id: r.get(0)?,
            raw: r.get(1)?,
            sep: r.get(2)?,
            rev: r.get(3)?,
            author: author(r.get(4)?),
            task: r.get::<_, Option<i64>>(5)?.map(|t| t as u64),
        })
    })?
    .collect()
}

#[allow(clippy::too_many_arguments)]
fn write_doc(
    tx: &Connection,
    doc: &str,
    path: &str,
    text: &str,
    lead: &str,
    new: (&[(&str, &str)], &[String]),
    stored: &[StoredBlock],
    rev: i64,
    author: Author,
) -> rusqlite::Result<()> {
    tx.execute(
        "UPDATE doc SET path = ?2, digest = ?3, lead = ?4, rev = ?5, updated_ms = ?6 WHERE doc = ?1",
        params![doc, path, crate::doc::digest(text), lead, rev, now_ms() as i64],
    )?;
    write_blocks(tx, doc, new, stored, rev, author)
}

/// Réécrit les blocs ; un bloc dont le texte n'a pas changé garde la version
/// où il a changé pour la dernière fois.
fn write_blocks(
    tx: &Connection,
    doc: &str,
    (blocks, ids): (&[(&str, &str)], &[String]),
    stored: &[StoredBlock],
    rev: i64,
    author: Author,
) -> rusqlite::Result<()> {
    let before: BTreeMap<&str, &StoredBlock> = stored.iter().map(|b| (b.id.as_str(), b)).collect();
    tx.execute("DELETE FROM block WHERE doc = ?1", params![doc])?;
    let mut stmt = tx.prepare(
        "INSERT INTO block(doc, pos, id, raw, sep, rev, author, task) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )?;
    for (pos, ((raw, sep), id)) in blocks.iter().zip(ids).enumerate() {
        let (changed_at, by, task) = match before.get(id.as_str()) {
            Some(b) if b.raw.trim_end() == raw.trim_end() => {
                (b.rev, b.author.clone(), b.task.map(|t| t as i64))
            }
            _ => (rev, author.name().to_owned(), author.task()),
        };
        stmt.execute(params![doc, pos as i64, id, raw, sep, changed_at, by, task])?;
    }
    Ok(())
}

fn version_ids(json: Option<String>) -> Option<Vec<String>> {
    json.and_then(|j| serde_json::from_str(&j).ok())
}

/// As the others know it.
fn author(name: String) -> String {
    if name == WRITING { "user".into() } else { name }
}

fn add_version(
    tx: &Connection,
    doc: &str,
    rev: i64,
    author: Author,
    text: &str,
    ids: &[String],
) -> rusqlite::Result<()> {
    let ids = serde_json::to_string(ids).unwrap_or_default();
    tx.execute(
        "INSERT OR REPLACE INTO version(doc, rev, ts_ms, author, task, text, ids) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![doc, rev, now_ms() as i64, author.name(), author.task(), text, ids],
    )?;
    // Those that another stands for go first, once there are too many: until
    // then, each says what the user changed, and not an agent. The one right
    // after an agent's stays: what the user put back there is told by it.
    tx.execute(
        "DELETE FROM version WHERE doc = ?1 AND author = ?3
         AND (SELECT COUNT(*) FROM version WHERE doc = ?1) > ?2
         AND EXISTS (SELECT 1 FROM version n WHERE n.doc = ?1 AND n.author = ?3
             AND n.ts_ms / ?4 = version.ts_ms / ?4
             AND n.rev = (SELECT MIN(x.rev) FROM version x WHERE x.doc = ?1 AND x.rev > version.rev))
         AND COALESCE((SELECT p.author FROM version p WHERE p.doc = ?1 AND p.rev < version.rev
             ORDER BY p.rev DESC LIMIT 1), '') != 'agent'",
        params![doc, KEEP_VERSIONS, WRITING, WRITING_MS as i64],
    )?;
    tx.execute(
        "DELETE FROM version WHERE doc = ?1 AND rev NOT IN
             (SELECT rev FROM version WHERE doc = ?1 ORDER BY rev DESC LIMIT ?2)",
        params![doc, KEEP_VERSIONS],
    )?;
    Ok(())
}

/// Un bloc retiré par un agent, rattaché au bloc qui le précédait.
struct Gone {
    anchor: Option<usize>,
    raw: String,
}

/// Ce que les agents ont changé depuis une version, en suivant les versions
/// une à une (voir `doc_blocks`) : `parse` découpe un texte en unités (les
/// blocs d'un document, les lignes d'une table) ; `ids` sont les unités
/// d'aujourd'hui (identifiant, texte). Rend, par identifiant, le texte
/// d'avant le changement d'un agent (`None` : écrit par un agent), et les
/// unités qu'un agent a retirées, dans l'ordre (identifiant de l'unité
/// d'aujourd'hui qui les précède, texte).
pub fn changes_since(
    ids_now: &[(String, String)],
    past: &Since,
    parse: impl Fn(&str) -> Vec<String>,
) -> ChangedUnits {
    // Les blocs portent un numéro interne d'une version à l'autre.
    let mut next = 0usize;
    let mut fresh = || {
        next += 1;
        next - 1
    };
    let mut blocks: Vec<(usize, String)> = parse(&past.text)
        .into_iter()
        .map(|r| (fresh(), r))
        .collect();
    // Les identifiants des blocs de la version courante du parcours, quand
    // la base les a gardés : un bloc se suit alors par son identifiant
    // (une colonne ajoutée change le texte de chaque ligne d'une table).
    let with_ids =
        |ids: &Option<Vec<String>>, n: usize| ids.as_ref().filter(|i| i.len() == n).cloned();
    let mut ids_of: Option<Vec<String>> = with_ids(&past.ids, blocks.len());
    let mut origin: BTreeMap<usize, Option<String>> = BTreeMap::new();
    let mut gone: Vec<Gone> = Vec::new();
    for v in &past.later {
        let agent = v.author == "agent";
        let raws = parse(&v.text);
        let old: Vec<(String, String)> = blocks
            .iter()
            .map(|(n, r)| (n.to_string(), r.clone()))
            .collect();
        let was: BTreeMap<usize, &str> = blocks.iter().map(|(n, r)| (*n, r.trim_end())).collect();
        let refs: Vec<&str> = raws.iter().map(String::as_str).collect();
        let next_ids = with_ids(&v.ids, raws.len());
        let paired: Vec<Option<String>> = match (&ids_of, &next_ids) {
            (Some(prev), Some(next)) => next
                .iter()
                .map(|id| {
                    prev.iter()
                        .position(|p| p == id)
                        .map(|k| blocks[k].0.to_string())
                })
                .collect(),
            _ => reconcile(&old, &refs),
        };
        ids_of = next_ids;
        let mut kept = std::collections::BTreeSet::new();
        let mut now = Vec::with_capacity(raws.len());
        let mut last: Option<usize> = None;
        for (raw, id) in raws.iter().zip(paired) {
            let n = match id.and_then(|i| i.parse::<usize>().ok()) {
                Some(n) => {
                    kept.insert(n);
                    let before = was[&n];
                    if before != raw.trim_end() {
                        if !agent {
                            // L'utilisateur l'a changé : son texte compte.
                            origin.remove(&n);
                        } else {
                            origin.entry(n).or_insert_with(|| Some(before.to_owned()));
                        }
                    }
                    n
                }
                None => {
                    let n = fresh();
                    // Un bloc retiré qui revient à sa place (« Undo ») n'est
                    // plus retiré ; ceux qui le suivaient se rattachent à lui.
                    if let Some(k) = gone
                        .iter()
                        .position(|g| g.anchor == last && g.raw == raw.trim_end())
                    {
                        let g = gone.remove(k);
                        for h in gone.iter_mut().skip(k).filter(|h| h.anchor == g.anchor) {
                            h.anchor = Some(n);
                        }
                    } else if agent {
                        origin.insert(n, None);
                    }
                    n
                }
            };
            now.push((n, raw.clone()));
            last = Some(n);
        }
        // Les blocs partis, dans l'ordre : rattachés au bloc d'avant qui reste.
        let mut anchor: Option<usize> = None;
        for (n, raw) in &blocks {
            if kept.contains(n) {
                anchor = Some(*n);
                continue;
            }
            let first = origin.remove(n);
            // Un bloc écrit par un agent puis retiré n'a jamais été vu.
            if agent && !matches!(first, Some(None)) {
                let raw = first.flatten().unwrap_or_else(|| raw.trim_end().to_owned());
                gone.push(Gone { anchor, raw });
            }
            // Ceux qui le suivaient viennent après lui, au bloc d'avant.
            let (moved, stay): (Vec<Gone>, Vec<Gone>) =
                gone.drain(..).partition(|g| g.anchor == Some(*n));
            gone = stay;
            gone.extend(moved.into_iter().map(|g| Gone { anchor, ..g }));
        }
        blocks = now;
    }
    // Les numéros, rapportés aux identifiants du document.
    let refs: Vec<&str> = blocks.iter().map(|(_, r)| r.as_str()).collect();
    let mapped: Vec<Option<String>> = match &ids_of {
        Some(last) => last
            .iter()
            .map(|id| ids_now.iter().any(|(i, _)| i == id).then(|| id.clone()))
            .collect(),
        None => reconcile(ids_now, &refs),
    };
    let ids: BTreeMap<usize, String> = blocks
        .iter()
        .zip(mapped)
        .filter_map(|((n, _), id)| id.map(|id| (*n, id)))
        .collect();
    let current: BTreeMap<usize, &str> = blocks.iter().map(|(n, r)| (*n, r.trim_end())).collect();
    let changed = origin
        .into_iter()
        // Revenu à son texte d'avant : plus un changement.
        .filter(|(n, b)| b.as_deref() != current.get(n).copied())
        .filter_map(|(n, b)| Some((ids.get(&n)?.clone(), b)))
        .collect();
    let removed = gone
        .into_iter()
        .map(|g| (g.anchor.and_then(|a| ids.get(&a).cloned()), g.raw))
        .collect();
    (changed, removed)
}

/// Voir [`changes_since`].
pub type ChangedUnits = (
    BTreeMap<String, Option<String>>,
    Vec<(Option<String>, String)>,
);

#[cfg(test)]
mod tests {
    use super::*;

    fn old(raws: &[&str]) -> Vec<(String, String)> {
        raws.iter()
            .enumerate()
            .map(|(i, r)| (format!("id{i}"), (*r).to_owned()))
            .collect()
    }

    #[test]
    fn reconcile_keeps_ids_of_kept_and_retouched_blocks() {
        let o = old(&["# T\n", "a\n", "b\n", "c\n"]);
        // « b » retouché sur place, un bloc ajouté après « c ».
        let got = reconcile(&o, &["# T\n", "a\n", "b!\n", "c\n", "d\n"]);
        assert_eq!(
            got,
            vec![
                Some("id0".into()),
                Some("id1".into()),
                Some("id2".into()),
                Some("id3".into()),
                None
            ]
        );
        // Un bloc retiré au milieu, deux blocs échangés.
        let got = reconcile(&o, &["# T\n", "c\n", "b\n"]);
        assert_eq!(got[0], Some("id0".into()));
        assert_eq!(got.iter().flatten().count(), 3);
        let unique: BTreeSet<_> = got.iter().flatten().collect();
        assert_eq!(unique.len(), 3);
        // Tout neuf.
        assert_eq!(reconcile(&[], &["x\n"]), vec![None]);
        assert!(reconcile(&o, &[]).is_empty());
    }

    #[test]
    fn sync_keeps_ids_and_records_versions() {
        let store = DocStore::open(None, None).unwrap();
        let p = "~/Documents/Docs/a.md";
        let ids = store
            .sync(
                p,
                "# A\n\nx\n",
                "",
                &[("# A\n", "\n"), ("x\n", "")],
                Author::Import,
            )
            .unwrap();
        assert_eq!(ids.len(), 2);
        // Même texte : mêmes identifiants, pas de version.
        let again = store
            .sync(
                p,
                "# A\n\nx\n",
                "",
                &[("# A\n", "\n"), ("x\n", "")],
                Author::Import,
            )
            .unwrap();
        assert_eq!(ids, again);
        assert_eq!(store.versions(p).unwrap().len(), 1);
        // Retouché ailleurs : le paragraphe garde son identifiant.
        let changed = store
            .sync(
                p,
                "# A\n\ny\n\nz\n",
                "",
                &[("# A\n", "\n"), ("y\n", "\n"), ("z\n", "")],
                Author::Import,
            )
            .unwrap();
        assert_eq!(changed[..2], ids[..]);
        assert!(!ids.contains(&changed[2]));
        let v = store.versions(p).unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].author, "outside");
        let (rev, blocks) = store.blocks(p).unwrap().unwrap();
        assert_eq!(rev, 2);
        assert_eq!(blocks[0].rev, 1, "the heading did not change");
        assert_eq!(blocks[1].rev, 2);
    }

    #[test]
    fn writing_leaves_a_version_per_few_minutes() {
        let store = DocStore::open(None, None).unwrap();
        let p = "~/Documents/Docs/a.md";
        store
            .sync(p, "0\n", "", &[("0\n", "")], Author::Import)
            .unwrap();
        for n in 1..=2 * KEEP_VERSIONS {
            let text = format!("{n}\n");
            store
                .commit(p, &text, "", &[(&text, "")], vec![None], Author::Writing)
                .unwrap();
        }
        // The first one is still there after many more than are kept.
        let v = store.versions(p).unwrap();
        assert!(v.len() as i64 <= KEEP_VERSIONS + 1, "{}", v.len());
        assert_eq!(v[0].text, format!("{}\n", 2 * KEEP_VERSIONS));
        assert_eq!(v.last().unwrap().text, "0\n");
        // And the list only shows one per few minutes.
        let listed = store.history(p).unwrap();
        assert!((2..=3).contains(&listed.len()), "{}", listed.len());
        // Something else than writing is a version of its own.
        store
            .commit(p, "x\n", "", &[("x\n", "")], vec![None], Author::User)
            .unwrap();
        assert_eq!(store.history(p).unwrap().len(), listed.len() + 1);
    }

    #[test]
    fn a_moved_file_keeps_its_blocks_but_an_empty_one_starts_afresh() {
        let home = tempfile::tempdir().unwrap();
        let store = DocStore::open(None, Some(home.path().to_path_buf())).unwrap();
        let long = "A paragraph long enough to be recognised after a move, surely.\n";
        let blocks = [("# A\n", "\n"), (long, "")];
        let text = format!("# A\n\n{long}");
        let ids = store
            .sync("~/a.md", &text, "", &blocks, Author::Import)
            .unwrap();
        // ~/a.md n'existe pas (dans ce dossier) : le même contenu ailleurs
        // est le même document.
        let moved = store
            .sync("~/b.md", &text, "", &blocks, Author::Import)
            .unwrap();
        assert_eq!(ids, moved);
        assert!(store.blocks("~/a.md").unwrap().is_none());
        // Un doc vide (ou un gabarit court) ne reprend jamais l'histoire
        // d'une autre.
        store.sync("~/c.md", "", "", &[], Author::Import).unwrap();
        store.sync("~/d.md", "", "", &[], Author::Import).unwrap();
        assert_eq!(store.versions("~/c.md").unwrap().len(), 1);
        assert_eq!(store.versions("~/d.md").unwrap().len(), 1);
    }

    #[test]
    fn prune_forgets_gone_files_and_old_versions() {
        let home = tempfile::tempdir().unwrap();
        std::fs::write(home.path().join("kept.md"), "x\n").unwrap();
        let store = DocStore::open(None, Some(home.path().to_path_buf())).unwrap();
        store
            .sync("~/kept.md", "x\n", "", &[("x\n", "")], Author::Import)
            .unwrap();
        store
            .sync("~/kept.md", "y\n", "", &[("y\n", "")], Author::Import)
            .unwrap();
        store
            .sync("~/gone.md", "z\n", "", &[("z\n", "")], Author::Import)
            .unwrap();
        // Les versions d'avant : vieilles de deux jours.
        store
            .lock()
            .execute("UPDATE version SET ts_ms = ts_ms - 172800000", [])
            .unwrap();
        assert_eq!(store.prune(1).unwrap(), 1);
        assert!(store.blocks("~/gone.md").unwrap().is_none());
        let v = store.versions("~/kept.md").unwrap();
        assert_eq!(v.len(), 1, "only the latest version stays");
        assert_eq!(v[0].text, "y\n");
    }

    #[test]
    fn reconcile_handles_duplicates_and_big_inputs() {
        let o = old(&["- [ ]\n", "a\n", "- [ ]\n"]);
        let got = reconcile(&o, &["- [ ]\n", "- [ ]\n", "a\n"]);
        let unique: BTreeSet<_> = got.iter().flatten().collect();
        assert_eq!(unique.len(), 3, "{got:?}");
        // Beaucoup de blocs, tous changés : pas de quadratique coûteux.
        let many: Vec<(String, String)> = (0..5000)
            .map(|i| (format!("id{i}"), format!("old {i}\n")))
            .collect();
        let fresh: Vec<String> = (0..10000).map(|i| format!("new {i}\n")).collect();
        let refs: Vec<&str> = fresh.iter().map(String::as_str).collect();
        let started = std::time::Instant::now();
        let got = reconcile(&many, &refs);
        assert_eq!(got.iter().flatten().count(), 5000);
        assert!(started.elapsed().as_secs() < 20);
    }
}
