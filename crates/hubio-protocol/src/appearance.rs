//! Settings › Appearance (docs/appearance.md): how Hubio looks, chosen by the
//! user or by Hubio when asked, and the user's own words about the mood they
//! want, which the agents that draw something read first.
//!
//! These are names and `#rrggbb` colours, never CSS: the interface derives
//! every token from them and keeps texts readable (`ui/src/lib/look.ts`).

use serde::{Deserialize, Serialize};

/// The longest style notes, in characters.
pub const MAX_NOTES: usize = 2000;

/// The named accents. Amber is missing on purpose: it means "waits for you".
pub const ACCENTS: &[&str] = &[
    "periwinkle",
    "sky",
    "teal",
    "green",
    "rose",
    "violet",
    "coral",
    "graphite",
];
/// The named grounds: the tint of the pages and panels.
pub const GROUNDS: &[&str] = &[
    "slate", "black", "ocean", "forest", "plum", "wine", "cocoa", "stone",
];

macro_rules! choices {
    ($(#[$doc:meta])* $name:ident { $first:ident, $($rest:ident),* $(,)? }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "lowercase")]
        pub enum $name {
            #[default]
            $first,
            $($rest),*
        }
    };
}

choices!(
    /// `Auto`: light by day, dark in the evening.
    Theme { Dark, Light, Auto }
);
choices!(
    /// What is drawn behind the pages.
    Backdrop {
        Glow,
        Plain,
        Aurora,
        Dusk,
        Meadow,
        Paper
    }
);
choices!(
    /// The font of the whole interface.
    Font {
        Clean,
        Rounded,
        Serif,
        Mono
    }
);
choices!(Corners {
    Soft,
    Round,
    Square
});
choices!(
    /// The blocks of the Home that Hubio draws: a colour each, or quiet ones.
    Blocks { Colourful, Quiet }
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub theme: Theme,
    /// One of [`ACCENTS`], or `#rrggbb`.
    pub accent: String,
    /// One of [`GROUNDS`], or `#rrggbb`.
    pub ground: String,
    pub backdrop: Backdrop,
    pub font: Font,
    pub corners: Corners,
    pub blocks: Blocks,
    /// The mood the user wants, in their words.
    pub notes: String,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: Theme::default(),
            accent: ACCENTS[0].into(),
            ground: GROUNDS[0].into(),
            backdrop: Backdrop::default(),
            font: Font::default(),
            corners: Corners::default(),
            blocks: Blocks::default(),
            notes: String::new(),
        }
    }
}

/// What changes; the rest stays.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AppearanceChange {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<Theme>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ground: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backdrop: Option<Backdrop>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<Font>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corners: Option<Corners>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocks: Option<Blocks>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

/// A name of the list, or `#rrggbb` (in lower case).
fn colour(field: &str, value: &str, names: &[&str]) -> Result<String, String> {
    let v = value.trim().to_ascii_lowercase();
    let hex = v
        .strip_prefix('#')
        .is_some_and(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()));
    if hex || names.contains(&v.as_str()) {
        Ok(v)
    } else {
        Err(format!(
            "{field}: one of {}, or a colour like #3a7bd5",
            names.join(", ")
        ))
    }
}

/// Notes as they are kept: plain lines, nothing that hides text.
fn clean_notes(text: &str) -> Result<String, String> {
    let text: String = text
        .chars()
        .filter(|c| {
            *c == '\n'
                || !(c.is_control()
                    || matches!(c, '\u{200B}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}'))
        })
        .collect();
    let text = text.trim();
    if text.chars().count() > MAX_NOTES {
        return Err(format!("notes: {MAX_NOTES} characters at most"));
    }
    Ok(text.to_owned())
}

impl Appearance {
    /// This appearance with a change, checked. An error changes nothing.
    pub fn with(&self, change: &AppearanceChange) -> Result<Self, String> {
        let mut a = self.clone();
        if let Some(v) = change.theme {
            a.theme = v;
        }
        if let Some(v) = &change.accent {
            a.accent = colour("accent", v, ACCENTS)?;
        }
        if let Some(v) = &change.ground {
            a.ground = colour("ground", v, GROUNDS)?;
        }
        if let Some(v) = change.backdrop {
            a.backdrop = v;
        }
        if let Some(v) = change.font {
            a.font = v;
        }
        if let Some(v) = change.corners {
            a.corners = v;
        }
        if let Some(v) = change.blocks {
            a.blocks = v;
        }
        if let Some(v) = &change.notes {
            a.notes = clean_notes(v)?;
        }
        Ok(a)
    }

    /// The change that sets all of it, notes aside.
    pub fn look(&self) -> AppearanceChange {
        AppearanceChange {
            theme: Some(self.theme),
            accent: Some(self.accent.clone()),
            ground: Some(self.ground.clone()),
            backdrop: Some(self.backdrop),
            font: Some(self.font),
            corners: Some(self.corners),
            blocks: Some(self.blocks),
            notes: None,
        }
    }

    /// A saved one, field by field: what is damaged, or what this build does
    /// not know, goes back to the default.
    pub fn lenient(saved: &serde_json::Value) -> Self {
        let mut look = Self::default();
        for (name, value) in saved.as_object().into_iter().flatten() {
            let one = serde_json::json!({ name: value });
            if let Ok(change) = serde_json::from_value::<AppearanceChange>(one)
                && let Ok(next) = look.with(&change)
            {
                look = next;
            }
        }
        look
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_is_checked_and_leaves_the_rest() {
        let a = Appearance::default();
        let b = a
            .with(&AppearanceChange {
                accent: Some(" #3A7BD5 ".into()),
                theme: Some(Theme::Light),
                notes: Some("Warm,\u{202E} calm.\nNo neon.".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(b.accent, "#3a7bd5");
        assert_eq!(b.ground, "slate");
        assert_eq!(b.notes, "Warm, calm.\nNo neon.");
        assert_eq!(b.with(&a.look()).unwrap().notes, b.notes);
        for bad in ["amber", "#12345", "#12345g", "red;}", ""] {
            let change = AppearanceChange {
                accent: Some(bad.into()),
                ..Default::default()
            };
            assert!(a.with(&change).is_err(), "{bad}");
        }
        let long = AppearanceChange {
            notes: Some("x".repeat(MAX_NOTES + 1)),
            ..Default::default()
        };
        assert!(a.with(&long).is_err());
    }

    #[test]
    fn a_damaged_file_falls_back() {
        let a = Appearance::lenient(
            &serde_json::json!({"accent": "url(x)", "ground": "ocean", "font": "comic", "new": 1}),
        );
        assert_eq!(
            (a.accent.as_str(), a.ground.as_str()),
            ("periwinkle", "ocean")
        );
    }
}
