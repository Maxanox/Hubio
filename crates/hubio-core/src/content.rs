//! Le contenu des notes et des fichiers de l'utilisateur, cherchable en
//! plein texte : tables `doc` (un fichier sous `~` : son chemin, sa date,
//! sa taille) et `doc_text` (FTS5, son texte) de `<state>/index.db`. Voir
//! docs/catalogue.md, décision 38.
//!
//! - **Une vue, pas une source** : les fichiers restent la vérité. Le
//!   dossier personnel est parcouru (dates et tailles seulement), et seul ce
//!   qui a changé est relu ; ce qui a disparu s'efface de la base.
//! - **Hors du verrou du cœur** : un fil à part (`watch_files`) parcourt,
//!   lit et écrit avec sa propre connexion à la base. Le cœur ne fait que
//!   lire la liste des fichiers quand le fil lui dit qu'elle a changé.
//! - **À jour** : le fil surveille les dossiers parcourus (inotify) et
//!   reparcourt dès que quelque chose bouge ; au démarrage, et toutes les
//!   cinq minutes à défaut, il rattrape ce qu'il a manqué.
//! - **Les étiquettes ne sont pas ici** : elles sont celles du chemin, au
//!   moment de chercher (`catalog.rs`). Le texte d'un fichier non fiable est
//!   indexé pour l'utilisateur ; aucun agent n'en reçoit un extrait.

use std::collections::{BTreeSet, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use cap_std::fs::{Dir, MetadataExt};
use rusqlite::Connection;

use crate::core::Core;

/// Fichiers suivis au plus (les moins profonds d'abord).
pub const MAX_FILES: usize = 20_000;
/// Dossiers surveillés au plus.
const MAX_DIRS: usize = 4096;
/// Profondeur au plus sous `~`.
const MAX_DEPTH: usize = 8;
/// Ce qu'on indexe du texte d'un fichier : son début.
const MAX_TEXT: usize = 256 * 1024;
/// Fichiers écrits par transaction : le cœur n'attend jamais longtemps la
/// base.
const BATCH: usize = 64;
/// Sans événement, un nouveau parcours au bout de ce temps.
const RESCAN: Duration = Duration::from_secs(300);
/// Le calme attendu après un événement avant de reparcourir.
const QUIET: Duration = Duration::from_millis(400);
/// Pas plus d'un parcours par ce temps, quoi qu'il arrive.
const PACE: Duration = Duration::from_secs(2);
/// Un fichier relu n'est pas relu avant ce temps.
const SETTLE: Duration = Duration::from_secs(30);

/// Les fichiers dont le texte est indexé, par leur extension.
const TEXT_EXTENSIONS: [&str; 34] = [
    "md", "markdown", "txt", "text", "csv", "tsv", "json", "toml", "yaml", "yml", "xml", "html",
    "htm", "css", "js", "ts", "svelte", "py", "rs", "c", "h", "cpp", "java", "go", "sh", "tex",
    "org", "rst", "log", "ini", "conf", "sql", "srt", "ics",
];
/// Raised when more kinds of files can be read (2: PDF and office documents).
const READER: i64 = 2;
/// Les dossiers qu'on ne parcourt pas (en plus des dossiers cachés).
const SKIPPED_DIRS: [&str; 4] = ["node_modules", "target", "__pycache__", "venv"];

/// Les tables du contenu (appelé par `index::prepare`).
pub(crate) fn prepare(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS doc (
             id INTEGER PRIMARY KEY,
             path TEXT NOT NULL UNIQUE,
             mtime_ms INTEGER NOT NULL,
             ctime_ms INTEGER NOT NULL,
             size INTEGER NOT NULL,
             indexed INTEGER NOT NULL
         );
         CREATE VIRTUAL TABLE IF NOT EXISTS doc_text USING fts5(
             body,
             tokenize = 'unicode61 remove_diacritics 2'
         );
         CREATE TABLE IF NOT EXISTS doc_reader (version INTEGER NOT NULL);
         INSERT INTO doc_text (doc_text, rank) VALUES ('secure-delete', 1);",
    )?;
    // Hubio reads more kinds of files than when these were seen: again.
    let read: i64 = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM doc_reader",
        [],
        |r| r.get(0),
    )?;
    if read < READER {
        conn.execute("DELETE FROM doc WHERE indexed = 0", [])?;
        conn.execute("DELETE FROM doc_reader", [])?;
        conn.execute("INSERT INTO doc_reader (version) VALUES (?1)", [READER])?;
    }
    Ok(())
}

