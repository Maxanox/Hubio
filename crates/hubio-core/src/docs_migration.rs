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

use std::path::Path;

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

const OLD_APP: &str = "org.hubio.notes";
const NEW_APP: &str = "org.hubio.docs";
const OLD_AGENT: &str = "org.hubio.note-taker";
const NEW_AGENT: &str = "org.hubio.folder-summarizer";
const OLD_DIR: &str = "/Documents/Notes";
const NEW_DIR: &str = "/Documents/Docs";

/// Runs every step; a step that fails is logged, the others still run.
pub(crate) fn migrate(state: &Path, home: Option<&Path>) {
    if let Some(home) = home
        && let Err(e) = move_folder(home)
    {
        eprintln!("hubiod: ~/Documents/Notes not moved to ~/Documents/Docs ({e:#})");
    }
    for name in STATE_FILES {
        if let Err(e) = rewrite_file(&state.join(name)) {
            eprintln!("hubiod: {name} not migrated to Docs ({e:#})");
        }
    }
    if let Err(e) = move_app_data(state) {
        eprintln!("hubiod: the Docs app's data not migrated ({e:#})");
    }
    if let Err(e) = rewrite_docs_db(&state.join("docs.db")) {
        eprintln!("hubiod: docs.db not migrated ({e:#})");
    }
}

/// The new names in a text: whole identifiers only (`org.hubio.notes`, not
/// `org.hubio.notes2`), and paths of the old folder.
pub(crate) fn rename(text: &str) -> String {
    let mut out = replace_id(text, OLD_APP, NEW_APP);
    out = replace_id(&out, OLD_AGENT, NEW_AGENT);
    for end in ['/', '"'] {
        out = out.replace(&format!("{OLD_DIR}{end}"), &format!("{NEW_DIR}{end}"));
    }
    out
}

