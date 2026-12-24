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
//!
//! What the sheets of the page say of its shapes (`.logo path { fill: … }`) was
//! lost too: it is written on them.

use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use layout_api::{LayoutElement, LayoutNode};
use malloc_size_of_derive::MallocSizeOf;
use script::layout_dom::ServoLayoutNode;
use servo_url::ServoUrl;
use style::color::{AbsoluteColor, ColorSpace};
use style::context::SharedStyleContext;
use style::properties::ComputedValues;
use style::values::computed::{Color, SVGPaint};
use style::values::generics::svg::SVGPaintKind;
use style_traits::ToCss;

const PREFIX: &str = "data:image/svg+xml;base64,";
/// How many parts of other files a drawing can take.
const MOST_PARTS: usize = 32;
/// Past this depth, the sheets are not looked at.
const DEEPEST: usize = 256;
/// Past this, the source is an illustration, not an icon: left as it is.
const MOST: usize = 128 * 1024;

pub(crate) struct Inked {
    pub url: ServoUrl,
    pub tint: Option<Tint>,
}

/// Drawn in white, to be painted in this colour.
#[derive(Clone, Copy, Debug, MallocSizeOf, PartialEq)]
pub(crate) enum Tint {
    /// The colour of the text, as it changes.
    Text,
    /// The one its sheets say. A transition of `fill` paints the same drawing
    /// in another colour, instead of drawing one for each of its steps.
    Said(AbsoluteColor),
}

impl Tint {
    pub(crate) fn color(&self, style: &ComputedValues) -> AbsoluteColor {
        match self {
            Self::Text => style.get_inherited_text().color,
            Self::Said(color) => *color,
        }
    }
}

/// What the sheets say of one element of the drawing, for its `style`: empty
/// when they say nothing.
#[derive(Default)]
pub(crate) struct Said {
    name: String,
    style: String,
    colors: Vec<AbsoluteColor>,
}

/// As every drawer reads it: `oklch()` and the like are too new for ours.
pub(crate) fn plain(color: &AbsoluteColor) -> String {
    let color = color.to_color_space(ColorSpace::Srgb);
    let byte = |value: f32| (value.clamp(0., 1.) * 255.).round();
    let [red, green, blue, alpha] = *color.raw_components();
    format!(
        "rgba({},{},{},{})",
        byte(red),
        byte(green),
        byte(blue),
        alpha.clamp(0., 1.)
    )
}

fn paint(
    paint: &SVGPaint,
    style: &ComputedValues,
    ink: &AbsoluteColor,
    colors: &mut Vec<AbsoluteColor>,
) -> Option<String> {
    match &paint.kind {
        SVGPaintKind::None => Some("none".into()),
        SVGPaintKind::Color(color) => {
            let current = &style.get_inherited_text().color;
            if *color == Color::currentcolor() && current == ink {
                return Some("currentColor".into());
            }
            let color = color.resolve_to_absolute(current);
            colors.push(color);
            Some(plain(&color))
        },
        SVGPaintKind::PaintServer(url) => {
            let url = url.to_css_string();
            let id = url.rsplit_once('#')?.1.trim_end_matches(['"', '\'', ')']);
            id.chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
                .then(|| format!("url(#{id})"))
        },
        _ => None,
    }
}

/// What the sheets of the page say of the elements of a drawing, in the order
/// of its source. The style engine doesn't know the attributes of a shape
/// (`fill="none"`): an element that has the style of its parent says nothing,
/// and its attributes keep the word.
pub(crate) fn said(
    svg: ServoLayoutNode<'_>,
    url: &ServoUrl,
    context: &SharedStyleContext,
) -> Vec<Said> {
    let mut all = Vec::new();
    if url.as_str().len() <= MOST {
        let ink = svg.style(context).get_inherited_text().color;
        say(svg, None, 0, &ink, context, &mut all);
    }
    all
}

