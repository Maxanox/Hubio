//! L'arrangement de la page Home : une liste de blocs (quoi, quelle taille,
//! épinglé ou non), dans l'ordre où la grille les pose. Gardé par le cœur
//! dans `<state>/home.json`, comme la vue d'ensemble d'un hub.
//!
//! Sans arrangement enregistré, l'interface montre son arrangement par
//! défaut. Seul l'utilisateur le lit et l'écrit pour l'instant ; Hubio
//! l'arrangera plus tard (jamais les blocs épinglés).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::core::{Core, now_ms};

const STATE_FILE: &str = "home.json";
const MAX_BLOCKS: usize = 24;
const MAX_KIND: usize = 64;

/// La taille d'un bloc sur la grille.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlockSize {
    S,
    M,
    L,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HomeBlock {
    /// Ce que montre le bloc : `today`, `pickup`, `recent`, `game`, `hubs`,
    /// `continue`… (l'interface ignore un genre qu'elle ne connaît pas).
    pub kind: String,
    pub size: BlockSize,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
}

/// Qui a posé l'arrangement en dernier.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArrangedBy {
    #[default]
    Default,
    User,
    Hubio,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HomeLayout {
    /// `None` : l'arrangement par défaut de l'interface.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocks: Option<Vec<HomeBlock>>,
    #[serde(default)]
    pub arranged_by: ArrangedBy,
    #[serde(default)]
    pub updated_ms: u64,
}

fn check(blocks: &[HomeBlock]) -> anyhow::Result<()> {
    anyhow::ensure!(
        blocks.len() <= MAX_BLOCKS,
        "a Home has at most {MAX_BLOCKS} blocks"
    );
    let mut seen = BTreeSet::new();
    for b in blocks {
        anyhow::ensure!(
            !b.kind.is_empty()
                && b.kind.len() <= MAX_KIND
                && b.kind
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':')),
            "invalid block kind: {:?}",
            b.kind
        );
        anyhow::ensure!(seen.insert(&b.kind), "block {} appears twice", b.kind);
    }
    Ok(())
}

impl Core {
    /// Lit `<dir>/home.json`. Appelée par `open_state`.
    pub(crate) fn load_home(&mut self, dir: &Path) {
        let path = dir.join(STATE_FILE);
        self.home = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        self.home_path = Some(path);
    }

    fn save_home(&self) -> anyhow::Result<()> {
        let Some(path) = &self.home_path else {
            return Ok(());
        };
        let tmp: PathBuf = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(&self.home)?)?;
        std::fs::rename(tmp, path)?;
        Ok(())
    }

    pub fn get_home_layout(&self) -> Value {
        json!(self.home)
    }

    /// L'utilisateur arrange son Home ; `None` revient à l'arrangement par défaut.
    pub fn set_home_layout(&mut self, blocks: Option<Vec<HomeBlock>>) -> anyhow::Result<Value> {
        if let Some(b) = &blocks {
            check(b)?;
        }
        self.home.arranged_by = if blocks.is_some() {
            ArrangedBy::User
        } else {
            ArrangedBy::Default
        };
        self.home.blocks = blocks;
        self.home.updated_ms = now_ms();
        self.save_home()?;
        Ok(self.get_home_layout())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(kind: &str) -> HomeBlock {
        HomeBlock {
            kind: kind.into(),
            size: BlockSize::M,
            pinned: false,
        }
    }

    #[test]
    fn un_arrangement_valable() {
        assert!(check(&[block("today"), block("hubs")]).is_ok());
        assert!(check(&[block("today"), block("today")]).is_err());
        assert!(check(&[block("<script>")]).is_err());
        assert!(check(&[]).is_ok());
        let many: Vec<_> = (0..30).map(|i| block(&format!("b{i}"))).collect();
        assert!(check(&many).is_err());
    }
}
