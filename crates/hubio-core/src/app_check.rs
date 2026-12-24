//! What is wrong in the files of a generated app, found by reading them.
//!
//! An agent writes an app without ever seeing it run. A name the SDK does not
//! export stops the whole page, a colour written by hand is unreadable in the
//! light theme, and the agent says « done » all the same. `app_create` reads
//! the files and gives what it finds back (`improve`), so that the agent
//! corrects its app before answering. It only advises: nothing is refused.

use regex::Regex;
use std::collections::BTreeSet;
use std::sync::LazyLock;

const SDK_JS: &str = include_str!("../../hubio-shell/sdk/hubio.js");
const SDK_CSS: &str = include_str!("../../hubio-shell/sdk/hubio.css");
const ICONS: &str = include_str!("../../hubio-shell/sdk/icons.js");
const THEME: &str = include_str!("../../../ui/theme/hubio.css");

/// As many remarks as an agent corrects in one go.
const MAX: usize = 10;

macro_rules! re {
    ($s:literal) => {{
        static R: LazyLock<Regex> = LazyLock::new(|| Regex::new($s).expect("valid pattern"));
        &*R
    }};
}

fn names(r: &Regex, text: &'static str) -> BTreeSet<&'static str> {
    r.captures_iter(text)
        .filter_map(|c| c.get(1).map(|m| m.as_str()))
        .collect()
}

static EXPORTS: LazyLock<BTreeSet<&str>> = LazyLock::new(|| {
    names(
        re!(r"(?m)^export (?:async )?(?:function|const) (\w+)"),
        SDK_JS,
    )
});
static ICON_NAMES: LazyLock<BTreeSet<&str>> =
    LazyLock::new(|| names(re!(r#"(?m)^\s+"([a-z0-9-]+)": \["#), ICONS));
static TOKENS: LazyLock<BTreeSet<&str>> = LazyLock::new(|| {
    let r = re!(r"(--h[b]?-[a-z0-9-]+)\s*:");
    names(r, SDK_CSS).into_iter().chain(names(r, THEME)).collect()
});

/// What to correct in `files` (path, content), in plain words.
pub fn app_remarks(files: &[(&str, &str)]) -> Vec<String> {
    let mut out = Vec::new();
    let scripts = |f: &&(&str, &str)| !f.0.ends_with(".md") && !f.0.ends_with(".txt");
    let all: Vec<&(&str, &str)> = files.iter().filter(scripts).collect();
    let list = |v: &BTreeSet<&str>| v.iter().take(12).copied().collect::<Vec<_>>().join(", ");

    // What stops the app.
    for (path, text) in &all {
        for import in re!(r#"import\s*\{([^}]*)\}\s*from\s*["']hubio://sdk/hubio\.js["']"#)
            .captures_iter(text)
        {
            let unknown: BTreeSet<&str> = import[1]
                .split(',')
                .map(|n| n.trim().split(" as ").next().unwrap_or("").trim())
                .filter(|n| !n.is_empty() && !EXPORTS.contains(n))
                .map(|n| {
                    // The names live as long as the text, not as the capture.
                    let at = text.find(n).unwrap_or(0);
                    &text[at..at + n.len()]
                })
                .collect();
            if !unknown.is_empty() {
                out.push(format!(
                    "{path}: the SDK has no {}: the whole script fails to load. It exports {}.",
                    list(&unknown),
                    EXPORTS.iter().copied().collect::<Vec<_>>().join(", ")
                ));
            }
        }
        if re!(r#"(?i)(?:src|href)\s*=\s*["']https?://[^"']+\.(?:js|css|woff2?|png|jpe?g|svg|gif)|@import\s+(?:url\()?["']?https?://|from\s+["']https?://"#)
            .is_match(text)
        {
            out.push(format!(
                "{path}: it loads something from the Web, which an app can't reach. Put it in the app's files, or use the SDK."
            ));
        }
    }
    let whole: String = all.iter().map(|f| f.1).collect::<Vec<_>>().join("\n");
    let ids: BTreeSet<&str> = re!(r#"\bid\b["']?\s*[=:]\s*["'`]?([A-Za-z][\w-]*)"#)
        .captures_iter(&whole)
        .filter_map(|c| c.get(1).map(|m| m.as_str()))
        .collect();
    let missing: BTreeSet<&str> = re!(r##"(?:querySelector|\$|text|list|bind|form|tabs|toggle|search|getElementById)\(\s*["'`](#?[A-Za-z][\w-]*)["'`]"##)
        .captures_iter(&whole)
        .filter_map(|c| {
            let by_id = c.get(0)?.as_str().starts_with("getElementById");
            let name = c.get(1)?.as_str();
            match (by_id, name.strip_prefix('#')) {
                (true, None) => Some(name),
                (false, Some(id)) => Some(id),
                _ => None,
            }
        })
        .filter(|id| !ids.contains(id))
        .collect();
    if !missing.is_empty() {
        out.push(format!(
            "no element has the id {}, that the script looks for.",
            list(&missing)
        ));
    }

    // What makes it look wrong, or act wrong.
    let unknown: BTreeSet<&str> = re!(r"var\(\s*(--hb?-[a-z0-9-]+)")
        .captures_iter(&whole)
        .filter_map(|c| c.get(1).map(|m| m.as_str()))
        .filter(|t| !TOKENS.contains(t) && !whole.contains(&format!("{t}:")))
        .collect();
    if !unknown.is_empty() {
        out.push(format!(
            "the theme has no {}. It has --h-bg, --h-surface, --h-surface-2, --h-border, --h-text, --h-muted, --h-accent, --h-ok, --h-warn, --h-error, --h-radius.",
            list(&unknown)
        ));
    }
    let colours: BTreeSet<&str> = re!(
        r"(?i)(?:color|background|border|fill|stroke|shadow|gradient)[^;\n{}]{0,60}?(#[0-9a-f]{3,8}\b|\brgba?\([^)]*\))"
    )
    .captures_iter(&whole)
    .filter_map(|c| c.get(1).map(|m| m.as_str()))
    .collect();
    if !colours.is_empty() {
        out.push(format!(
            "colours written by hand ({}): wrong in the light theme or with another accent. Use the theme's: var(--h-text), var(--h-muted), var(--h-surface), var(--h-accent), var(--h-ok), var(--h-warn), var(--h-error)…",
            list(&colours)
        ));
    }
    let icons: BTreeSet<&str> = re!(r#"(?:\bicon\(|\bempty\(|data-icon=)\s*["']([a-z0-9-]+)["']"#)
        .captures_iter(&whole)
        .filter_map(|c| c.get(1).map(|m| m.as_str()))
        .filter(|i| !ICON_NAMES.contains(i))
        .collect();
    if !icons.is_empty() && EXPORTS.contains("icon") {
        out.push(format!(
            "no icon is named {}. There are {}.",
            list(&icons),
            ICON_NAMES.iter().copied().collect::<Vec<_>>().join(", ")
        ));
    }
    if whole
        .chars()
        .any(|c| matches!(c as u32, 0x1F300..=0x1FAFF | 0x2600..=0x26FF | 0x2705 | 0x2728 | 0x274C | 0x2764 | 0x2B50))
    {
        out.push(
            "emoji don't show (the font has none): use icon(\"flame\") from the SDK, or <i data-icon=\"flame\"></i> in the page.".into(),
        );
    }
    if re!(r"\b(?:alert|confirm|prompt)\(").is_match(&whole) {
        out.push("alert, confirm and prompt freeze the app: use toast(message, { undo }) and a form in the page.".into());
    }
    if re!(r"toISOString\(\)\s*\.\s*(?:slice|substring|substr|split)\(").is_match(&whole) {
        out.push("toISOString gives the day of Greenwich, wrong for a part of the night: use day(), addDays(), lastDays(), streak() from the SDK.".into());
    }
    if re!(r#"<input[^>]*type=["']?(?:text|search|number)|<input[^>]*class=["'][^"']*h-input"#)
        .is_match(&whole)
        && !re!(r#"\bform\(|["']submit["']|onsubmit|["']input["']|\bsearch\(|oninput|["']change["']|onchange|Enter"#)
            .is_match(&whole)
    {
        out.push("Enter does nothing in the text field: make it a <form> and use form(\"#id\", (values) => …) from the SDK.".into());
    }
    out.truncate(MAX);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sdk_is_read() {
        for n in ["icon", "form", "toast", "streak", "storage", "day"] {
            assert!(EXPORTS.contains(n), "{n}");
        }
        assert!(ICON_NAMES.len() > 100 && ICON_NAMES.contains("flame"));
        assert!(TOKENS.contains("--h-accent") && TOKENS.contains("--hb-line"));
    }

    #[test]
    fn what_breaks_an_app_is_said() {
        let r = app_remarks(&[
            (
                "index.html",
                r##"<script src="https://cdn.example/x.js"></script><style>.a{color:#fff;background:var(--h-card-bg)}</style><input class="h-input" id="name"><ul id=list></ul><i data-icon="flamme"></i>"##,
            ),
            (
                "app.js",
                r##"import { storage, useState as s } from "hubio://sdk/hubio.js";
                document.querySelector("#list"); document.querySelector('#nope'); document.getElementById("name");
                if (confirm("Sure?")) new Date().toISOString().slice(0, 10); const x = "🔥";"##,
            ),
        ])
        .join("\n");
        for said in [
            "has no useState",
            "from the Web",
            "the id nope,",
            "has no --h-card-bg",
            "(#fff)",
            "named flamme",
            "emoji",
            "confirm",
            "toISOString",
            "Enter does nothing",
        ] {
            assert!(r.contains(said), "{said} missing in:\n{r}");
        }
        assert!(!r.contains("storage,") || r.contains("It exports"));
    }

    #[test]
    fn a_good_app_gets_no_remark() {
        // The guide's own example must follow what it teaches.
        let guide = include_str!("../../../components/org.hubio.app-builder/AGENTS.md");
        let example = &guide[guide.find("## Example").expect("an example")..];
        let block = |lang: &str| {
            let at = example.find(&format!("```{lang}\n")).expect(lang) + lang.len() + 4;
            &example[at..at + example[at..].find("```").unwrap()]
        };
        let r = app_remarks(&[("index.html", block("html")), ("app.js", block("js"))]);
        assert!(r.is_empty(), "{r:#?}");
    }
}