fn say(
    node: ServoLayoutNode<'_>,
    parent: Option<&ComputedValues>,
    depth: usize,
    ink: &AbsoluteColor,
    context: &SharedStyleContext,
    all: &mut Vec<Said>,
) {
    let Some(element) = node.as_element().filter(|_| depth < DEEPEST) else {
        return;
    };
    let name = element.local_name().to_string();
    // What is under `display: none` has no style.
    if element.style_data().is_none_or(|data| !data.element_data.borrow().has_styles()) {
        all.push(Said { name, ..Default::default() });
        for child in node.dom_children() {
            say(child, parent, depth + 1, ink, context, all);
        }
        return;
    }
    let style = element.style(context);
    let initial = context.stylist.device().default_computed_values();
    let from = parent.unwrap_or(initial);
    let (mine, theirs) = (style.get_inherited_svg(), from.get_inherited_svg());
    let mut said = String::new();
    let mut colors = Vec::new();
    if mine.fill != theirs.fill &&
        let Some(fill) = paint(&mine.fill, &style, ink, &mut colors)
    {
        said.push_str(&format!("fill:{fill};"));
    }
    if mine.stroke != theirs.stroke &&
        let Some(stroke) = paint(&mine.stroke, &style, ink, &mut colors)
    {
        said.push_str(&format!("stroke:{stroke};"));
    }
    if mine.stroke_width != theirs.stroke_width {
        said.push_str(&format!("stroke-width:{};", mine.stroke_width.to_css_string()));
    }
    // The page applies those of the `<svg>` itself to its box.
    if parent.is_some() {
        let opacity = style.get_effects().opacity;
        if opacity != 1. {
            said.push_str(&format!("opacity:{opacity};"));
        }
        if style.get_box().display.is_none() {
            said.push_str("display:none;");
        }
    }
    all.push(Said {
        name,
        style: said,
        colors,
    });
    for child in node.dom_children() {
        say(child, Some(&style), depth + 1, ink, context, all);
    }
}

/// Whether an element of a drawing must be drawn again. `fill` and `stroke`
/// mean nothing elsewhere: a page only says them of drawings.
pub(crate) fn draws_otherwise(before: &ComputedValues, after: &ComputedValues) -> bool {
    let (before, after) = (before.get_inherited_svg(), after.get_inherited_svg());
    before.fill != after.fill ||
        before.stroke != after.stroke ||
        before.stroke_width != after.stroke_width
}

/// Writes them on the elements of the source.
fn write_said(source: &str, all: &[Said]) -> String {
    let mut written = String::with_capacity(source.len());
    let mut rest = source;
    for said in all {
        let Some(at) = next_element(rest) else {
            break;
        };
        let name = &rest[at..at + rest[at..].find([' ', '>', '/', '\n']).unwrap_or(0)];
        // The source is no longer the page's: better nothing than a wrong shape.
        if name.rsplit(':').next() != Some(&*said.name) {
            return source.to_owned();
        }
        let after = at + name.len();
        let Some(end) = rest[after..].find('>').map(|end| after + end) else {
            break;
        };
        written.push_str(&rest[..after]);
        let attributes = &rest[after..end];
        if said.style.is_empty() {
            written.push_str(attributes);
        } else {
            let mut attributes = attributes.to_owned();
            for name in ["fill", "stroke"] {
                if said.style.split(';').any(|s| s.starts_with(&format!("{name}:"))) {
                    attributes = without(&attributes, name).0;
                }
            }
            let (attributes, style) = without(&attributes, "style");
            let style = style.map(|s| format!("{s};")).unwrap_or_default();
            written.push_str(&format!(" style=\"{style}{}\"{attributes}", said.style));
        }
        rest = &rest[end..];
    }
    written.push_str(rest);
    written
}

/// Where the name of the next element is: not an end, a comment or an
/// instruction.
fn next_element(source: &str) -> Option<usize> {
    let mut at = 0;
    loop {
        at += source[at..].find('<')?;
        if source[at..].starts_with("<!--") {
            at += source[at..].find("-->")?;
        } else if source[at + 1..].starts_with(|c: char| c.is_alphabetic()) {
            return Some(at + 1);
        }
        at += 1;
    }
}

