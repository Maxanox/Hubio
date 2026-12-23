//! Settings › Appearance, for the apps.
//!
//! The home page says how it looks (`hubio://shell/appearance`): the theme,
//! the accent, the backdrop. The shell serves the theme's sheet with that
//! choice as the default, so an app is right from its first frame, and sets
//! it on the `<html>` of the apps already open.

use std::sync::Mutex;

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Appearance {
    pub theme: String,
    pub accent: String,
    pub backdrop: String,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: "dark".into(),
            accent: "periwinkle".into(),
            backdrop: "glow".into(),
        }
    }
}

/// One per shell process: every bridge serves the same theme.
static CURRENT: Mutex<Option<Appearance>> = Mutex::new(None);

pub fn current() -> Appearance {
    CURRENT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_default()
}

impl Appearance {
    /// Names of the sheet only: they end up in a script and in CSS.
    pub fn new(theme: &str, accent: &str, backdrop: &str) -> Option<Self> {
        let name = |s: &str| {
            (!s.is_empty() && s.len() <= 20 && s.bytes().all(|b| b.is_ascii_lowercase()))
                .then(|| s.to_owned())
        };
        Some(Self {
            theme: name(theme)?,
            accent: name(accent)?,
            backdrop: name(backdrop)?,
        })
    }

    /// Makes it the current one; false if it already was.
    pub fn apply(&self) -> bool {
        let mut now = CURRENT.lock().unwrap_or_else(|e| e.into_inner());
        if now.as_ref() == Some(self) {
            return false;
        }
        *now = Some(self.clone());
        true
    }

    /// The sheet with this look as the default: `[data-theme='light']` also
    /// matches a page that says nothing.
    pub fn sheet(&self, css: &str) -> String {
        let mut out = css.to_owned();
        for (name, value) in [
            ("theme", &self.theme),
            ("accent", &self.accent),
            ("backdrop", &self.backdrop),
        ] {
            // `:is` keeps the weight of the attribute.
            out = out.replace(
                &format!("[data-{name}='{value}']"),
                &format!(":is([data-{name}='{value}'], :not([data-{name}]))"),
            );
        }
        out
    }

    /// Sets it on an open app.
    pub fn script(&self) -> String {
        let look = serde_json::to_string(self).unwrap_or_default();
        format!("Object.assign(document.documentElement.dataset, {look})")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sheet_defaults_to_the_choice() {
        let css = include_str!("../../../ui/theme/hubio.css");
        let a = Appearance::new("light", "teal", "aurora").unwrap();
        let out = a.sheet(css);
        assert!(out.contains(":root:is([data-theme='light'], :not([data-theme])) {"));
        assert!(out.contains(":root:is([data-accent='teal'], :not([data-accent])) {"));
        assert!(out.contains(":root:is([data-backdrop='aurora'], :not([data-backdrop])) {"));
        assert!(out.contains(":root[data-accent='rose'] {"));
        // The default look changes nothing.
        assert_eq!(Appearance::default().sheet(css), css);
    }

    #[test]
    fn only_plain_names_go_in_a_script() {
        assert!(Appearance::new("light", "teal'}", "glow").is_none());
        assert!(Appearance::new("", "teal", "glow").is_none());
        assert_eq!(
            Appearance::default().script(),
            r#"Object.assign(document.documentElement.dataset, {"theme":"dark","accent":"periwinkle","backdrop":"glow"})"#
        );
    }
}
