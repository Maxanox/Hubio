//! Hubio's theme, read from the one source every other window uses
//! (`ui/theme/hubio.css`): colours are not written a second time here.

use std::{borrow::Cow, cell::OnceCell, collections::HashMap, time::Duration};

use gpui::{App, BoxShadow, Hsla, Rgba, SharedString, px};

const CSS: &str = include_str!("../../../ui/theme/hubio.css");

/// The theme's font, as TrueType: GPUI does not read the woff2 files of
/// `ui/theme/fonts` (converted once with fontTools, see README.md).
const FONTS: [&[u8]; 3] = [
    include_bytes!("../fonts/inter-400.ttf"),
    include_bytes!("../fonts/inter-500.ttf"),
    include_bytes!("../fonts/inter-600.ttf"),
];
pub const FONT: &str = "Inter";

pub fn load_fonts(cx: &App) -> anyhow::Result<()> {
    cx.text_system()
        .add_fonts(FONTS.iter().map(|f| Cow::Borrowed(*f)).collect())
}

/// The first `:root` block of the theme: token → value.
fn tokens() -> HashMap<&'static str, &'static str> {
    let root = CSS.split_once(":root {").map_or("", |(_, rest)| rest);
    let root = root.split_once("\n}").map_or(root, |(block, _)| block);
    root.lines()
        .filter_map(|line| line.trim().strip_prefix("--hb-")?.split_once(':'))
        .map(|(name, value)| (name, value.trim().trim_end_matches(';')))
        .collect()
}

thread_local! {
    static TOKENS: OnceCell<HashMap<&'static str, &'static str>> = const { OnceCell::new() };
}

fn token(name: &str) -> &'static str {
    TOKENS.with(|t| {
        t.get_or_init(tokens)
            .get(name)
            .copied()
            .unwrap_or_else(|| panic!("no --hb-{name} in ui/theme/hubio.css"))
    })
}

/// A colour of the theme: `color("accent")` is `--hb-accent`.
pub fn color(name: &str) -> Hsla {
    parse_rgb(token(name)).unwrap_or_else(|| panic!("--hb-{name} is not an rgb() colour"))
}

/// `rgb(13 14 18)` or `rgb(255 255 255 / 0.04)`.
fn parse_rgb(value: &str) -> Option<Hsla> {
    let inside = value.strip_prefix("rgb(")?.strip_suffix(')')?;
    let (rgb, alpha) = match inside.split_once('/') {
        Some((rgb, a)) => (rgb, a.trim().parse().ok()?),
        None => (inside, 1.0),
    };
    let mut parts = rgb.split_whitespace().map(|p| p.parse::<f32>().ok());
    let mut next = || Some(parts.next()?? / 255.0);
    Some(
        Rgba {
            r: next()?,
            g: next()?,
            b: next()?,
            a: alpha,
        }
        .into(),
    )
}

/// A duration of the theme: `motion("motion-2")` is `--hb-motion-2`.
pub fn motion(name: &str) -> Duration {
    let ms = token(name).trim_end_matches("ms").parse().unwrap_or(200);
    Duration::from_millis(ms)
}

/// `--hb-ease-out`.
pub fn ease_out(t: f32) -> f32 {
    cubic_bezier(0.2, 0.0, 0.0, 1.0, t)
}

/// Pulse's curve when it grows: it goes a little past its size.
pub fn ease_grow(t: f32) -> f32 {
    cubic_bezier(0.3, 1.18, 0.5, 1.0, t)
}

/// The CSS `cubic-bezier()`. GPUI has none, but takes any function.
pub fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let at = |a: f32, b: f32, t: f32| {
        3.0 * a * t * (1.0 - t) * (1.0 - t) + 3.0 * b * t * t * (1.0 - t) + t * t * t
    };
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..20 {
        let middle = (low + high) / 2.0;
        if at(x1, x2, middle) < x {
            low = middle;
        } else {
            high = middle;
        }
    }
    at(y1, y2, (low + high) / 2.0)
}

pub fn shadow(y: f32, blur: f32, alpha: f32) -> Vec<BoxShadow> {
    vec![BoxShadow::new(px(0.), px(y), gpui::black().opacity(alpha)).blur_radius(px(blur))]
}

/// `HH:MM`, local time.
pub fn clock() -> SharedString {
    chrono::Local::now().format("%H:%M").to_string().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_theme_is_read_from_the_css() {
        assert!((Rgba::from(color("bg")).r - 13.0 / 255.0).abs() < 1e-6);
        assert!((color("line").a - 0.08).abs() < 1e-6);
        assert_eq!(motion("motion-2"), Duration::from_millis(360));
    }

    #[test]
    fn curves_match_css() {
        assert!(ease_out(0.0).abs() < 1e-3 && (ease_out(1.0) - 1.0).abs() < 1e-3);
        // cubic-bezier(.2,0,0,1) is already past 3/4 of the way at 0.35.
        assert!(ease_out(0.35) > 0.75);
        // Growing goes past the end, then comes back.
        assert!((60..90).any(|t| ease_grow(t as f32 / 100.0) > 1.005));
    }
}