/// The attributes without this one, and what it said.
fn without(attributes: &str, name: &str) -> (String, Option<String>) {
    let start = format!(" {name}=\"");
    let Some(at) = attributes.find(&start) else {
        return (attributes.to_owned(), None);
    };
    let value = &attributes[at + start.len()..];
    let Some(end) = value.find('"') else {
        return (attributes.to_owned(), None);
    };
    (
        format!("{}{}", &attributes[..at], &value[end + 1..]),
        Some(value[..end].to_owned()),
    )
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
pub(crate) fn ink(
    url: &ServoUrl,
    said: &[Said],
    color: &str,
    size: Option<(f32, f32)>,
) -> Option<Inked> {
    let encoded = url.as_str().strip_prefix(PREFIX)?;
    if encoded.len() > MOST {
        return None;
    }
    let source = String::from_utf8(STANDARD.decode(encoded).ok()?).ok()?;
    let untouched = said.iter().all(|said| said.style.is_empty());
    let mut source = if untouched { source } else { write_said(&source, said) };
    let mut tint = None;
    if !is_rich(&source) &&
        let Some(only) = one_color(&source) &&
        let Some(color) = said
            .iter()
            .flat_map(|said| &said.colors)
            .find(|color| plain(color) == only)
    {
        tint = Some(Tint::Said(*color));
        source = source.replace(&only, "#fff");
    }
    let inked = match ink_source(&source, color, size) {
        Some((inked, tinted)) => {
            if tinted {
                tint = Some(Tint::Text);
            }
            inked
        },
        None if untouched => return None,
        None => source,
    };
    let url = ServoUrl::parse(&format!("{PREFIX}{}", STANDARD.encode(inked))).ok()?;
    Some(Inked { url, tint })
}

/// The files that a drawing takes parts of (`<use href="icons.svg#one">`): Servo
/// only looks for them in the page. `find` gives the text of one, by its address
/// as written, once it is there. `None` when there is nothing to put in place.
pub(crate) fn with_sprites(
    url: &ServoUrl,
    find: impl FnMut(&str) -> Option<Arc<str>>,
) -> Option<ServoUrl> {
    let encoded = url.as_str().strip_prefix(PREFIX)?;
    if encoded.len() > MOST {
        return None;
    }
    let source = String::from_utf8(STANDARD.decode(encoded).ok()?).ok()?;
    let source = put_sprites(&source, find)?;
    ServoUrl::parse(&format!("{PREFIX}{}", STANDARD.encode(source))).ok()
}

fn put_sprites(source: &str, mut find: impl FnMut(&str) -> Option<Arc<str>>) -> Option<String> {
    let mut result = source.to_owned();
    let mut taken = String::new();
    let mut seen: Vec<&str> = Vec::new();
    for tag in source.split("<use").skip(1) {
        let attributes = &tag[..tag.find('>')?];
        // Also `xlink:href`.
        let Some(href) = attribute(attributes, "href") else {
            continue;
        };
        let Some((file, id)) = href.split_once('#') else {
            continue;
        };
        if file.is_empty() || id.is_empty() || seen.contains(&href) {
            continue;
        }
        if seen.len() == MOST_PARTS || taken.len() > MOST {
            break;
        }
        seen.push(href);
        let Some(text) = find(&file.replace("&amp;", "&")) else {
            continue;
        };
        take(&text, id, &mut taken);
        result = result.replace(&format!("\"{href}\""), &format!("\"#{id}\""));
    }
    if taken.is_empty() {
        return None;
    }
    let end = result.rfind("</svg>")?;
    // Only there to be used: what is not a `<symbol>` would be drawn twice.
    result.insert_str(end, &format!("<defs>{taken}</defs>"));
    Some(result)
}

/// Adds the element of this name to `taken`, and those it uses.
fn take(text: &str, id: &str, taken: &mut String) {
    let mut left = vec![id.to_owned()];
    let mut done: Vec<String> = Vec::new();
    while let Some(id) = left.pop() {
        if done.len() == 16 || done.contains(&id) {
            continue;
        }
        if let Some(element) = element_with_id(text, &id) {
            for part in element.split('#').skip(1) {
                let end = part.find(['"', '\'', ')']).unwrap_or(0);
                left.push(part[..end].to_owned());
            }
            taken.push_str(element);
        }
        done.push(id);
    }
}

fn attribute<'a>(attributes: &'a str, name: &str) -> Option<&'a str> {
    let mut from = 0;
    while let Some(found) = attributes[from..].find(name) {
        let at = from + found;
        from = at + name.len();
        if !attributes[..at].ends_with([' ', '\t', '\n', '\r', ':']) {
            continue;
        }
        let value = attributes[from..].trim_start().strip_prefix('=')?.trim_start();
        let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        return value[1..].split_once(quote).map(|(value, _)| value);
    }
    None
}

const MOST_OF_TAG: usize = 4096;

/// The source of the element of this name, with what is in it.
fn element_with_id<'a>(text: &'a str, id: &str) -> Option<&'a str> {
    let at = [format!("id=\"{id}\""), format!("id='{id}'")]
        .iter()
        .find_map(|word| text.find(word.as_str()))?;
    let start = text[..at].rfind('<')?;
    let name = text[start + 1..at].split_ascii_whitespace().next()?;
    let tag_end = at + text[at..].find('>')? + 1;
    if text[..tag_end].ends_with("/>") {
        return Some(&text[start..tag_end]);
    }
    let (open, close) = (format!("<{name}"), format!("</{name}"));
    let (mut depth, mut from) = (1, tag_end);
    loop {
        let end = from + text[from..].find(&close)?;
        // Another one of the same kind, inside of it.
        depth += text[from..end]
            .match_indices(&open)
            .filter(|(at, _)| {
                let rest = &text[from + at + open.len()..];
                let is_it = rest.starts_with(|c: char| c.is_ascii_whitespace() || c == '>');
                // Its end is near: a file without any is not read over and over.
                is_it &&
                    rest.bytes()
                        .take(MOST_OF_TAG)
                        .position(|byte| byte == b'>')
                        .is_some_and(|end| !rest[..end].ends_with('/'))
            })
            .count();
        depth -= 1;
        from = end + text[end..].find('>')? + 1;
        if depth == 0 {
            return Some(&text[start..from]);
        }
    }
}

