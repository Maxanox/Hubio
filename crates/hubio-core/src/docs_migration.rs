//! Notes became docs (2026-12-16): Maxence wants no "note" left in the OS.
//!
//! When the core starts, before it reads its state, this moves what the
//! user had under the old names to the new ones, once (running it again
//! changes nothing):
//!
//! - the folder `~/Documents/Notes` → `~/Documents/Docs` (a file that
//!   would overwrite another stays where it was, and says so);
//! - the app `org.hubio.notes` → `org.hubio.docs` and the agent
//!   `org.hubio.note-taker` → `org.hubio.folder-summarizer`, with their
//!   paths, in the JSON state files (hubs, components, Home, recent uses,
//!   widgets, Web pages, settings);
//! - the app's own data (`appdata/org.hubio.notes`, its keys that name a
//!   path) and the paths of `docs.db`.
//!
//! A hub saved with `notes` and members of kind `note` is read by serde
//! aliases (`Hub::docs`, `MemberKind::Doc`); the catalog (`index.db`) is
//! rebuilt by its new version. The audit log is never touched: its hash
//! chain must stay whole, so its old events keep their old names.

use std::path::{Path, PathBuf};

/// The JSON state files that can name the app, the agent or a path.
const STATE_FILES: &[&str] = &[
    "hubs.json",
    "components.json",
    "home.json",
    "recent.json",
    "app-previews.json",
    "user-widgets.json",
    "web_pages.json",
    "settings.json",
];

/// Written once everything moved: the migration doesn't run again (a
/// `~/Documents/Notes` the user makes later stays theirs).
const DONE: &str = "docs-migrated";

const OLD_APP: &str = "org.hubio.notes";
const NEW_APP: &str = "org.hubio.docs";
pub(crate) const OLD_AGENT: &str = "org.hubio.note-taker";
pub(crate) const NEW_AGENT: &str = "org.hubio.folder-summarizer";
const OLD_DIR: &str = "~/Documents/Notes";
const NEW_DIR: &str = "~/Documents/Docs";

/// What to rename: the ids always, the paths only once the folder moved,
/// and first the files that had to take a free name.
#[derive(Default)]
struct Renames {
    paths: bool,
    /// `~/Documents/Notes/a.md` → `~/Documents/Docs/a (2).md`.
    files: Vec<(String, String)>,
}

/// Runs once (a marker in the state folder). `user_dirs` are the folders of
/// the user's own apps, agents and services: their manifests, grants and
/// pages can name the old folder or ids. A step that fails is logged and
/// the marker isn't written: the next start tries again (every step can run
/// twice).
pub fn migrate(state: &Path, home: Option<&Path>, user_dirs: &[PathBuf]) {
    if state.join(DONE).exists() {
        return;
    }
    let mut ok = true;
    let mut renames = Renames::default();
    match home {
        Some(home) => match move_folder(home) {
            Ok(files) => {
                renames.paths = true;
                renames.files = files;
            }
            Err(e) => {
                ok = false;
                eprintln!(
                    "hubiod: ~/Documents/Notes not moved to ~/Documents/Docs ({e:#}): paths kept"
                );
            }
        },
        // Without a home, nothing was there to move.
        None => renames.paths = true,
    }
    let mut files: Vec<PathBuf> = STATE_FILES.iter().map(|n| state.join(n)).collect();
    for dir in user_dirs {
        user_files(dir, 0, &mut files);
    }
    for path in files {
        if let Err(e) = rewrite_file(&path, &renames) {
            ok = false;
            eprintln!("hubiod: {} not migrated to Docs ({e:#})", path.display());
        }
    }
    if let Err(e) = move_app_data(state, &renames) {
        ok = false;
        eprintln!("hubiod: the Docs app's data not migrated ({e:#})");
    }
    if let Err(e) = rewrite_docs_db(&state.join("docs.db"), &renames) {
        ok = false;
        eprintln!("hubiod: docs.db not migrated ({e:#})");
    }
    if ok && std::fs::create_dir_all(state).is_ok() {
        let _ = std::fs::write(state.join(DONE), "notes became docs (2026-12-16)\n");
    }
}

/// The text files of a user component folder (manifests, grants, pages,
/// scripts), two levels deep at most.
fn user_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() && depth < 3 {
            user_files(&path, depth + 1, out);
        } else if kind.is_file()
            && path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                matches!(
                    e,
                    "toml" | "json" | "md" | "html" | "js" | "css" | "svelte" | "ts"
                )
            })
            && entry.metadata().is_ok_and(|m| m.len() < 4 << 20)
        {
            out.push(path);
        }
    }
}