/// `old` → `new` where `old` is not followed by a character of an
/// identifier (letter, digit, `-`, `_`, `.`+letter).
fn replace_id(text: &str, old: &str, new: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find(old) {
        let after = &rest[i + old.len()..];
        let mut next = after.chars();
        let whole = match next.next() {
            None => true,
            Some(c) if c.is_alphanumeric() || c == '-' || c == '_' => false,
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

fn rewrite_file(path: &Path) -> anyhow::Result<()> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Ok(());
    };
    let renamed = rename(&text);
    if renamed != text {
        let tmp = path.with_extension("json.docs-tmp");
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

/// `~/Documents/Notes` becomes `~/Documents/Docs`: renamed whole if the new
/// folder doesn't exist, otherwise file by file (never over a file).
fn move_folder(home: &Path) -> anyhow::Result<()> {
    let old = home.join("Documents/Notes");
    let new = home.join("Documents/Docs");
    // A link would lead elsewhere: left alone.
    let Ok(meta) = std::fs::symlink_metadata(&old) else {
        return Ok(());
    };
    if !meta.is_dir() {
        return Ok(());
    }
    if std::fs::symlink_metadata(&new).is_err() {
        std::fs::rename(&old, &new)?;
        return Ok(());
    }
    let mut kept = 0;
    for entry in std::fs::read_dir(&old)? {
        let entry = entry?;
        let to = new.join(entry.file_name());
        if std::fs::symlink_metadata(&to).is_ok() {
            kept += 1;
            continue;
        }
        std::fs::rename(entry.path(), to)?;
    }
    if kept == 0 {
        std::fs::remove_dir(&old)?;
    } else {
        eprintln!(
            "hubiod: {kept} file(s) left in ~/Documents/Notes: a file of the same name is already in ~/Documents/Docs"
        );
    }
    Ok(())
}

/// The app's key-value data and database move with its new id; its keys
/// and values that name a doc follow the folder.
fn move_app_data(state: &Path) -> anyhow::Result<()> {
    let old = state.join("appdata").join(OLD_APP);
    let new = state.join("appdata").join(NEW_APP);
    if old.is_dir() && !new.exists() {
        std::fs::rename(&old, &new)?;
    }
    let kv = new.join("kv.db");
    if !kv.is_file() {
        return Ok(());
    }
    let conn = rusqlite::Connection::open(&kv)?;
    let like = format!("%{OLD_DIR}/%");
    let (from, to) = (format!("{OLD_DIR}/"), format!("{NEW_DIR}/"));
    conn.execute(
        "UPDATE OR REPLACE kv SET key = replace(key, ?1, ?2), value = replace(value, ?1, ?2)
         WHERE key LIKE ?3 OR value LIKE ?3",
        rusqlite::params![from, to, like],
    )?;
    // The Docs app's own key for the last doc opened (was `last-note/…`).
    conn.execute(
        "UPDATE OR REPLACE kv SET key = 'last-doc/' || substr(key, 11) WHERE key LIKE 'last-note/%'",
        [],
    )?;
    Ok(())
}

fn rewrite_docs_db(path: &Path) -> anyhow::Result<()> {
    if !path.is_file() {
        return Ok(());
    }
    let conn = rusqlite::Connection::open(path)?;
    conn.execute(
        "UPDATE OR IGNORE doc SET path = replace(path, ?1, ?2) WHERE path LIKE ?3",
        rusqlite::params![
            format!("{OLD_DIR}/"),
            format!("{NEW_DIR}/"),
            format!("%{OLD_DIR}/%")
        ],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_change_whole_identifiers_only() {
        let text = r#"{"target":"org.hubio.notes","v":"org.hubio.notes#list","x":"org.hubio.notes2",
            "a":"org.hubio.note-taker","p":"~/Documents/Notes/L.md","d":"~/Documents/Notes","o":"~/Documents/NotesX/a"}"#;
        let out = rename(text);
        assert!(out.contains(r#""target":"org.hubio.docs""#), "{out}");
        assert!(out.contains(r#""v":"org.hubio.docs#list""#), "{out}");
        assert!(out.contains(r#""x":"org.hubio.notes2""#), "{out}");
        assert!(out.contains(r#""a":"org.hubio.folder-summarizer""#), "{out}");
        assert!(out.contains(r#""p":"~/Documents/Docs/L.md""#), "{out}");
        assert!(out.contains(r#""d":"~/Documents/Docs""#), "{out}");
        assert!(out.contains(r#""o":"~/Documents/NotesX/a""#), "{out}");
        assert_eq!(rename(&out), out, "twice changes nothing");
    }

    #[test]
    fn the_folder_moves_and_never_overwrites() {
        let home = tempfile::tempdir().unwrap();
        let notes = home.path().join("Documents/Notes");
        std::fs::create_dir_all(&notes).unwrap();
        std::fs::write(notes.join("a.md"), "a").unwrap();
        move_folder(home.path()).unwrap();
        assert!(!notes.exists());
        assert_eq!(std::fs::read_to_string(home.path().join("Documents/Docs/a.md")).unwrap(), "a");

        // Both exist: file by file, never over a file.
        std::fs::create_dir_all(&notes).unwrap();
        std::fs::write(notes.join("a.md"), "old a").unwrap();
        std::fs::write(notes.join("b.md"), "b").unwrap();
        move_folder(home.path()).unwrap();
        let docs = home.path().join("Documents/Docs");
        assert_eq!(std::fs::read_to_string(docs.join("a.md")).unwrap(), "a");
        assert_eq!(std::fs::read_to_string(docs.join("b.md")).unwrap(), "b");
        assert_eq!(std::fs::read_to_string(notes.join("a.md")).unwrap(), "old a");
    }

    #[test]
    fn state_files_app_data_and_docs_db_follow() {
        let state = tempfile::tempdir().unwrap();
        let s = state.path();
        std::fs::write(
            s.join("hubs.json"),
            r#"{"hubs":{"a":{"notes":[{"path":"~/Documents/Notes/L.md"}],"members":[{"kind":"app","target":"org.hubio.notes"}]}}}"#,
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
        migrate(s, None);
        let hubs = std::fs::read_to_string(s.join("hubs.json")).unwrap();
        assert!(hubs.contains("~/Documents/Docs/L.md") && hubs.contains("org.hubio.docs"), "{hubs}");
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
                ("last-doc/a".to_owned(), "\"~/Documents/Docs/L.md\"".to_owned()),
                ("seen-rev/~/Documents/Docs/L.md".to_owned(), "3".to_owned())
            ]
        );
        let docs = rusqlite::Connection::open(s.join("docs.db")).unwrap();
        let path: String = docs.query_row("SELECT path FROM doc", [], |r| r.get(0)).unwrap();
        assert_eq!(path, "~/Documents/Docs/L.md");
        // Twice: nothing more changes.
        migrate(s, None);
        assert_eq!(std::fs::read_to_string(s.join("hubs.json")).unwrap(), hubs);
    }
}
