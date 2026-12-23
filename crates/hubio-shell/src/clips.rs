//! What the user copied lately, to paste again (Super+V).
//!
//! Kept in memory only: nothing is written, nothing goes to the core or to
//! an agent, and it all goes when the shell stops. Only the home page can
//! read it (`hubio://shell/clips`), never an app. Settings › Interface turns
//! it off, which forgets it.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

/// How many copies are kept.
const MAX: usize = 60;
/// A longer text is copied, but not kept.
const MAX_BYTES: usize = 200_000;
/// What the list shows of a long text.
const EXCERPT: usize = 600;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Clip {
    id: u64,
    text: String,
    at_ms: u64,
}

#[derive(Default)]
struct State {
    next: u64,
    off: bool,
    /// The latest first.
    clips: VecDeque<Clip>,
}

#[derive(Default)]
pub struct Clips(Mutex<State>);

impl Clips {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Something was copied, in the home page, an app or a Web page.
    pub fn remember(&self, text: &str) {
        let mut s = self.lock();
        if s.off || text.trim().is_empty() || text.len() > MAX_BYTES {
            return;
        }
        // Copied again: it comes back to the top, once.
        s.clips.retain(|c| c.text != text);
        s.next += 1;
        let clip = Clip {
            id: s.next,
            text: text.to_owned(),
            at_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as u64),
        };
        s.clips.push_front(clip);
        s.clips.truncate(MAX);
    }

    pub fn text(&self, id: u64) -> Option<String> {
        self.lock()
            .clips
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.text.clone())
    }

    pub fn latest(&self) -> Option<String> {
        self.lock().clips.front().map(|c| c.text.clone())
    }

    /// Forgets one copy, or all of them.
    pub fn forget(&self, id: Option<u64>) {
        self.lock().clips.retain(|c| id.is_some_and(|i| c.id != i));
    }

    /// Settings › Interface: turned off, nothing is kept.
    pub fn set_on(&self, on: bool) {
        let mut s = self.lock();
        s.off = !on;
        if !on {
            s.clips.clear();
        }
    }

    pub fn list(&self) -> Value {
        let s = self.lock();
        let clips: Vec<Value> = s
            .clips
            .iter()
            .map(|c| {
                let excerpt: String = c.text.chars().take(EXCERPT).collect();
                json!({
                    "id": c.id,
                    "text": excerpt,
                    "characters": c.text.chars().count(),
                    "lines": c.text.lines().count(),
                    "at_ms": c.at_ms,
                })
            })
            .collect();
        json!({ "on": !s.off, "clips": clips })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(c: &Clips) -> Vec<String> {
        c.list()["clips"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["text"].as_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn the_latest_copies_come_first_and_once() {
        let c = Clips::default();
        for t in ["one", "two", "  ", "one"] {
            c.remember(t);
        }
        assert_eq!(texts(&c), ["one", "two"]);
        let id = c.list()["clips"][1]["id"].as_u64().unwrap();
        assert_eq!(c.text(id).as_deref(), Some("two"));
        c.forget(Some(id));
        assert_eq!(texts(&c), ["one"]);
        assert_eq!(c.text(id), None);
        c.forget(None);
        assert!(texts(&c).is_empty());
    }

    #[test]
    fn it_stays_small_and_off_when_turned_off() {
        let c = Clips::default();
        c.remember(&"x".repeat(MAX_BYTES + 1));
        assert!(texts(&c).is_empty());
        for i in 0..MAX + 5 {
            c.remember(&format!("copy {i}"));
        }
        assert_eq!(texts(&c).len(), MAX);
        let long = "é".repeat(EXCERPT + 10);
        c.remember(&long);
        let list = c.list();
        assert_eq!(
            list["clips"][0]["text"].as_str().unwrap().chars().count(),
            EXCERPT
        );
        let id = list["clips"][0]["id"].as_u64().unwrap();
        assert_eq!(c.text(id), Some(long));
        c.set_on(false);
        c.remember("secret");
        assert_eq!(c.list(), json!({ "on": false, "clips": [] }));
    }
}
