//! The icons of Hubio: every icon of Lucide (<https://lucide.dev>, ISC) and
//! of Phosphor (<https://phosphoricons.com>, MIT).
//!
//! The core checks the names in a widget and searches them for the agents;
//! the shell serves the drawings under `hubio://theme/icons/`. A Lucide icon
//! goes by its name (`flame`), a Phosphor one by `ph:` and its name
//! (`ph:guitar`). Which one to use where: docs/icons.md.
//!
//! The data in `data/` is written by `scripts/icons.mjs`.

use std::collections::HashMap;
use std::sync::OnceLock;

const LUCIDE: &str = include_str!("../data/lucide.tsv");
const PHOSPHOR: &str = include_str!("../data/phosphor.tsv");

/// What a Phosphor icon's name starts with.
pub const PHOSPHOR_PREFIX: &str = "ph:";

/// The ways a Phosphor icon is drawn, in the order of the data. `duotone`
/// has a second, paler layer that can take its own colour.
pub const WEIGHTS: &[&str] = &["regular", "bold", "fill", "duotone"];

/// One icon of either set.
#[derive(Debug, Clone, Copy)]
pub struct Icon {
    phosphor: bool,
    name: &'static str,
    others: &'static str,
    words: &'static str,
    /// The drawings, separated by tabs: one for Lucide, [`WEIGHTS`] for Phosphor.
    drawings: &'static str,
}

struct Icons {
    all: Vec<Icon>,
    /// By full name, old names included (`flame`, `ph:guitar`).
    by_name: HashMap<String, usize>,
}

fn icons() -> &'static Icons {
    static ICONS: OnceLock<Icons> = OnceLock::new();
    ICONS.get_or_init(|| {
        let mut all = Vec::new();
        for (data, phosphor) in [(LUCIDE, false), (PHOSPHOR, true)] {
            for line in data.lines() {
                let mut parts = line.splitn(4, '\t');
                let mut next = || parts.next().unwrap_or_default();
                all.push(Icon {
                    phosphor,
                    name: next(),
                    others: next(),
                    words: next(),
                    drawings: next(),
                });
            }
        }
        let mut by_name = HashMap::new();
        for (i, icon) in all.iter().enumerate() {
            by_name.insert(icon.full_name(), i);
        }
        // An old name never hides a current one.
        for (i, icon) in all.iter().enumerate() {
            for old in icon.others.split_whitespace() {
                by_name.entry(icon.prefixed(old)).or_insert(i);
            }
        }
        Icons { all, by_name }
    })
}

impl Icon {
    fn prefixed(&self, name: &str) -> String {
        if self.phosphor {
            format!("{PHOSPHOR_PREFIX}{name}")
        } else {
            name.to_owned()
        }
    }

    /// Its name as written in a widget: `flame`, `ph:guitar`.
    pub fn full_name(&self) -> String {
        self.prefixed(self.name)
    }

    pub fn is_phosphor(&self) -> bool {
        self.phosphor
    }

    /// The whole SVG, in `currentColor`. `weight` counts for Phosphor only;
    /// an unknown one is `regular`.
    pub fn svg(&self, weight: &str) -> String {
        if !self.phosphor {
            return format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">{}</svg>"#,
                self.drawings
            );
        }
        let n = WEIGHTS.iter().position(|w| *w == weight).unwrap_or(0);
        let drawing = self.drawings.split('\t').nth(n).unwrap_or_default();
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" fill="currentColor">{drawing}</svg>"#
        )
    }
}

/// The icon of this name. A name without a prefix is Lucide's, else
/// Phosphor's when only Phosphor has it (`guitar`): a model often leaves the
/// prefix out.
pub fn find(name: &str) -> Option<Icon> {
    let icons = icons();
    let name = name.strip_prefix("lucide:").unwrap_or(name);
    icons
        .by_name
        .get(name)
        .or_else(|| icons.by_name.get(&format!("{PHOSPHOR_PREFIX}{name}")))
        .map(|i| icons.all[*i])
}

/// The Phosphor icon of this name, with or without the prefix.
pub fn find_phosphor(name: &str) -> Option<Icon> {
    let name = name.strip_prefix(PHOSPHOR_PREFIX).unwrap_or(name);
    let icons = icons();
    icons
        .by_name
        .get(&format!("{PHOSPHOR_PREFIX}{name}"))
        .map(|i| icons.all[*i])
}

/// The icons that fit these words, best first, both sets mixed. A word in
/// the name counts more than one in the search words, and a short name more
/// than a long one (`guitar` before `guitar-off`).
pub fn search(query: &str, limit: usize) -> Vec<Icon> {
    let query = query.to_lowercase();
    let wanted: Vec<&str> = query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && *w != "ph")
        .collect();
    if wanted.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(u32, usize, &Icon)> = icons()
        .all
        .iter()
        .filter_map(|icon| {
            let parts = || icon.name.split('-').chain(icon.others.split([' ', '-']));
            let score: u32 = wanted
                .iter()
                .map(|w| {
                    let singular = w.strip_suffix('s').filter(|s| s.len() > 2).unwrap_or(w);
                    let same = |p: &str| p == *w || p == singular;
                    if same(icon.name) {
                        12
                    } else if parts().any(same) {
                        8
                    } else if icon.words.split(' ').any(same) {
                        4
                    } else if w.len() > 3 && parts().any(|p| p.starts_with(singular)) {
                        2
                    } else {
                        0
                    }
                })
                .sum();
            (score > 0).then(|| (score, icon.name.split('-').count(), icon))
        })
        .collect();
    found.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then(a.1.cmp(&b.1))
            .then(a.2.name.cmp(b.2.name))
    });
    found.into_iter().take(limit).map(|(_, _, i)| *i).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(query: &str) -> Vec<String> {
        search(query, 8).iter().map(Icon::full_name).collect()
    }

    #[test]
    fn every_line_is_whole() {
        for icon in &icons().all {
            let drawings = if icon.phosphor { WEIGHTS.len() } else { 1 };
            assert_eq!(
                icon.drawings
                    .split('\t')
                    .filter(|d| d.starts_with('<'))
                    .count(),
                drawings,
                "{}",
                icon.name
            );
        }
        assert!(icons().all.len() > 3000);
    }

    #[test]
    fn a_name_leads_to_its_icon() {
        assert_eq!(find("flame").unwrap().full_name(), "flame");
        assert_eq!(find("ph:flame").unwrap().full_name(), "ph:flame");
        // Only Phosphor has it.
        assert_eq!(find("piano-keys").unwrap().full_name(), "ph:piano-keys");
        // An old name of Lucide still works.
        assert!(!find("train").unwrap().is_phosphor());
        assert!(find("no-such-icon").is_none());
        assert!(find("ph:../x").is_none());
        assert_eq!(find_phosphor("heart").unwrap().full_name(), "ph:heart");
    }

    #[test]
    fn words_find_icons() {
        assert!(names("guitar").contains(&"ph:guitar".to_owned()));
        assert!(names("cat").iter().any(|n| n == "cat" || n == "ph:cat"));
        assert!(names("guitars").contains(&"ph:guitar".to_owned()));
        assert!(names("").is_empty());
        assert!(names("zzzz").is_empty());
    }

    #[test]
    fn a_weight_changes_the_drawing() {
        let heart = find("ph:heart").unwrap();
        assert_ne!(heart.svg("regular"), heart.svg("fill"));
        assert!(heart.svg("duotone").contains(r#"opacity="0.2""#));
        assert!(find("flame").unwrap().svg("fill").contains("stroke-width"));
    }
}
