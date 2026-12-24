//! The small things the home page keeps from one start to the next: how the
//! folders are shown, where the split is, the emoji used last. The engine
//! keeps no storage on disk for `hubio://` addresses, so the shell does, in
//! the folder of the Web's data (`--web-data`), and hands them back before
//! the page's own code runs (`hubio://ui/kept.js`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const FILE: &str = "home.json";
const MAX_NAMES: usize = 32;
const MAX_VALUE: usize = 8 * 1024;

#[derive(Default)]
pub struct HomeKept {
    file: Option<PathBuf>,
    values: Mutex<BTreeMap<String, String>>,
}

impl HomeKept {
    /// Reads what is kept in this folder; none: in memory only.
    pub fn open(dir: Option<&Path>) -> Self {
        let file = dir.map(|d| d.join(FILE));
        let values = file
            .as_deref()
            .and_then(|f| std::fs::read(f).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Self {
            file,
            values: Mutex::new(values),
        }
    }

    pub fn keep(&self, name: &str, value: &str) -> Result<(), String> {
        if name.is_empty() || name.len() > 64 || value.len() > MAX_VALUE {
            return Err("a short name, and at most 8 KB".into());
        }
        let mut values = self.values.lock().expect("home lock");
        if values.get(name).is_some_and(|v| v == value) {
            return Ok(());
        }
        if !values.contains_key(name) && values.len() >= MAX_NAMES {
            return Err("too many things kept".into());
        }
        values.insert(name.to_owned(), value.to_owned());
        let Some(file) = &self.file else {
            return Ok(());
        };
        let part = file.with_extension("json.part");
        let bytes = serde_json::to_vec(&*values).expect("a map of texts");
        file.parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&part, bytes))
            .and_then(|()| std::fs::rename(&part, file))
            .map_err(|e| format!("not kept: {e}"))
    }

    /// The script the page runs first.
    pub fn script(&self) -> String {
        let values = self.values.lock().expect("home lock");
        let json = serde_json::to_string(&*values).expect("a map of texts");
        format!("window.hubioKept = {json};\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_home_page_keeps_is_there_at_the_next_start() {
        let dir = tempfile::tempdir().unwrap();
        let kept = HomeKept::open(Some(dir.path()));
        assert_eq!(kept.script(), "window.hubioKept = {};\n");
        kept.keep("files", r#"{"grid":true}"#).unwrap();
        assert!(kept.keep("files", &"x".repeat(MAX_VALUE + 1)).is_err());
        assert!(kept.keep("", "x").is_err());
        let again = HomeKept::open(Some(dir.path()));
        assert_eq!(
            again.script(),
            "window.hubioKept = {\"files\":\"{\\\"grid\\\":true}\"};\n"
        );
    }

    #[test]
    fn a_damaged_file_is_as_nothing_kept() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), "{oops").unwrap();
        let kept = HomeKept::open(Some(dir.path()));
        kept.keep("a", "b").unwrap();
        assert!(HomeKept::open(Some(dir.path())).script().contains("\"b\""));
    }
}
