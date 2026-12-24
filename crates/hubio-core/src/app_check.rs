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
    names(r, SDK_CSS)
        .into_iter()
        .chain(names(r, THEME))
        .collect()
});

/// The two colours of an app's tile, from the top to the bottom.
const TILES: [(&str, &str); 8] = [
    ("#6d8bff", "#4a57e0"),
    ("#3fb6f2", "#1c7fd0"),
    ("#35c8ac", "#138f86"),
    ("#6ccb72", "#2f9a4e"),
    ("#f5b04c", "#dd7f1b"),
    ("#fb8a63", "#e0502f"),
    ("#f673a6", "#d43d7c"),
    ("#b486f7", "#8449dc"),
];

/// The `icon.svg` of an app: a Lucide icon in white on a tile whose colour
/// follows the app's name. `None` when no icon has this name.
pub fn app_icon(name: &str, id: &str) -> Option<String> {
    let line = ICONS
        .lines()
        .find_map(|l| l.trim().strip_prefix(&format!("\"{name}\": ")))?;
    let nodes: Vec<(String, std::collections::BTreeMap<String, String>)> =
        serde_json::from_str(line.trim_end_matches(',')).ok()?;
    let drawing: String = nodes
        .iter()
        .map(|(tag, attributes)| {
            let attributes: String = attributes
                .iter()
                .map(|(k, v)| format!(" {k}=\"{v}\""))
                .collect();
            format!("<{tag}{attributes}/>")
        })
        .collect();
    let seed = id
        .bytes()
        .fold(7u32, |n, b| n.wrapping_mul(31).wrapping_add(b.into()));
    let (top, bottom) = TILES[seed as usize % TILES.len()];
    Some(format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{top}"/><stop offset="1" stop-color="{bottom}"/></linearGradient></defs><rect width="64" height="64" fill="url(#g)"/><g transform="translate(15.2 15.2) scale(1.4)" fill="none" stroke="white" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">{drawing}</g></svg>"#
    ))
}

/// A file whose text came escaped twice (`\\n` and `\\"` written out, on one
/// line), as some models give what they just read back: put right.
pub fn unescaped(content: &str) -> Option<String> {
    if content.trim().contains('\n') || content.matches("\\n").count() < 2 {
        return None;
    }
    // A good file on one line has `\n` in its strings only.
    if !breaks_outside_strings(content) {
        return None;
    }
    let text: String = serde_json::from_str(&format!("\"{}\"", content.trim())).ok()?;
    text.contains('\n').then_some(text)
}

/// The first `\n` written out is between two lines of code: not in a string,
/// nor in a regular expression.
fn breaks_outside_strings(content: &str) -> bool {
    let Some(at) = content.find("\\n") else {
        return false;
    };
    let before = content[..at].trim_end_matches("\\r");
    let mut open = None;
    for c in before.chars() {
        if matches!(c, '"' | '\'' | '`') {
            match open {
                None => open = Some(c),
                Some(o) if o == c => open = None,
                Some(_) => {}
            }
        }
    }
    open.is_none() && (before.ends_with("*/") || !before.ends_with(['/', '[', '(', '|', '+']))
}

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
    let last_days = re!(r"\b(\w+)\s*=\s*lastDays\(")
        .captures_iter(&whole)
        .filter_map(|c| c.get(1).map(|m| m.as_str()))
        .chain(["lastDays("])
        .any(|n| whole.contains(&format!("week({n}")));
    if last_days {
        out.push(
            "week(lastDays(…)) shows every day as done: give it only the days that are done."
                .into(),
        );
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
    fn a_text_escaped_twice_is_put_right() {
        let good = "const a = \"x\";\nif (a) {\n  b('\\n');\n}\n";
        let twice = serde_json::to_string(good).unwrap();
        let twice = &twice[1..twice.len() - 1];
        assert_eq!(unescaped(twice).as_deref(), Some(good));
        assert_eq!(unescaped(good), None);
        assert_eq!(unescaped("a.join('\\n')"), None);
        // A good file on one line stays as it is.
        for one in [
            "f=(a)=>a.split('\\n').map(x=>x.trim()).join('\\n');",
            "f=(a)=>a.split(/\\n/).join(`\\n`);",
        ] {
            assert_eq!(unescaped(one), None, "{one}");
        }
    }

    #[test]
    fn every_icon_makes_a_tile() {
        for name in ICON_NAMES.iter() {
            let svg = app_icon(name, "user.app").expect(name);
            assert!(svg.contains("stroke-linejoin=\"round\"><"), "{svg}");
        }
        assert!(app_icon("nope", "user.app").is_none());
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
