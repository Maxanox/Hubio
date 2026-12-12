//! Ce que l'utilisateur a ouvert dernièrement (apps, hubs, outils du
//! système), pour la page Home : reprendre vite là où on en était.
//!
//! C'est l'interface qui le note (`note_use`), à chaque ouverture ; le cœur
//! le garde dans `<state>/recent.json`. Seul l'utilisateur lit et écrit cette
//! liste : un agent ne voit pas ce que l'on ouvre.

use std::path::{Path, PathBuf};

use hubio_protocol::protocol::UseKind;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::core::{Core, now_ms};

const STATE_FILE: &str = "recent.json";
/// Combien d'ouvertures distinctes on garde.
const KEEP: usize = 48;
const MAX_ID: usize = 200;

/// Une chose ouverte : la dernière fois, et combien de fois.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentUse {
    pub kind: UseKind,
    pub id: String,
    pub at_ms: u64,
    pub count: u64,
}

/// Le plus récent d'abord.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Recent {
    #[serde(default)]
    pub uses: Vec<RecentUse>,
}

impl Recent {
    /// Note une ouverture (la remonte en tête si elle y était déjà).
    pub fn note(&mut self, kind: UseKind, id: &str, at_ms: u64) {
        let count = match self.uses.iter().position(|u| u.kind == kind && u.id == id) {
            Some(i) => self.uses.remove(i).count + 1,
            None => 1,
        };
        self.uses.insert(
            0,
            RecentUse {
                kind,
                id: id.to_owned(),
                at_ms,
                count,
            },
        );
        self.uses.truncate(KEEP);
    }
}

impl Core {
    /// Lit `<dir>/recent.json`. Appelée par `open_state`.
    pub(crate) fn load_recent(&mut self, dir: &Path) {
        let path = dir.join(STATE_FILE);
        // Ce n'est qu'un raccourci : illisible, on repart d'une liste vide.
        self.recent = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        self.recent_path = Some(path);
    }

    fn save_recent(&self) -> anyhow::Result<()> {
        let Some(path) = &self.recent_path else {
            return Ok(());
        };
        let tmp: PathBuf = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(&self.recent)?)?;
        std::fs::rename(tmp, path)?;
        Ok(())
    }

    pub fn note_use(&mut self, kind: UseKind, id: &str) -> anyhow::Result<Value> {
        let id = id.trim();
        anyhow::ensure!(!id.is_empty(), "rien à noter");
        anyhow::ensure!(id.chars().count() <= MAX_ID, "identifiant trop long");
        anyhow::ensure!(!id.chars().any(char::is_control), "identifiant invalide");
        if kind == UseKind::Hub {
            self.hub(id)?;
        }
        self.recent.note(kind, id, now_ms());
        self.save_recent()?;
        // La ligne de temps garde chaque ouverture (`timeline.rs`).
        self.note_moment(kind, id);
        Ok(json!({"noted": true}))
    }

    /// Le plus récent d'abord ; sans les hubs supprimés ou archivés.
    pub fn recent_uses(&self, limit: Option<usize>) -> Value {
        let live = |u: &&RecentUse| {
            u.kind != UseKind::Hub || self.hubs.hubs.get(&u.id).is_some_and(|h| !h.archived)
        };
        let uses: Vec<&RecentUse> = self
            .recent
            .uses
            .iter()
            .filter(live)
            .take(limit.unwrap_or(KEEP))
            .collect();
        json!(uses)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_plus_recent_d_abord_sans_doublon() {
        let mut r = Recent::default();
        r.note(UseKind::App, "org.hubio.notes", 1);
        r.note(UseKind::Tool, "settings", 2);
        r.note(UseKind::App, "org.hubio.notes", 3);
        assert_eq!(r.uses.len(), 2);
        assert_eq!(r.uses[0].id, "org.hubio.notes");
        assert_eq!(r.uses[0].count, 2);
        assert_eq!(r.uses[0].at_ms, 3);
        for i in 0..100 {
            r.note(UseKind::Native, &format!("n{i}"), 10 + i);
        }
        assert_eq!(r.uses.len(), KEEP);
        assert_eq!(r.uses[0].id, "n99");
    }
}