/// Un fichier vu sous `~`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Seen {
    /// `~/Documents/a.md`.
    path: String,
    mtime_ms: i64,
    /// La date du dernier changement de l'inode : un fichier remplacé en
    /// gardant sa date et sa taille (`cp -p`) change quand même.
    ctime_ms: i64,
    size: i64,
}

fn has_text(path: &str) -> bool {
    if hubio_documents::kind(path).is_some() {
        return true;
    }
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.')
        .is_some_and(|(_, ext)| TEXT_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
}

/// Ouvre le sous-dossier `name` de `dir` s'il est un vrai dossier : ce qui
/// est ouvert est bien l'entrée vue (même inode), pas un lien mis à sa
/// place entre-temps.
fn open_dir(dir: &Dir, name: &str) -> Option<Dir> {
    let seen = dir.symlink_metadata(name).ok()?;
    if !seen.is_dir() {
        return None;
    }
    let child = dir.open_dir(name).ok()?;
    let opened = child.dir_metadata().ok()?;
    (opened.ino() == seen.ino() && opened.dev() == seen.dev()).then_some(child)
}

/// Ouvre le fichier `name` de `dir` s'il est un vrai fichier (même règle).
fn open_file(dir: &Dir, name: &str) -> Option<cap_std::fs::File> {
    use cap_std::fs::OpenOptionsExt;
    let seen = dir.symlink_metadata(name).ok()?;
    if !seen.is_file() {
        return None;
    }
    let mut options = cap_std::fs::OpenOptions::new();
    options
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    let file = dir.open_with(name, &options).ok()?;
    let opened = file.metadata().ok()?;
    (opened.is_file() && opened.ino() == seen.ino() && opened.dev() == seen.dev()).then_some(file)
}

/// Ce qu'un parcours a vu.
#[derive(Default)]
struct Walked {
    files: Vec<Seen>,
    /// Les dossiers parcourus, relatifs à `~` (`""` : le dossier personnel).
    dirs: Vec<String>,
}

/// Parcourt le dossier personnel, en largeur (les moins profonds d'abord) :
/// au plus [`MAX_FILES`] fichiers texte et autant d'autres (des milliers de
/// photos ne prennent pas la place des notes). Ni fichier ou dossier caché,
/// ni lien symbolique, ni nom qui n'est pas du texte ; `skip` (le dossier
/// d'état, s'il est sous `~`) non plus. Chaque dossier est ouvert depuis
/// celui qui le contient : un lien glissé en route ne mène nulle part.
fn walk(home: &Dir, skip: Option<&str>) -> Walked {
    let mut out = Walked::default();
    let Ok(root) = home.try_clone() else {
        return out;
    };
    out.dirs.push(String::new());
    let (mut texts, mut others) = (0, 0);
    let mut level: Vec<(Dir, String)> = vec![(root, String::new())];
    for _ in 0..=MAX_DEPTH {
        let mut next = Vec::new();
        for (dir, rel) in &level {
            let Ok(entries) = dir.entries() else {
                continue;
            };
            let mut names: Vec<String> = entries
                .flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| !n.starts_with('.') && !n.chars().any(char::is_control))
                .collect();
            names.sort();
            for name in names {
                let Ok(meta) = dir.symlink_metadata(&name) else {
                    continue;
                };
                let child = if rel.is_empty() {
                    name.clone()
                } else {
                    format!("{rel}/{name}")
                };
                if meta.is_dir() {
                    if SKIPPED_DIRS.contains(&name.as_str())
                        || skip == Some(child.as_str())
                        || out.dirs.len() >= MAX_DIRS
                    {
                        continue;
                    }
                    if let Some(opened) = open_dir(dir, &name) {
                        out.dirs.push(child.clone());
                        next.push((opened, child));
                    }
                } else if meta.is_file() {
                    let count = if has_text(&name) {
                        &mut texts
                    } else {
                        &mut others
                    };
                    if *count >= MAX_FILES {
                        continue;
                    }
                    *count += 1;
                    out.files.push(Seen {
                        path: format!("~/{child}"),
                        mtime_ms: meta.mtime() * 1000 + meta.mtime_nsec() / 1_000_000,
                        ctime_ms: meta.ctime() * 1000 + meta.ctime_nsec() / 1_000_000,
                        size: meta.len() as i64,
                    });
                }
            }
        }
        if next.is_empty() {
            break;
        }
        level = next;
    }
    out
}

