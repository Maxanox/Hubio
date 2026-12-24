/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Hubio (see HUBIO.md): the ink of an inline `<svg>`.
//!
//! Servo hands the source of the element to a drawer of images, alone: what it
//! inherits from the page is lost. `currentColor` was black, and most icons of
//! the Web are drawn with it; an icon taken from a sprite (`<use>`) was drawn
//! at the size of nothing and cut away.
//!
//! An icon of one ink is drawn white here and takes the colour of the text when
//! painted, so that a hover or a transition costs nothing. When `currentColor`
//! is one of several colours, it is written in the source.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use servo_url::ServoUrl;

const PREFIX: &str = "data:image/svg+xml;base64,";
/// Past this, the source is an illustration, not an icon: left as it is.
const MOST: usize = 128 * 1024;

pub(crate) struct Inked {
    pub url: ServoUrl,
    /// Drawn in white, to be painted in the colour of the text.
    pub tinted: bool,
}

/// The values of a paint property, in attributes and in `style`.
fn paints<'a>(source: &'a str, name: &'a str) -> impl Iterator<Item = &'a str> {
    source.match_indices(name).filter_map(move |(at, _)| {
        let before = source[..at].chars().next_back()?;
        if !(before.is_whitespace() || matches!(before, '"' | '\'' | ';')) {
            return None;
        }
        let rest = source[at + name.len()..].trim_start();
        let value = if let Some(value) = rest.strip_prefix('=') {
            let value = value.trim_start();
            let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
            value[1..].split(quote).next()?
        } else {
            rest.strip_prefix(':')?
                .split([';', '"', '\''])
                .next()?
        };
        Some(value.trim())
    })
}

fn is_current_color(value: &str) -> bool {
    value.eq_ignore_ascii_case("currentcolor")
}

/// The proportions its `viewBox` gives. Servo forgets them on an element that
/// was cloned, and most frameworks make their icons so.
pub(crate) fn view_box_ratio(url: &ServoUrl) -> Option<f32> {
    let encoded = url.as_str().strip_prefix(PREFIX)?;
    if encoded.len() > MOST {
        return None;
    }
    ratio(&String::from_utf8(STANDARD.decode(encoded).ok()?).ok()?)
}

fn ratio(source: &str) -> Option<f32> {
    let values: Vec<f32> = paints(root(source)?.1, "viewBox")
        .next()?
        .split([' ', ',', '\t', '\n'])
        .filter(|part| !part.is_empty())
        .map(|part| part.parse().ok())
        .collect::<Option<_>>()?;
    match values[..] {
        [_, _, width, height] if width > 0. && height > 0. => Some(width / height),
        _ => None,
    }
}

/// Where the attributes of the first `<svg>` begin, and them.
fn root(source: &str) -> Option<(usize, &str)> {
    let at = source.find("<svg")? + "<svg".len();
    Some((at, &source[at..at + source[at..].find('>')?]))
}

/// What to load in place of `url`, the source of an inline `<svg>`; `None`
/// when it is right as it is. `color`: the colour of the text there. `size`:
/// the box the page gives it, when it says no size itself.
pub(crate) fn ink(url: &ServoUrl, color: &str, size: Option<(f32, f32)>) -> Option<Inked> {
    let encoded = url.as_str().strip_prefix(PREFIX)?;
    if encoded.len() > MOST {
        return None;
    }
    let source = String::from_utf8(STANDARD.decode(encoded).ok()?).ok()?;
    let (inked, tinted) = ink_source(&source, color, size)?;
    let url = ServoUrl::parse(&format!("{PREFIX}{}", STANDARD.encode(inked))).ok()?;
    Some(Inked { url, tinted })
}

fn ink_source(source: &str, color: &str, size: Option<(f32, f32)>) -> Option<(String, bool)> {
    let (after_name, root) = root(source)?;
    let root_has = |name: &str| {
        paints(root, name).next().is_some()
    };

    let mut values = paints(source, "fill")
        .chain(paints(source, "stroke"))
        .filter(|v| !matches!(*v, "none" | "transparent" | "inherit" | ""))
        .peekable();
    let says_nothing = values.peek().is_none();
    let (mut current, mut other) = (false, false);
    for value in values {
        if is_current_color(value) {
            current = true;
        } else {
            other = true;
        }
    }
    // Colours that come from elsewhere than a fill or a stroke.
    let rich = ["<style", "<image", "<foreignObject", "stop-color", "flood-color", "<filter"]
        .iter()
        .any(|s| source.contains(s));
    // It has a colour of its own to give to `currentColor`.
    let own = root_has("color");

    let mut attributes = String::new();
    let mut tinted = false;
    if !own {
        if !rich && !other {
            // One ink. Without a word about it, the page's sheets say it
            // (`fill: currentColor`), which Servo doesn't read: the colour of
            // the text is what they mean, much more than black.
            tinted = true;
            attributes.push_str(" color=\"#fff\"");
            if says_nothing && !root_has("fill") {
                attributes.push_str(" fill=\"#fff\"");
            }
        } else if current || source.contains("currentColor") {
            attributes.push_str(&format!(" color=\"{color}\""));
        }
    }
    if let Some((width, height)) = size &&
        !root.contains("viewBox")
    {
        attributes.push_str(&format!(" width=\"{width}\" height=\"{height}\""));
    }
    (!attributes.is_empty()).then(|| {
        (
            format!("{}{attributes}{}", &source[..after_name], &source[after_name..]),
            tinted,
        )
    })
}

#[cfg(test)]
mod tests {
    use super::ink_source;

    #[test]
    fn an_icon_of_one_ink_is_tinted() {
        for source in [
            "<svg fill=\"currentColor\"><path d=\"M0 0\"/></svg>",
            "<svg fill=\"none\" stroke=\"currentColor\"><path d=\"M0 0\"/></svg>",
            "<svg><path style=\"fill:currentcolor;opacity:.5\"/></svg>",
        ] {
            let (inked, tinted) = ink_source(source, "red", None).unwrap();
            assert!(tinted, "{source}");
            assert!(inked.starts_with("<svg color=\"#fff\""), "{inked}");
        }
        let (inked, tinted) = ink_source("<svg><path/></svg>", "red", None).unwrap();
        assert!(tinted && inked.contains("fill=\"#fff\""));
    }

    #[test]
    fn several_colours_keep_theirs() {
        assert!(ink_source("<svg><path fill=\"#e33\"/></svg>", "red", None).is_none());
        let (inked, tinted) = ink_source(
            "<svg><path fill=\"#e33\"/><path fill=\"currentColor\"/></svg>",
            "rgb(1 2 3)",
            None,
        )
        .unwrap();
        assert!(!tinted && inked.contains("color=\"rgb(1 2 3)\""));
        // A gradient, a sheet of its own: not one ink.
        assert!(ink_source("<svg><style>path{fill:red}</style><path/></svg>", "red", None).is_none());
    }

    #[test]
    fn the_view_box_gives_the_proportions() {
        assert_eq!(super::ratio("<svg viewBox=\"0 0 24 12\"></svg>"), Some(2.));
        assert_eq!(super::ratio("<svg><symbol viewBox=\"0 0 24 12\"/></svg>"), None);
    }

    #[test]
    fn a_sprite_takes_the_size_of_its_box() {
        let source = "<svg><use href=\"#a\"/><symbol id=\"a\" viewBox=\"0 0 1 1\"/></svg>";
        let (inked, _) = ink_source(source, "red", Some((32., 16.))).unwrap();
        assert!(inked.contains("width=\"32\" height=\"16\""));
    }
}