/// Has colours that come from elsewhere than a fill or a stroke.
fn is_rich(source: &str) -> bool {
    [
        "<style",
        "<image",
        "<foreignObject",
        "stop-color",
        "flood-color",
        "<filter",
    ]
    .iter()
    .any(|s| source.contains(s))
}

/// What its shapes are painted with.
fn inks(source: &str) -> impl Iterator<Item = &str> {
    paints(source, "fill")
        .chain(paints(source, "stroke"))
        .filter(|v| !matches!(*v, "none" | "transparent" | "inherit" | ""))
}

/// The colour of all its shapes, when there is only one.
fn one_color(source: &str) -> Option<String> {
    let mut inks = inks(source);
    let first = inks.next()?;
    inks.all(|ink| ink == first).then(|| first.to_owned())
}

fn ink_source(source: &str, color: &str, size: Option<(f32, f32)>) -> Option<(String, bool)> {
    let (after_name, root) = root(source)?;
    let root_has = |name: &str| {
        paints(root, name).next().is_some()
    };

    let (mut current, mut other) = (false, false);
    for value in inks(source) {
        if is_current_color(value) {
            current = true;
        } else {
            other = true;
        }
    }
    let rich = is_rich(source);
    // It has a colour of its own to give to `currentColor`.
    let own = root_has("color");

    let mut attributes = String::new();
    let mut tinted = false;
    if !own {
        // Without a word about it, a shape is black.
        if current && !rich && !other {
            tinted = true;
            attributes.push_str(" color=\"#fff\"");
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
        // A shape without a word about its colour is black.
        assert!(ink_source("<svg><path/></svg>", "red", None).is_none());
        for source in [
            "<svg fill=\"currentColor\"><path d=\"M0 0\"/></svg>",
            "<svg fill=\"none\" stroke=\"currentColor\"><path d=\"M0 0\"/></svg>",
            "<svg><path style=\"fill:currentcolor;opacity:.5\"/></svg>",
        ] {
            let (inked, tinted) = ink_source(source, "red", None).unwrap();
            assert!(tinted, "{source}");
            assert!(inked.starts_with("<svg color=\"#fff\""), "{inked}");
        }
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
    fn what_the_sheets_say_is_written_on_the_shapes() {
        let said = |name: &str, style: &str| super::Said {
            name: name.into(),
            style: style.into(),
            ..Default::default()
        };
        let source = "<svg a=\"b\"><!-- <g> --><g><path d=\"M0\" fill=\"#000\"/></g><path style=\"x:y\"/></svg>";
        let all = [
            said("svg", ""),
            said("g", ""),
            said("path", "fill:red;"),
            said("path", "opacity:0;"),
        ];
        assert_eq!(
            super::write_said(source, &all),
            "<svg a=\"b\"><!-- <g> --><g><path style=\"fill:red;\" d=\"M0\"/></g><path style=\"x:y;opacity:0;\"/></svg>"
        );
        // Another drawing than the one of the page: left alone.
        assert_eq!(super::write_said("<svg><g/></svg>", &[said("svg", ""), said("path", "fill:red;")]), "<svg><g/></svg>");
    }

    #[test]
    fn one_colour_is_found() {
        let one = |source| super::one_color(source);
        assert_eq!(one("<svg><g fill=\"red\" stroke=\"none\"/><g style=\"fill:red\"/></svg>").as_deref(), Some("red"));
        assert_eq!(one("<svg><g fill=\"red\"/><g fill=\"blue\"/></svg>"), None);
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

    #[test]
    fn a_part_of_another_file_is_put_in_place() {
        let file = "<svg><symbol id=\"a\" viewBox=\"0 0 2 2\"><g><g fill=\"url(#b)\"/></g></symbol>\
            <linearGradient id=\"b\"><stop/></linearGradient><g id='c'><g><g/></g><path/></g></svg>";
        let put = |source: &str| {
            put_sprites(source, |name| (name == "/i.svg?a&b").then(|| file.into()))
        };
        assert_eq!(
            put("<svg><use href=\"/i.svg?a&amp;b#a\"></use></svg>").unwrap(),
            "<svg><use href=\"#a\"></use><defs><symbol id=\"a\" viewBox=\"0 0 2 2\"><g><g fill=\"url(#b)\"/></g></symbol>\
            <linearGradient id=\"b\"><stop/></linearGradient></defs></svg>"
        );
        assert_eq!(
            put("<svg><use xlink:href=\"/i.svg?a&amp;b#c\"/></svg>").unwrap(),
            "<svg><use xlink:href=\"#c\"/><defs><g id='c'><g><g/></g><path/></g></defs></svg>"
        );
        assert_eq!(put("<svg><use href=\"#a\"/></svg>"), None);
        assert_eq!(put("<svg><use href=\"/other.svg#a\"/></svg>"), None);
    }
}