/// Le début du texte d'un fichier, s'il en a un. Le chemin est redescendu
/// dossier par dossier depuis `~`, sans suivre aucun lien ; un binaire n'a
/// pas de texte.
fn read_text(home: &Dir, path: &str) -> Option<String> {
    let rel = path.strip_prefix("~/")?;
    let (parents, name) = rel.rsplit_once('/').unwrap_or(("", rel));
    let mut dir = home.try_clone().ok()?;
    for part in parents.split('/').filter(|p| !p.is_empty()) {
        dir = open_dir(&dir, part)?;
    }
    let file = open_file(&dir, name)?;
    let mut bytes = Vec::new();
    if let Some(kind) = hubio_documents::kind(name) {
        if file.metadata().ok()?.len() > hubio_documents::MAX_BYTES {
            return None;
        }
        file.take(hubio_documents::MAX_BYTES)
            .read_to_end(&mut bytes)
            .ok()?;
        // The page marks help an agent, not a search.
        let text = hubio_documents::text(kind, bytes, MAX_TEXT).ok()?;
        let mark = |l: &str| l.starts_with("--- ") && l.ends_with(" ---");
        return Some(
            text.lines()
                .filter(|l| !mark(l))
                .collect::<Vec<_>>()
                .join("\n"),
        );
    }
    file.take(MAX_TEXT as u64).read_to_end(&mut bytes).ok()?;
    if bytes.contains(&0) {
        return None;
    }
    // Coupé au milieu d'un caractère : la fin est refaite.
    let text = String::from_utf8_lossy(&bytes);
    let odd = text.chars().filter(|c| *c == '\u{fffd}').count();
    (odd <= 4 + text.len() / 200).then(|| text.into_owned())
}

/// Les fichiers relus il y a peu : un fichier qui change sans cesse (un
/// téléchargement, un journal) n'est relu qu'après [`SETTLE`].
type Recent = HashMap<String, Instant>;

/// Ce qu'un rapprochement a fait.
#[derive(Default)]
struct Synced {
    /// La liste des fichiers (chemins ou dates) a changé dans la base.
    changed: bool,
    /// Des fichiers attendent d'être relus (ils changeaient encore).
    waiting: bool,
}

