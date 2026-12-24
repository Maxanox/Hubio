//! The Lucide icons these pieces use (ISC licence, icons/LICENSE-Lucide.txt).

use gpui::{Hsla, Svg, prelude::*, px, svg};

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        fn bytes(name: &str) -> &'static [u8] {
            match name {
                $($name => include_bytes!(concat!("../icons/", $name, ".svg")),)*
                _ => include_bytes!("../icons/sparkles.svg"),
            }
        }
    };
}
icons!(
    "app-window",
    "battery-low",
    "bot",
    "check",
    "download",
    "hand",
    "house",
    "lock",
    "moon",
    "pause",
    "play",
    "search",
    "send",
    "skip-back",
    "skip-forward",
    "square",
    "triangle-alert",
);

pub fn icon(name: &str, size: f32, color: Hsla) -> Svg {
    svg()
        .data(bytes(name))
        .size(px(size))
        .flex_none()
        .text_color(color)
}

/// The names the core gives (`crates/hubio-core/src/pulse.rs`).
pub fn of_pulse(name: &str) -> &'static str {
    match name {
        "thread" => "send",
        "check" => "check",
        "alert" => "triangle-alert",
        "ask" => "hand",
        "download" => "download",
        "battery" => "battery-low",
        "app" => "app-window",
        _ => "sparkles",
    }
}
