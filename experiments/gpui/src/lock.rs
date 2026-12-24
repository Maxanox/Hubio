//! The lock screen. It only draws and checks the password: the lock itself
//! is the compositor's (`crates/hubio-compositor/src/layers.rs`). Exit code 0
//! unlocks; a crash leaves the screen locked, and this program starts again.
//!
//! EXPERIMENT: the password is the one of `HUBIO_LAB_PASSWORD` ("hubio" by
//! default). A real one must ask PAM, from a separate small program.

use std::{
    ops::Range,
    time::{Duration, Instant},
};

use gpui::{
    App, Bounds, Context, ElementInputHandler, EntityInputHandler, FocusHandle, FontWeight,
    KeyDownEvent, Pixels, Point, Role, TextInputConfiguration, UTF16Selection, Window,
    WindowBounds, WindowKind, WindowOptions, canvas, div, layer_shell::*, linear_color_stop,
    linear_gradient, point, prelude::*, px, size,
};

use crate::{
    core::{self, PulseView},
    icons::icon,
    theme::{self, color},
};

pub struct Lock {
    focus: FocusHandle,
    secret: String,
    /// A dead key waiting for its letter (`^` before `e`).
    marked: String,
    refused: Option<Instant>,
    view: PulseView,
}

pub fn open(cx: &mut App) {
    let options = WindowOptions {
        titlebar: None,
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.), px(0.)),
            size(px(0.), px(0.)),
        ))),
        app_id: Some("org.hubio.lock".into()),
        kind: WindowKind::LayerShell(LayerShellOptions {
            namespace: "hubio-lock".into(),
            layer: Layer::Overlay,
            anchor: Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
            exclusive_zone: Some(px(-1.)),
            keyboard_interactivity: KeyboardInteractivity::Exclusive,
            ..Default::default()
        }),
        ..Default::default()
    };
    cx.open_window(options, |window, cx| {
        let lock = cx.new(Lock::new);
        window.focus(&lock.read(cx).focus.clone(), cx);
        lock
    })
    .detach_and_log_err(cx);
}

impl Lock {
    fn new(cx: &mut Context<Self>) -> Self {
        // The clock, and how much Hubio does meanwhile. Only numbers: nothing
        // of what it works on shows on a locked screen.
        cx.spawn(async move |this, cx| {
            loop {
                let view = cx
                    .background_executor()
                    .spawn(async { core::pulse_view() })
                    .await;
                let alive = this.update(cx, |this, cx| {
                    this.view = view.unwrap_or_default();
                    cx.notify();
                });
                if alive.is_err() {
                    return;
                }
                cx.background_executor().timer(Duration::from_secs(5)).await;
            }
        })
        .detach();
        Self {
            focus: cx.focus_handle(),
            secret: String::new(),
            marked: String::new(),
            refused: None,
            view: PulseView::default(),
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "enter" => self.check(cx),
            "backspace" if event.keystroke.modifiers.control => self.secret.clear(),
            "backspace" => {
                self.secret.pop();
            }
            "escape" => self.secret.clear(),
            // The rest is text: it comes through the input handler, which
            // knows about dead keys.
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn check(&mut self, cx: &mut Context<Self>) {
        let wanted = std::env::var("HUBIO_LAB_PASSWORD").unwrap_or_else(|_| "hubio".into());
        if self.secret == wanted {
            std::process::exit(0);
        }
        self.secret.clear();
        self.refused = Some(Instant::now());
        cx.notify();
    }

    fn at_work(&self) -> Option<String> {
        let waiting = self.view.live.iter().filter(|e| e.is_question()).count();
        let working = self.view.working.len();
        let plural =
            |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
        let mut said = Vec::new();
        if working > 0 {
            said.push(plural(working, "thread at work", "threads at work"));
        }
        if waiting > 0 {
            said.push(plural(waiting, "question for you", "questions for you"));
        }
        (!said.is_empty()).then(|| said.join(" · "))
    }
}

impl Render for Lock {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Refused: the field shakes once.
        let shake = match self.refused {
            Some(at) if at.elapsed() < Duration::from_millis(420) && !cx.reduce_motion() => {
                window.request_animation_frame();
                let t = at.elapsed().as_secs_f32() / 0.42;
                (t * std::f32::consts::TAU * 3.).sin() * 10. * (1. - t)
            }
            _ => 0.,
        };
        let refused = self.refused.is_some() && self.secret.is_empty();
        let dots = self.secret.chars().count().min(24);
        let (entity, focus) = (cx.entity(), self.focus.clone());

        div()
            .id("lock")
            .role(Role::Window)
            .aria_label("Locked")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .size_full()
            .relative()
            .font_family(theme::FONT)
            .text_color(color("text"))
            .bg(linear_gradient(
                160.,
                linear_color_stop(color("menu"), 0.),
                linear_color_stop(color("bg"), 0.7),
            ))
            .flex()
            .flex_col()
            .items_center()
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        let handler = ElementInputHandler::new(bounds, entity);
                        window.handle_input(&focus, handler, cx);
                    },
                )
                .absolute()
                .size_full(),
            )
            .child(
                div()
                    .mt(px(120.))
                    .text_size(px(112.))
                    .line_height(px(120.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(theme::clock()),
            )
            .child(
                div()
                    .text_size(px(20.))
                    .text_color(color("text-2"))
                    .child(chrono::Local::now().format("%A %-d %B").to_string()),
            )
            .child(div().flex_1())
            .child(
                div()
                    .id("password")
                    .role(Role::PasswordInput)
                    .aria_label("Password")
                    .relative()
                    .left(px(shake))
                    .w(px(300.))
                    .h(px(44.))
                    .px(px(16.))
                    .rounded(px(22.))
                    .border_1()
                    .border_color(color(if refused {
                        "danger-line"
                    } else {
                        "line-strong"
                    }))
                    .bg(color("surface"))
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .child(icon("lock", 15., color("text-3")))
                    .children((0..dots).map(|_| {
                        div()
                            .size(px(7.))
                            .flex_none()
                            .rounded_full()
                            .bg(color("text"))
                    }))
                    .when(dots == 0, |field| {
                        field.child(
                            div()
                                .text_size(px(14.))
                                .text_color(color(if refused { "danger" } else { "text-3" }))
                                .child(if refused { "Try again" } else { "Password" }),
                        )
                    }),
            )
            .child(
                div()
                    .mt(px(18.))
                    .mb(px(110.))
                    .h(px(20.))
                    .text_size(px(13.))
                    .text_color(color("text-3"))
                    .children(self.at_work()),
            )
    }
}

impl EntityInputHandler for Lock {
    fn text_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        // Never handed out: an input method must not see a password.
        None
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let end = self.secret.encode_utf16().count();
        Some(UTF16Selection {
            range: end..end,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        (!self.marked.is_empty()).then(|| 0..self.marked.encode_utf16().count())
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.marked.clear();
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.marked.clear();
        self.refused = None;
        self.secret.extend(text.chars().filter(|c| !c.is_control()));
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.marked = text.to_owned();
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(bounds)
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }

    fn text_input_configuration(
        &mut self,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> TextInputConfiguration {
        TextInputConfiguration::default()
    }
}