/// Rapproche `doc` et `doc_text` de ce qui a été vu : lit ce qui est neuf
/// ou a changé, efface ce qui n'est plus. `done.changed` est vrai dès
/// qu'une transaction est passée, même si la suite échoue.
fn sync(
    conn: &Connection,
    home: &Dir,
    seen: &[Seen],
    mut recent: Option<&mut Recent>,
    done: &mut Synced,
) -> anyhow::Result<()> {
    let known: HashMap<String, (i64, i64, i64, i64)> = conn
        .prepare("SELECT path, id, mtime_ms, ctime_ms, size FROM doc")?
        .query_map([], |r| {
            Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
        })?
        .collect::<Result<_, _>>()?;
    // Un texte remplacé ou effacé : à effacer vraiment du fichier.
    let mut scrub = false;
    let now = Instant::now();
    if let Some(recent) = recent.as_deref_mut() {
        recent.retain(|_, at| now.duration_since(*at) < SETTLE);
    }
    let todo: Vec<&Seen> = seen
        .iter()
        .filter(|s| {
            known.get(&s.path).is_none_or(|(_, mtime, ctime, size)| {
                (*mtime, *ctime, *size) != (s.mtime_ms, s.ctime_ms, s.size)
            })
        })
        .filter(|s| {
            // Déjà connu et relu à l'instant : plus tard.
            let wait = known.contains_key(&s.path)
                && recent.as_deref().is_some_and(|r| r.contains_key(&s.path));
            done.waiting |= wait;
            !wait
        })
        .collect();
    for batch in todo.chunks(BATCH) {
        // Lu avant la transaction : la base n'est tenue que pour écrire.
        let texts: Vec<Option<String>> = batch
            .iter()
            .map(|s| {
                has_text(&s.path)
                    .then(|| read_text(home, &s.path))
                    .flatten()
            })
            .collect();
        let tx = conn.unchecked_transaction()?;
        for (s, text) in batch.iter().zip(texts) {
            let text = text.filter(|t| !t.trim().is_empty());
            let old = known.get(&s.path).map(|(id, ..)| *id);
            tx.execute(
                "INSERT INTO doc (id, path, mtime_ms, ctime_ms, size, indexed)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT (path) DO UPDATE SET mtime_ms = excluded.mtime_ms,
                     ctime_ms = excluded.ctime_ms, size = excluded.size,
                     indexed = excluded.indexed",
                rusqlite::params![old, s.path, s.mtime_ms, s.ctime_ms, s.size, text.is_some()],
            )?;
            let id: i64 = tx.query_row("SELECT id FROM doc WHERE path = ?1", [&s.path], |r| {
                r.get(0)
            })?;
            if old.is_some() && tx.execute("DELETE FROM doc_text WHERE rowid = ?1", [id])? > 0 {
                scrub = true;
            }
            if let Some(text) = text {
                tx.execute(
                    "INSERT INTO doc_text (rowid, body) VALUES (?1, ?2)",
                    rusqlite::params![id, text],
                )?;
            }
        }
        tx.commit()?;
        done.changed = true;
        if let Some(recent) = recent.as_deref_mut() {
            recent.extend(batch.iter().map(|s| (s.path.clone(), now)));
        }
    }
    let here: std::collections::HashSet<&str> = seen.iter().map(|s| s.path.as_str()).collect();
    let gone: Vec<i64> = known
        .iter()
        .filter(|(path, _)| !here.contains(path.as_str()))
        .map(|(_, (id, ..))| *id)
        .collect();
    for batch in gone.chunks(BATCH) {
        let tx = conn.unchecked_transaction()?;
        for id in batch {
            tx.execute("DELETE FROM doc_text WHERE rowid = ?1", [id])?;
            tx.execute("DELETE FROM doc WHERE id = ?1", [id])?;
        }
        tx.commit()?;
        done.changed = true;
        scrub = true;
    }
    if scrub {
        // FTS5 efface vraiment (`secure-delete`) ; reste le WAL, qui garde
        // les pages d'avant : tronqué. Occupé (le cœur lit) : au prochain
        // texte effacé.
        let _ = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
    }
    Ok(())
}

/// Ce que le cœur partage avec le fil qui suit les fichiers.
#[derive(Debug, Default)]
pub(crate) struct ContentState {
    /// Avance quand la liste des fichiers a changé : le catalogue est à
    /// revoir.
    pub(crate) generation: Arc<AtomicU64>,
    /// La génération que le catalogue a lue.
    pub(crate) seen: u64,
    /// Arrête le fil quand le cœur s'en va.
    watcher: Option<Watcher>,
}

#[derive(Debug)]
struct Watcher {
    stop: mpsc::Sender<Wake>,
}

impl Drop for Watcher {
    fn drop(&mut self) {
        let _ = self.stop.send(Wake::Stop);
    }
}

enum Wake {
    Changed,
    Stop,
}

/// Le dossier personnel, ouvert une fois : tout le reste en descend.
fn open_home(home: &Path) -> anyhow::Result<Dir> {
    Ok(Dir::open_ambient_dir(home, cap_std::ambient_authority())?)
}

/// Le dossier de la base, s'il est sous `home` : il n'est pas parcouru (la
/// base changerait à chaque parcours).
fn state_under(home: &Path, db: &Path) -> Option<String> {
    let home = home.canonicalize().ok()?;
    let state = db.parent()?.canonicalize().ok()?;
    Some(state.strip_prefix(home).ok()?.to_str()?.to_owned()).filter(|s| !s.is_empty())
}

