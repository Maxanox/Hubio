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

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::Duration;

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

/// Les fichiers dont le texte est indexé, par leur extension.
const TEXT_EXTENSIONS: [&str; 34] = [
    "md", "markdown", "txt", "text", "csv", "tsv", "json", "toml", "yaml", "yml", "xml", "html",
    "htm", "css", "js", "ts", "svelte", "py", "rs", "c", "h", "cpp", "java", "go", "sh", "tex",
    "org", "rst", "log", "ini", "conf", "sql", "srt", "ics",
];
/// Les dossiers qu'on ne parcourt pas (en plus des dossiers cachés).
const SKIPPED_DIRS: [&str; 4] = ["node_modules", "target", "__pycache__", "venv"];

/// Les tables du contenu (appelé par `index::prepare`).
pub(crate) fn prepare(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS doc (
             id INTEGER PRIMARY KEY,
             path TEXT NOT NULL UNIQUE,
             mtime_ms INTEGER NOT NULL,
             size INTEGER NOT NULL,
             indexed INTEGER NOT NULL
         );
         CREATE VIRTUAL TABLE IF NOT EXISTS doc_text USING fts5(
             body,
             tokenize = 'unicode61 remove_diacritics 2'
         );
         INSERT INTO doc_text (doc_text, rank) VALUES ('secure-delete', 1);",
    )
}

/// Un fichier vu sous `~`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Seen {
    /// `~/Documents/a.md`.
    path: String,
    mtime_ms: i64,
    size: i64,
}

