//! Alt+Tab: the open windows over the app in front, native ones included.
//! The compositor starts it on the first Alt+Tab (`--switcher`); it leaves
//! when Alt is released, on the chosen window.

use gpui::{
    App, Bounds, Context, FocusHandle, FontWeight, KeyDownEvent, ModifiersChangedEvent, Role,
    Window, WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, div,
    layer_shell::*, point, prelude::*, px, size,
};
use serde::Deserialize;
use serde_json::json;

use crate::{
    core,
    icons::icon,
    theme::{self, color},
};

#[derive(Debug, Clone, Deserialize)]
struct Win {
    id: u64,
    title: String,
    app_id: String,
    home: bool,
}

struct Switcher {
    focus: FocusHandle,
    windows: Vec<Win>,
    chosen: usize,
}

pub fn open(cx: &mut App) {
    // From the front to the back; the first Alt+Tab points at the second.
    let mut windows: Vec<Win> = core::compositor(json!({ "op": "list" }))
        .and_then(|answer| Ok(serde_json::from_value(answer["windows"].clone())?))
        .unwrap_or_default();
    windows.reverse();
    if windows.is_empty() {
        cx.quit();
        return;
    }
    let width = windows.len().min(6) as f32 * 168. + 24.;
    let options = WindowOptions {
        titlebar: None,
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.), px(0.)),
            size(px(width + 120.), px(300.)),
        ))),
        app_id: Some("org.hubio.switcher".into()),
        window_background: WindowBackgroundAppearance::Transparent,
        kind: WindowKind::LayerShell(LayerShellOptions {
            namespace: "hubio-switcher".into(),
            layer: Layer::Overlay,
            // No anchor: in the middle of the screen.
            anchor: Anchor::empty(),
            keyboard_interactivity: KeyboardInteractivity::Exclusive,
            ..Default::default()
        }),
        ..Default::default()
    };
    cx.open_window(options, move |window, cx| {
        let switcher = cx.new(|cx| Switcher {
            focus: cx.focus_handle(),
            chosen: 1 % windows.len(),
            windows,
        });
        window.focus(&switcher.read(cx).focus.clone(), cx);
        switcher
    })
    .detach_and_log_err(cx);
}

impl Switcher {
    fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let count = self.windows.len();
        let key = &event.keystroke;
        match key.key.as_str() {
            "tab" if key.modifiers.shift => self.chosen = (self.chosen + count - 1) % count,
            "tab" | "right" => self.chosen = (self.chosen + 1) % count,
            "left" => self.chosen = (self.chosen + count - 1) % count,
            "enter" => self.go(self.chosen),
            "escape" => std::process::exit(0),
            _ => return,
        }
        cx.notify();
    }

    fn on_modifiers(
        &mut self,
        event: &ModifiersChangedEvent,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        if !event.modifiers.alt && !event.modifiers.platform {
            self.go(self.chosen);
        }
    }

    fn go(&self, index: usize) {
        if let Some(win) = self.windows.get(index)
            && let Err(err) = core::compositor(json!({ "op": "focus", "id": win.id }))
        {
            eprintln!("switcher: {err:#}");
        }
        std::process::exit(0);
    }
}

impl Render for Switcher {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("switcher")
            .role(Role::ListBox)
            .aria_label("Open windows")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .on_modifiers_changed(cx.listener(Self::on_modifiers))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .font_family(theme::FONT)
            .text_color(color("text"))
            .child(
                div()
                    .p(px(12.))
                    .flex()
                    .gap(px(8.))
                    .rounded(px(20.))
                    .bg(color("menu"))
                    .border_1()
                    .border_color(color("line-strong"))
                    .shadow(theme::shadow(24., 60., 0.6))
                    .children(self.windows.iter().enumerate().take(6).map(|(i, w)| {
                        let title = match (w.home, w.title.is_empty()) {
                            (true, _) => "Hubio".to_owned(),
                            (_, true) => w.app_id.clone(),
                            _ => w.title.clone(),
                        };
                        let chosen = i == self.chosen;
                        div()
                            .id(i)
                            .role(Role::ListBoxOption)
                            .aria_label(title.clone())
                            .aria_selected(chosen)
                            .w(px(160.))
                            .py(px(18.))
                            .px(px(10.))
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(12.))
                            .rounded(px(14.))
                            .cursor_pointer()
                            .when(chosen, |tile| tile.bg(color("accent-soft")))
                            .hover(|tile| tile.bg(color("surface-hover")))
                            .on_click(cx.listener(move |this, _, _, _| this.go(i)))
                            .child(icon(
                                if w.home { "house" } else { "app-window" },
                                34.,
                                color(if chosen { "accent" } else { "text-2" }),
                            ))
                            .child(
                                div()
                                    .max_w_full()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .truncate()
                                    .child(title),
                            )
                    })),
            )
    }
}