/// Le fil : parcourt, attend qu'un dossier bouge, reparcourt.
fn watch(
    db: PathBuf,
    home: PathBuf,
    generation: Arc<AtomicU64>,
    rx: mpsc::Receiver<Wake>,
    events: mpsc::Sender<Wake>,
) {
    use notify::Watcher as _;
    let opened = Connection::open(&db)
        .map_err(anyhow::Error::from)
        .and_then(|conn| Ok((conn, open_home(&home)?)));
    let (conn, root) = match opened {
        Ok(both) => both,
        Err(e) => {
            eprintln!("hubiod: files not followed ({e:#})");
            return;
        }
    };
    let _ = conn.busy_timeout(Duration::from_secs(10));
    let _ = conn.execute_batch("PRAGMA secure_delete = ON; PRAGMA synchronous = NORMAL;");
    let skip = state_under(&home, &db);
    // Sans surveillance (inotify refusé), il reste le parcours régulier.
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        // Une lecture (la nôtre, par exemple) ne change rien.
        if event.is_ok_and(|e| !matches!(e.kind, notify::EventKind::Access(_))) {
            let _ = events.send(Wake::Changed);
        }
    })
    .map_err(|e| eprintln!("hubiod: folders not watched ({e}): read again every 5 minutes"))
    .ok();
    let mut recent = Recent::new();
    let mut watched = BTreeSet::new();
    loop {
        let started = Instant::now();
        let mut walked = walk(&root, skip.as_deref());
        // Chaque dossier parcouru est surveillé, un par un (pas les
        // dossiers cachés). Redemandé à chaque fois : un dossier effacé
        // puis recréé a perdu sa surveillance, et la redemander ne coûte
        // rien. A folder is watched after it was read: what changed in
        // between would never be said, so a new one is read once more.
        if let Some(w) = watcher.as_mut() {
            for _ in 0..3 {
                for dir in &walked.dirs {
                    let _ = w.watch(&home.join(dir), notify::RecursiveMode::NonRecursive);
                }
                let dirs: BTreeSet<_> = walked.dirs.iter().cloned().collect();
                let known = dirs.is_subset(&watched);
                watched = dirs;
                if known {
                    break;
                }
                walked = walk(&root, skip.as_deref());
            }
        }
        let mut done = Synced::default();
        if let Err(e) = sync(&conn, &root, &walked.files, Some(&mut recent), &mut done) {
            eprintln!("hubiod: files not indexed: {e:#}");
        }
        if done.changed {
            generation.fetch_add(1, Ordering::SeqCst);
        }
        let wait = if done.waiting { SETTLE } else { RESCAN };
        match rx.recv_timeout(wait) {
            Ok(Wake::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => return,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Ok(Wake::Changed) => {
                // Une rafale d'écritures : un seul parcours, au calme, et
                // jamais plus d'un par [`PACE`].
                let until = Instant::now() + Duration::from_secs(5);
                loop {
                    let quiet = QUIET.max(PACE.saturating_sub(started.elapsed()));
                    match rx.recv_timeout(quiet) {
                        Ok(Wake::Changed) if Instant::now() < until => {}
                        Ok(Wake::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => return,
                        _ => break,
                    }
                }
            }
        }
    }
}

impl Core {
    /// Parcourt le dossier personnel et met le contenu à jour, tout de
    /// suite, avec la connexion du cœur (sans `--state`, et dans les
    /// essais).
    pub fn scan_files_now(&mut self) -> anyhow::Result<()> {
        let Some(home) = self.home_dir.clone() else {
            return Ok(());
        };
        let root = open_home(&home)?;
        let skip = self.index.path().and_then(|db| state_under(&home, db));
        let walked = walk(&root, skip.as_deref());
        let mut done = Synced::default();
        let result = sync(self.index.conn()?, &root, &walked.files, None, &mut done);
        if done.changed {
            self.index.content.generation.fetch_add(1, Ordering::SeqCst);
        }
        result
    }

    /// Lance le fil qui suit les fichiers de l'utilisateur (après
    /// `set_home` et `open_state`). Sans dossier d'état, l'index est en
    /// mémoire et ne se partage pas : un seul parcours, tout de suite.
    pub fn watch_files(&mut self) -> anyhow::Result<()> {
        let Some(home) = self.home_dir.clone() else {
            return Ok(());
        };
        let Some(db) = self.index.path().map(Path::to_path_buf) else {
            return self.scan_files_now();
        };
        let (tx, rx) = mpsc::channel();
        let generation = self.index.content.generation.clone();
        let events = tx.clone();
        std::thread::Builder::new()
            .name("hubiod-files".into())
            .spawn(move || watch(db, home, generation, rx, events))?;
        self.index.content.watcher = Some(Watcher { stop: tx });
        Ok(())
    }
}