/// The new names in a text: whole identifiers and whole paths only
/// (`org.hubio.notes`, not `org.hubio.notes2`; `~/Documents/Notes/a.md` and
/// `fs:~/Documents/Notes:write`, not `~/Documents/NotesX`).
fn rename(text: &str, r: &Renames) -> String {
    let mut out = replace_id(text, OLD_APP, NEW_APP);
    out = replace_id(&out, OLD_AGENT, NEW_AGENT);
    if r.paths {
        for (old, new) in &r.files {
            out = out.replace(old.as_str(), new);
        }
        out = replace_id(&out, OLD_DIR, NEW_DIR);
    }
    out
}

/// `old` → `new` where `old` is not followed by a character of an
/// identifier or a file name (letter, digit, `-`, `_`, ` `, `.`+letter).
fn replace_id(text: &str, old: &str, new: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find(old) {
        let after = &rest[i + old.len()..];
        let mut next = after.chars();
        let whole = match next.next() {
            None => true,
            Some(c) if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' => false,
            Some('.') => !next.next().is_some_and(char::is_alphanumeric),
            Some(_) => true,
        };
        out.push_str(&rest[..i]);
        out.push_str(if whole { new } else { old });
        rest = after;
    }
    out.push_str(rest);
    out
}

fn rewrite_file(path: &Path, r: &Renames) -> anyhow::Result<()> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Ok(());
    };
    let renamed = rename(&text, r);
    if renamed != text {
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(".docs-tmp");
        let tmp = PathBuf::from(tmp);
        std::fs::write(&tmp, renamed)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(path)?.permissions().mode();
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(mode))?;
        }
        std::fs::rename(tmp, path)?;
    }
    Ok(())
}

/// `~/Documents/Notes` becomes `~/Documents/Docs`: renamed whole (a link
/// too: the link moves, not what it points to) if the new folder doesn't
/// exist, otherwise file by file. A file whose name is taken gets a free
/// one (`a (2).md`), returned as `(old path, new path)` so that what
/// names it follows. Never over a file.
fn move_folder(home: &Path) -> anyhow::Result<Vec<(String, String)>> {
    let old = home.join("Documents/Notes");
    let new = home.join("Documents/Docs");
    let Ok(meta) = std::fs::symlink_metadata(&old) else {
        return Ok(Vec::new());
    };
    if std::fs::symlink_metadata(&new).is_err() {
        std::fs::rename(&old, &new)?;
        return Ok(Vec::new());
    }
    anyhow::ensure!(
        meta.is_dir(),
        "~/Documents/Notes is a link and ~/Documents/Docs exists"
    );
    anyhow::ensure!(
        std::fs::metadata(&new)?.is_dir(),
        "~/Documents/Docs is not a folder"
    );
    let mut renamed = Vec::new();
    for entry in std::fs::read_dir(&old)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let mut to = new.join(&name);
        if std::fs::symlink_metadata(&to).is_ok() {
            let (stem, ext) = match name.rfind('.') {
                Some(i) if i > 0 => (&name[..i], &name[i..]),
                _ => (name.as_str(), ""),
            };
            let free = (2..1000)
                .map(|n| format!("{stem} ({n}){ext}"))
                .find(|n| std::fs::symlink_metadata(new.join(n)).is_err())
                .ok_or_else(|| anyhow::anyhow!("no free name for {name}"))?;
            to = new.join(&free);
            renamed.push((format!("{OLD_DIR}/{name}"), format!("{NEW_DIR}/{free}")));
        }
        std::fs::rename(entry.path(), to)?;
    }
    std::fs::remove_dir(&old)?;
    Ok(renamed)
}

/// The app's key-value data and database move with its new id; its keys
/// and values that name a doc follow the folder.
fn move_app_data(state: &Path, r: &Renames) -> anyhow::Result<()> {
    let old = state.join("appdata").join(OLD_APP);
    let new = state.join("appdata").join(NEW_APP);
    if old.is_dir() {
        anyhow::ensure!(
            !new.exists(),
            "both appdata/{OLD_APP} and appdata/{NEW_APP} exist"
        );
        std::fs::rename(&old, &new)?;
    }
    let kv = new.join("kv.db");
    if !kv.is_file() {
        return Ok(());
    }
    let conn = rusqlite::Connection::open(&kv)?;
    // The Docs app's own key for the last doc opened (was `last-note/…`).
    conn.execute(
        "UPDATE OR REPLACE kv SET key = 'last-doc/' || substr(key, 11) WHERE key LIKE 'last-note/%'",
        [],
    )?;
    if r.paths {
        let mut pairs: Vec<(String, String)> = r.files.clone();
        pairs.push((format!("{OLD_DIR}/"), format!("{NEW_DIR}/")));
        for (from, to) in pairs {
            conn.execute(
                "UPDATE OR REPLACE kv SET key = replace(key, ?1, ?2), value = replace(value, ?1, ?2)
                 WHERE instr(key, ?1) > 0 OR instr(value, ?1) > 0",
                rusqlite::params![from, to],
            )?;
        }
    }
    Ok(())
}