fn has_text(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.')
        .is_some_and(|(_, ext)| TEXT_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
}

/// Parcourt `home` : les fichiers (au plus [`MAX_FILES`], en largeur : les
/// moins profonds d'abord) et les dossiers parcourus. Ni fichier ou dossier
/// caché, ni lien symbolique, ni nom qui n'est pas du texte.
fn walk(home: &Path) -> (Vec<Seen>, Vec<PathBuf>) {
    let mut files = Vec::new();
    let mut dirs = vec![home.to_path_buf()];
    let mut level: Vec<(PathBuf, String)> = vec![(home.to_path_buf(), "~".to_owned())];
    for _ in 0..=MAX_DEPTH {
        let mut next = Vec::new();
        for (dir, shown) in &level {
            let Ok(entries) = std::fs::read_dir(dir) else {
                continue;
            };
            let mut entries: Vec<_> = entries.flatten().collect();
            entries.sort_by_key(std::fs::DirEntry::file_name);
            for entry in entries {
                let Ok(name) = entry.file_name().into_string() else {
                    continue;
                };
                if name.starts_with('.') || name.chars().any(char::is_control) {
                    continue;
                }
                // Le genre de l'entrée elle-même : un lien n'est pas suivi.
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                let path = format!("{shown}/{name}");
                if kind.is_dir() {
                    if !SKIPPED_DIRS.contains(&name.as_str()) && dirs.len() < MAX_DIRS {
                        dirs.push(entry.path());
                        next.push((entry.path(), path));
                    }
                } else if kind.is_file() {
                    if files.len() >= MAX_FILES {
                        return (files, dirs);
                    }
                    let Ok(meta) = entry.metadata() else {
                        continue;
                    };
                    let mtime_ms = meta
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map_or(0, |d| d.as_millis() as i64);
                    files.push(Seen {
                        path,
                        mtime_ms,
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
    (files, dirs)
}

/// Le début du texte d'un fichier, s'il en a un : ni lien symbolique
/// (remplacé depuis le parcours), ni binaire.
fn read_text(home: &Path, path: &str) -> Option<String> {
    use std::os::unix::fs::OpenOptionsExt;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(home.join(path.strip_prefix("~/")?))
        .ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_TEXT as u64).read_to_end(&mut bytes).ok()?;
    if bytes.contains(&0) {
        return None;
    }
    // Coupé au milieu d'un caractère : la fin est refaite.
    let text = String::from_utf8_lossy(&bytes);
    let odd = text.chars().filter(|c| *c == '\u{fffd}').count();
    (odd <= 4 + text.len() / 200).then(|| text.into_owned())
}

/// Rapproche `doc` et `doc_text` de ce qui a été vu : lit ce qui est neuf
/// ou a changé, efface ce qui n'est plus. `true` si la liste des fichiers
/// (chemins ou dates) a changé.
fn sync(conn: &Connection, home: &Path, seen: &[Seen]) -> anyhow::Result<bool> {
    let known: HashMap<String, (i64, i64, i64)> = conn
        .prepare("SELECT path, id, mtime_ms, size FROM doc")?
        .query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?))))?
        .collect::<Result<_, _>>()?;
    let mut changed = false;
    // Un texte remplacé ou effacé : à effacer vraiment du fichier.
    let mut scrub = false;
    let todo: Vec<&Seen> = seen
        .iter()
        .filter(|s| {
            known
                .get(&s.path)
                .is_none_or(|(_, mtime, size)| *mtime != s.mtime_ms || *size != s.size)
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
                "INSERT INTO doc (id, path, mtime_ms, size, indexed) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT (path) DO UPDATE SET mtime_ms = excluded.mtime_ms,
                     size = excluded.size, indexed = excluded.indexed",
                rusqlite::params![old, s.path, s.mtime_ms, s.size, text.is_some()],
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
        changed = true;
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
        changed = true;
        scrub = true;
    }
    if scrub {
        // Le texte effacé ne reste pas dans FTS5 (le WAL est tronqué par le
        // cœur, à son prochain rapprochement).
        conn.execute_batch("INSERT INTO doc_text (doc_text) VALUES ('optimize');")?;
    }
    Ok(changed)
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

/// Le fil : parcourt, attend qu'un dossier bouge, reparcourt.
fn watch(
    db: PathBuf,
    home: PathBuf,
    generation: Arc<AtomicU64>,
    rx: mpsc::Receiver<Wake>,
    events: mpsc::Sender<Wake>,
) {
    use notify::Watcher as _;
    let conn = match Connection::open(&db) {
        Ok(conn) => conn,
        Err(e) => {
            eprintln!("hubiod: files not followed ({}: {e})", db.display());
            return;
        }
    };
    let _ = conn.busy_timeout(Duration::from_secs(10));
    let _ = conn.execute_batch("PRAGMA secure_delete = ON; PRAGMA synchronous = NORMAL;");
    // Sans surveillance (inotify refusé), il reste le parcours régulier.
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        // Une lecture (la nôtre, par exemple) ne change rien.
        if event.is_ok_and(|e| !matches!(e.kind, notify::EventKind::Access(_))) {
            let _ = events.send(Wake::Changed);
        }
    })
    .map_err(|e| eprintln!("hubiod: folders not watched ({e}): read again every 5 minutes"))
    .ok();
    let mut watched: std::collections::HashSet<PathBuf> = Default::default();
    loop {
        let (seen, dirs) = walk(&home);
        match sync(&conn, &home, &seen) {
            Ok(true) => {
                generation.fetch_add(1, Ordering::SeqCst);
            }
            Ok(false) => {}
            Err(e) => eprintln!("hubiod: files not indexed: {e:#}"),
        }
        // Les dossiers neufs sont surveillés (un par un : pas les dossiers
        // cachés) ; un dossier disparu quitte la surveillance tout seul.
        watched.retain(|d| dirs.contains(d));
        for dir in &dirs {
            if let Some(w) = watcher.as_mut()
                && !watched.contains(dir)
                && w.watch(dir, notify::RecursiveMode::NonRecursive).is_ok()
            {
                watched.insert(dir.clone());
            }
        }
        match rx.recv_timeout(RESCAN) {
            Ok(Wake::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => return,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Ok(Wake::Changed) => {
                // Une rafale d'écritures : un seul parcours, au calme.
                let until = std::time::Instant::now() + Duration::from_secs(5);
                loop {
                    match rx.recv_timeout(QUIET) {
                        Ok(Wake::Changed) if std::time::Instant::now() < until => {}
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
        let (seen, _) = walk(&home);
        if sync(self.index.conn()?, &home, &seen)? {
            self.index.content.generation.fetch_add(1, Ordering::SeqCst);
        }
        Ok(())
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
