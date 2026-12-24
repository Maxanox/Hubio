//! Settings › Appearance (docs/appearance.md), for the apps.
//!
//! The home page works out the theme's tokens (`ui/src/lib/look.ts`) and
//! gives them here (`hubio://shell/appearance`). The shell adds them to the
//! theme's sheet, so an app is right from its first frame, and sets them on
//! the `<html>` of the apps already open.

use std::collections::BTreeMap;
use std::sync::Mutex;

const MAX_TOKENS: usize = 80;
const MAX_VALUE: usize = 700;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Look {
    light: bool,
    tokens: BTreeMap<String, String>,
}

/// One per shell process: every bridge serves the same theme.
static CURRENT: Mutex<Option<Look>> = Mutex::new(None);

fn current() -> Look {
    CURRENT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_default()
}

impl Look {
    /// Tokens of the theme only, with values that stay inside a declaration:
    /// they end up in a sheet and in a script.
    fn parse(light: bool, tokens: &str) -> Result<Self, String> {
        let tokens: BTreeMap<String, String> =
            serde_json::from_str(tokens).map_err(|e| format!("tokens: {e}"))?;
        if tokens.len() > MAX_TOKENS {
            return Err("too many tokens".into());
        }
        for (name, value) in &tokens {
            let good_name = name.strip_prefix("--hb-").is_some_and(|n| {
                !n.is_empty()
                    && n.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            });
            let good_value = !value.is_empty()
                && value.len() <= MAX_VALUE
                && value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b" .,%/()'-".contains(&b))
                && value.matches('\'').count() % 2 == 0
                && value.matches('(').count() == value.matches(')').count()
                && !value.contains("/*")
                && !value.to_ascii_lowercase().contains("url(");
            if !good_name || !good_value {
                return Err(format!("not a token of the theme: {name}"));
            }
        }
        Ok(Self { light, tokens })
    }

    fn scheme(&self) -> &'static str {
        if self.light { "light" } else { "dark" }
    }

    fn sheet(&self) -> String {
        if self.tokens.is_empty() {
            return String::new();
        }
        let mut out = format!("\n:root {{\n\tcolor-scheme: {};\n", self.scheme());
        for (name, value) in &self.tokens {
            out.push_str(&format!("\t{name}: {value};\n"));
        }
        out.push_str("}\n");
        out
    }

    fn script(&self) -> String {
        let mut all: BTreeMap<&str, &str> = self
            .tokens
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        all.insert("color-scheme", self.scheme());
        let all = serde_json::to_string(&all).unwrap_or_default();
        format!(
            "for (const [k, v] of Object.entries({all})) document.documentElement.style.setProperty(k, v); \
             window.dispatchEvent(new Event('hubio:look'))"
        )
    }
}

/// Makes it the current look; `false` if it already was.
pub fn set(light: bool, tokens: &str) -> Result<bool, String> {
    let look = Look::parse(light, tokens)?;
    let mut now = CURRENT.lock().unwrap_or_else(|e| e.into_inner());
    if now.as_ref() == Some(&look) {
        return Ok(false);
    }
    *now = Some(look);
    Ok(true)
}

pub fn is_light() -> bool {
    current().light
}

/// What to add after the theme's sheet.
pub fn sheet() -> String {
    current().sheet()
}

/// Sets the look on an open app.
pub fn script() -> String {
    current().script()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_go_in_the_sheet_and_in_open_apps() {
        let l = Look::parse(
            true,
            r#"{"--hb-bg": "rgb(245 245 248)", "--hb-font": "'Hubio Soft', sans-serif"}"#,
        )
        .unwrap();
        assert_eq!(
            l.sheet(),
            "\n:root {\n\tcolor-scheme: light;\n\t--hb-bg: rgb(245 245 248);\n\t--hb-font: 'Hubio Soft', sans-serif;\n}\n"
        );
        assert!(l.script().contains(r#""--hb-bg":"rgb(245 245 248)""#));
        assert_eq!(Look::default().sheet(), "");
    }

    #[test]
    fn nothing_leaves_a_declaration() {
        for bad in [
            r#"{"--hb-bg": "red;} body{display:none"}"#,
            r#"{"--hb-bg": "url(https://example.com/x)"}"#,
            r#"{"--hb-bg": "rgb(1 2 3"}"#,
            r#"{"--hb-bg": "a /* b"}"#,
            r#"{"--hb-bg": "'a"}"#,
            r#"{"color": "red"}"#,
            r#"{"--hb-a:b": "red"}"#,
            r#"[]"#,
        ] {
            assert!(Look::parse(false, bad).is_err(), "{bad}");
        }
    }
}