fn rewrite_docs_db(path: &Path, r: &Renames) -> anyhow::Result<()> {
    if !path.is_file() || !r.paths {
        return Ok(());
    }
    let conn = rusqlite::Connection::open(path)?;
    for (from, to) in &r.files {
        conn.execute(
            "UPDATE OR IGNORE doc SET path = ?2 WHERE path = ?1",
            rusqlite::params![from, to],
        )?;
    }
    conn.execute(
        "UPDATE OR IGNORE doc SET path = ?2 || substr(path, ?3) WHERE substr(path, 1, ?4) = ?1",
        rusqlite::params![
            format!("{OLD_DIR}/"),
            format!("{NEW_DIR}/"),
            OLD_DIR.len() as i64 + 2,
            OLD_DIR.len() as i64 + 1
        ],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_change_whole_identifiers_and_paths_only() {
        let text = r#"{"target":"org.hubio.notes","v":"org.hubio.notes#list","x":"org.hubio.notes2",
            "a":"org.hubio.note-taker","p":"~/Documents/Notes/L.md","d":"~/Documents/Notes","o":"~/Documents/NotesX/a",
            "c":"fs:~/Documents/Notes:write","w":"https://x.org/Documents/Notes/a","s":"~/Documents/Notes copy/a"}"#;
        let all = Renames {
            paths: true,
            files: Vec::new(),
        };
        let out = rename(text, &all);
        assert!(out.contains(r#""target":"org.hubio.docs""#), "{out}");
        assert!(out.contains(r#""v":"org.hubio.docs#list""#), "{out}");
        assert!(out.contains(r#""x":"org.hubio.notes2""#), "{out}");
        assert!(
            out.contains(r#""a":"org.hubio.folder-summarizer""#),
            "{out}"
        );
        assert!(out.contains(r#""p":"~/Documents/Docs/L.md""#), "{out}");
        assert!(out.contains(r#""d":"~/Documents/Docs""#), "{out}");
        assert!(out.contains(r#""o":"~/Documents/NotesX/a""#), "{out}");
        assert!(out.contains(r#""c":"fs:~/Documents/Docs:write""#), "{out}");
        assert!(
            out.contains(r#""w":"https://x.org/Documents/Notes/a""#),
            "{out}"
        );
        assert!(out.contains(r#""s":"~/Documents/Notes copy/a""#), "{out}");
        assert_eq!(rename(&out, &all), out, "twice changes nothing");
        // The folder didn't move: ids change, paths stay.
        let ids = rename(text, &Renames::default());
        assert!(
            ids.contains("org.hubio.docs") && ids.contains("~/Documents/Notes/L.md"),
            "{ids}"
        );
    }

    #[test]
    fn the_folder_moves_and_never_overwrites() {
        let home = tempfile::tempdir().unwrap();
        let notes = home.path().join("Documents/Notes");
        std::fs::create_dir_all(&notes).unwrap();
        std::fs::write(notes.join("a.md"), "a").unwrap();
        assert!(move_folder(home.path()).unwrap().is_empty());
        assert!(!notes.exists());
        let docs = home.path().join("Documents/Docs");
        assert_eq!(std::fs::read_to_string(docs.join("a.md")).unwrap(), "a");

        // Both exist: file by file, a taken name gets a free one.
        std::fs::create_dir_all(&notes).unwrap();
        std::fs::write(notes.join("a.md"), "old a").unwrap();
        std::fs::write(notes.join("b.md"), "b").unwrap();
        let renamed = move_folder(home.path()).unwrap();
        assert_eq!(
            renamed,
            [(
                "~/Documents/Notes/a.md".to_owned(),
                "~/Documents/Docs/a (2).md".to_owned()
            )]
        );
        assert!(!notes.exists());
        assert_eq!(std::fs::read_to_string(docs.join("a.md")).unwrap(), "a");
        assert_eq!(
            std::fs::read_to_string(docs.join("a (2).md")).unwrap(),
            "old a"
        );
        assert_eq!(std::fs::read_to_string(docs.join("b.md")).unwrap(), "b");
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_folder_moves_as_a_link() {
        let home = tempfile::tempdir().unwrap();
        let elsewhere = home.path().join("Sync/Notes");
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::write(elsewhere.join("a.md"), "a").unwrap();
        std::fs::create_dir_all(home.path().join("Documents")).unwrap();
        std::os::unix::fs::symlink(&elsewhere, home.path().join("Documents/Notes")).unwrap();
        move_folder(home.path()).unwrap();
        let docs = home.path().join("Documents/Docs");
        assert!(
            std::fs::symlink_metadata(&docs)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert!(elsewhere.join("a.md").exists());
    }

    #[test]
    fn state_files_app_data_and_docs_db_follow_once() {
        let state = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let s = state.path();
        std::fs::create_dir_all(home.path().join("Documents/Notes")).unwrap();
        std::fs::write(home.path().join("Documents/Notes/L.md"), "# L").unwrap();
        std::fs::write(
            s.join("hubs.json"),
            r#"{"hubs":{"a":{"notes":[{"path":"~/Documents/Notes/L.md"}],"members":[{"kind":"app","target":"org.hubio.notes"}]}}}"#,
        )
        .unwrap();
        let user_apps = s.join("user-apps");
        std::fs::create_dir_all(user_apps.join("user.notebook")).unwrap();
        std::fs::write(
            user_apps.join("user.notebook/hubio.toml"),
            "capabilities = [\"fs:~/Documents/Notes:write\"]\n",
        )
        .unwrap();
        let app = s.join("appdata").join(OLD_APP);
        std::fs::create_dir_all(&app).unwrap();
        {
            let c = rusqlite::Connection::open(app.join("kv.db")).unwrap();
            c.execute_batch(
                "CREATE TABLE kv (key TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL) WITHOUT ROWID;
                 INSERT INTO kv VALUES ('seen-rev/~/Documents/Notes/L.md', '3');
                 INSERT INTO kv VALUES ('last-note/a', '\"~/Documents/Notes/L.md\"');",
            )
            .unwrap();
        }
        {
            let c = rusqlite::Connection::open(s.join("docs.db")).unwrap();
            c.execute_batch(
                "CREATE TABLE doc (doc TEXT PRIMARY KEY, path TEXT NOT NULL UNIQUE);
                 INSERT INTO doc VALUES ('d1', '~/Documents/Notes/L.md');",
            )
            .unwrap();
        }
        migrate(s, Some(home.path()), std::slice::from_ref(&user_apps));
        assert!(home.path().join("Documents/Docs/L.md").exists());
        let hubs = std::fs::read_to_string(s.join("hubs.json")).unwrap();
        assert!(
            hubs.contains("~/Documents/Docs/L.md") && hubs.contains("org.hubio.docs"),
            "{hubs}"
        );
        let manifest = std::fs::read_to_string(user_apps.join("user.notebook/hubio.toml")).unwrap();
        assert!(manifest.contains("fs:~/Documents/Docs:write"), "{manifest}");
        let kv = rusqlite::Connection::open(s.join("appdata").join(NEW_APP).join("kv.db")).unwrap();
        let keys: Vec<(String, String)> = kv
            .prepare("SELECT key, value FROM kv ORDER BY key")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(
            keys,
            [
                (
                    "last-doc/a".to_owned(),
                    "\"~/Documents/Docs/L.md\"".to_owned()
                ),
                ("seen-rev/~/Documents/Docs/L.md".to_owned(), "3".to_owned())
            ]
        );
        let docs = rusqlite::Connection::open(s.join("docs.db")).unwrap();
        let path: String = docs
            .query_row("SELECT path FROM doc", [], |r| r.get(0))
            .unwrap();
        assert_eq!(path, "~/Documents/Docs/L.md");
        assert!(s.join(DONE).exists());
        // Done once: a ~/Documents/Notes made later stays the user's.
        std::fs::create_dir_all(home.path().join("Documents/Notes")).unwrap();
        migrate(s, Some(home.path()), &[]);
        assert!(home.path().join("Documents/Notes").exists());
    }

    #[test]
    fn paths_stay_when_the_folder_could_not_move() {
        let state = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let s = state.path();
        // A file where the folder should go: the move fails.
        std::fs::create_dir_all(home.path().join("Documents/Notes")).unwrap();
        std::fs::write(home.path().join("Documents/Docs"), "x").unwrap();
        std::fs::write(
            s.join("hubs.json"),
            r#"{"p":"~/Documents/Notes/L.md","a":"org.hubio.notes"}"#,
        )
        .unwrap();
        migrate(s, Some(home.path()), &[]);
        let hubs = std::fs::read_to_string(s.join("hubs.json")).unwrap();
        assert!(
            hubs.contains("~/Documents/Notes/L.md") && hubs.contains("org.hubio.docs"),
            "{hubs}"
        );
        assert!(!s.join(DONE).exists(), "tried again at the next start");
    }
}
