//! Pulse, drawn natively above everything, any app included.
//!
//! Same rules as `ui/src/lib/components/pulse/Pulse.svelte`: the old content
//! leaves (160 ms), the shape changes (360 ms, going a little past its size
//! only when it grows), the new content comes in piece by piece. The data and
//! the ranking come from the core (`pulse_view`), as for the Svelte one.

use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Bounds, Context, Div, FontWeight, Hsla, MouseMoveEvent, Pixels, Point, Role,
    SharedString, Size, Stateful, TextRun, Window, WindowBackgroundAppearance, WindowBounds,
    WindowKind, WindowOptions, div, font, layer_shell::*, point, prelude::*, px, size,
};
use serde_json::Value;

use crate::{
    core::{self, Entry, Part, PulseView},
    icons::{icon, of_pulse},
    theme::{self, color},
};

const WINDOW: Size<Pixels> = size(px(640.), px(560.));
const REST_WIDTH: f32 = 300.;
const PANEL_WIDTH: f32 = 460.;
const HEIGHT: f32 = 30.;
const TOP: f32 = 5.;
/// As often as the Svelte one.
const POLL: Duration = Duration::from_millis(1500);

#[derive(Clone)]
enum Center {
    Rest,
    Entry(Box<Entry>),
    Open,
}

impl Center {
    fn key(&self) -> &str {
        match self {
            Center::Rest => "rest",
            Center::Entry(e) => &e.key,
            Center::Open => "open",
        }
    }
}

pub struct Pulse {
    view: PulseView,
    /// The last event already shown (or already there at the start).
    seen: Option<u64>,
    /// A message passing by, until when.
    message: Option<(Entry, Instant)>,
    open: bool,
    /// Opened by resting on it: leaving closes it.
    by_hover: bool,
    resting: Option<(Point<Pixels>, Instant)>,
    shown: Center,
    leaving: Option<Center>,
    changed: Instant,
    from: (f32, f32),
    to: (f32, f32),
}

pub fn open(cx: &mut App) {
    let options = WindowOptions {
        titlebar: None,
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.), px(0.)),
            WINDOW,
        ))),
        app_id: Some("org.hubio.pulse".into()),
        window_background: WindowBackgroundAppearance::Transparent,
        kind: WindowKind::LayerShell(LayerShellOptions {
            namespace: "hubio-pulse".into(),
            layer: Layer::Overlay,
            anchor: Anchor::TOP,
            keyboard_interactivity: KeyboardInteractivity::None,
            ..Default::default()
        }),
        ..Default::default()
    };
    cx.open_window(options, |_, cx| cx.new(Pulse::new))
        .detach_and_log_err(cx);
}

impl Pulse {
    fn new(cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| {
            loop {
                let view = cx
                    .background_executor()
                    .spawn(async { core::pulse_view() })
                    .await;
                let alive = this.update(cx, |this, cx| {
                    match view {
                        Ok(view) => this.receive(view, cx),
                        Err(err) => eprintln!("pulse: {err:#}"),
                    }
                    this.tick(cx);
                });
                if alive.is_err() {
                    return;
                }
                cx.background_executor().timer(POLL).await;
            }
        })
        .detach();
        Self {
            view: PulseView::default(),
            seen: None,
            message: None,
            open: false,
            by_hover: false,
            resting: None,
            shown: Center::Rest,
            leaving: None,
            changed: Instant::now() - Duration::from_secs(1),
            from: (REST_WIDTH, HEIGHT),
            to: (REST_WIDTH, HEIGHT),
        }
    }

    fn receive(&mut self, view: PulseView, cx: &mut Context<Self>) {
        let last = view.events.iter().filter_map(|e| e.seq).max().unwrap_or(0);
        if let Some(seen) = self.seen {
            let new = view
                .events
                .iter()
                .rfind(|e| e.takes_bar && e.seq.is_some_and(|s| s > seen));
            if let Some(entry) = new {
                let until = Instant::now() + Duration::from_millis(entry.duration_ms);
                self.message = Some((entry.clone(), until));
            }
        }
        self.seen = Some(last);
        self.view = view;
        cx.notify();
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        if self
            .message
            .as_ref()
            .is_some_and(|(_, until)| Instant::now() >= *until)
        {
            self.message = None;
            cx.notify();
        }
    }

    /// What holds the centre: the best rank among what lives and the message.
    fn center(&self) -> Center {
        if self.open {
            return Center::Open;
        }
        self.message
            .iter()
            .map(|(e, _)| e)
            .chain(self.view.live.iter().filter(|e| e.takes_bar))
            .min_by_key(|e| e.rank)
            .map_or(Center::Rest, |e| Center::Entry(Box::new(e.clone())))
    }

    fn act(&mut self, action: Value, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let view = cx
                .background_executor()
                .spawn(async move { core::act(&action).and_then(|()| core::pulse_view()) })
                .await;
            this.update(cx, |this, cx| match view {
                Ok(view) => this.receive(view, cx),
                Err(err) => eprintln!("pulse: {err:#}"),
            })
            .ok();
        })
        .detach();
    }

    /// The width and height this content asks for.
    fn measure(&self, center: &Center, window: &Window) -> (f32, f32) {
        match center {
            Center::Rest => (REST_WIDTH, HEIGHT),
            Center::Entry(e) => {
                let mut width = 10. + 18. + 9. + text_width(&e.parts, window);
                if e.ends_at.is_some() {
                    width += 9. + 40.;
                }
                if e.playing.is_some() {
                    width += 9. + 18.;
                }
                if e.progress.is_some() {
                    width += 9. + 46.;
                }
                for action in &e.actions {
                    width += 9.
                        + if action["do"] == "control" {
                            24.
                        } else {
                            20. + label_width(action["label"].as_str().unwrap_or(""), 12., window)
                        };
                }
                ((width + 10.).min(560.), HEIGHT)
            }
            Center::Open => {
                let rows = self.view.live.len() + self.view.working.len();
                let earlier = self.view.events.len().min(5);
                let mut height = 20. + 32. + rows.max(1) as f32 * 38.;
                if earlier > 0 {
                    height += 38. + earlier as f32 * 38.;
                }
                (PANEL_WIDTH, height.min(530.))
            }
        }
    }

    fn on_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.open {
            return;
        }
        // A real hand shakes: only a move of more than 8 px starts over.
        if let Some((at, _)) = self.resting
            && (event.position - at).magnitude() <= 8.
        {
            return;
        }
        let since = Instant::now();
        self.resting = Some((event.position, since));
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(600))
                .await;
            this.update(cx, |this, cx| {
                if this.resting.is_some_and(|(_, s)| s == since) {
                    this.open = true;
                    this.by_hover = true;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn on_hover(&mut self, hovered: bool, cx: &mut Context<Self>) {
        if hovered {
            return;
        }
        self.resting = None;
        if self.open && self.by_hover {
            self.open = false;
            cx.notify();
        }
    }
}

fn text_run(len: usize, weight: FontWeight, color: Hsla) -> TextRun {
    let mut font = font(theme::FONT);
    font.weight = weight;
    TextRun {
        len,
        font,
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    }
}

fn label_width(text: &str, size: f32, window: &Window) -> f32 {
    let run = text_run(text.len(), FontWeight::MEDIUM, color("text"));
    let line = window
        .text_system()
        .shape_line(text.to_owned().into(), px(size), &[run], None);
    f32::from(line.width).ceil()
}

fn text_width(parts: &[Part], window: &Window) -> f32 {
    parts
        .iter()
        .map(|p| label_width(&p.text, 13., window))
        .sum()
}

/// How far an animation is, 0 to 1.
fn progress(since: Instant, delay: u64, duration: Duration) -> f32 {
    let elapsed = since.elapsed().as_secs_f32() - delay as f32 / 1000.;
    (elapsed / duration.as_secs_f32()).clamp(0., 1.)
}

fn tone(name: &str) -> (Hsla, Hsla) {
    match name {
        "accent" | "teal" => (color("accent"), color("accent-soft")),
        "ok" => (color("ok"), color("ok-soft")),
        "warn" => (color("warn"), color("warn-soft")),
        "danger" => (color("danger"), color("danger-soft")),
        _ => (color("text-2"), color("surface-strong")),
    }
}

fn avatar(name: &str, tint: &str) -> AnyElement {
    let (ink, soft) = tone(tint);
    div()
        .size(px(18.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(soft)
        .child(icon(of_pulse(name), 12., ink))
        .into_any_element()
}

fn sentence(parts: &[Part]) -> Div {
    div()
        .flex()
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        .children(parts.iter().map(|p| {
            let text = div().child(SharedString::from(p.text.clone()));
            if p.data {
                text.font_weight(FontWeight::MEDIUM)
                    .text_color(color("text"))
            } else {
                text.text_color(color("text-2"))
            }
        }))
}

fn wave(playing: bool, window: &Window) -> AnyElement {
    let seconds = START.with(|s| s.elapsed().as_secs_f32());
    if playing {
        window.request_animation_frame();
    }
    div()
        .flex()
        .items_center()
        .gap(px(2.))
        .h(px(12.))
        .children([0., 0.3, 0.6, 0.15, 0.45].map(|delay| {
            // 900 ms each way, ease-in-out, as the CSS keyframes.
            let t = ((seconds + delay) / 0.9) % 2.;
            let t = if t > 1. { 2. - t } else { t };
            let height = if playing {
                3. + 9. * theme::cubic_bezier(0.42, 0., 0.58, 1., t)
            } else {
                3.
            };
            div()
                .w(px(2.))
                .h(px(height))
                .rounded(px(1.))
                .bg(color("ok"))
        }))
        .into_any_element()
}

thread_local! {
    static START: Instant = Instant::now();
}

fn remaining(ends_at: u64) -> String {
    let now = chrono::Utc::now().timestamp_millis() as u64;
    let seconds = ends_at.saturating_sub(now) / 1000;
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

fn bar(progress: f32) -> AnyElement {
    div()
        .w(px(46.))
        .h(px(4.))
        .flex_none()
        .rounded(px(2.))
        .bg(color("surface-strong"))
        .child(
            div()
                .w(px(46. * progress.clamp(0., 1.)))
                .h_full()
                .rounded(px(2.))
                .bg(color("accent")),
        )
        .into_any_element()
}

fn button(id: String, action: &Value, primary: bool, cx: &mut Context<Pulse>) -> Stateful<Div> {
    let label = action["label"].as_str().unwrap_or("Open").to_owned();
    let run = action.clone();
    let base = div()
        .id(SharedString::from(id))
        .role(Role::Button)
        .aria_label(label.clone())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.act(run.clone(), cx);
        }));
    if action["do"] == "control" {
        let name = match action["control"].as_str().unwrap_or("") {
            "pause" => "pause",
            "next" => "skip-forward",
            "previous" => "skip-back",
            "stop" => "square",
            _ => "play",
        };
        return base
            .size(px(24.))
            .rounded(px(12.))
            .hover(|s| s.bg(color("surface-strong")))
            .child(icon(name, 14., color("text-2")));
    }
    let base = base
        .h(px(22.))
        .px(px(9.))
        .rounded(px(11.))
        .border_1()
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .child(label);
    if primary {
        base.border_color(gpui::transparent_black())
            .bg(color("text"))
            .text_color(color("on-light"))
    } else {
        base.border_color(color("line-strong"))
            .hover(|s| s.bg(color("surface-hover")))
    }
}

impl Pulse {
    /// The pieces of the pill, in order (they come in one after the other).
    fn pieces(&self, center: &Center, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let e = match center {
            Center::Rest => {
                return vec![
                    icon("search", 14., color("text-3")).into_any_element(),
                    div()
                        .flex_1()
                        .text_color(color("text-3"))
                        .child("Search or ask Hubio")
                        .into_any_element(),
                ];
            }
            Center::Entry(e) => e,
            Center::Open => return Vec::new(),
        };
        let mut pieces = vec![
            avatar(&e.icon, &e.tone),
            sentence(&e.parts).into_any_element(),
        ];
        if let Some(ends_at) = e.ends_at {
            pieces.push(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(remaining(ends_at))
                    .into_any_element(),
            );
        }
        if let Some(playing) = e.playing {
            pieces.push(wave(playing, window));
        }
        if let Some(progress) = e.progress {
            pieces.push(bar(progress));
        }
        for (i, action) in e.actions.iter().enumerate() {
            let primary = e.is_question() && i == 0 && action["do"] == "resolve";
            let id = format!("{}-{i}", e.key);
            pieces.push(button(id, action, primary, cx).into_any_element());
        }
        pieces
    }

    fn line(&self, e: &Entry, live: bool, cx: &mut Context<Self>) -> Div {
        let actions = e.actions.iter().enumerate().map(|(i, a)| {
            let id = format!("row-{}-{:?}-{i}", e.key, e.seq);
            button(id, a, e.is_question() && i == 0, cx)
        });
        row()
            .when(live && e.is_question(), |row| row.bg(color("warn-soft")))
            .child(avatar(&e.icon, &e.tone))
            .child(sentence(&e.parts).flex_1())
            .when_some(e.ends_at, |row, end| row.child(remaining(end)))
            .children(actions)
    }

    fn panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let view = &self.view;
        let mut rows: Vec<Div> = view.live.iter().map(|e| self.line(e, true, cx)).collect();
        rows.extend(view.working.iter().map(|w| {
            let state = match w.step {
                _ if w.waiting => "waiting for you".to_owned(),
                Some((done, total)) => format!("{done} of {total} steps"),
                None => "working…".to_owned(),
            };
            row()
                .child(avatar("thread", "accent"))
                .child(sentence(&w.parts).flex_1())
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(color("text-3"))
                        .child(state),
                )
        }));
        if rows.is_empty() {
            rows.push(
                row()
                    .text_color(color("text-3"))
                    .child("Nothing is happening right now."),
            );
        }
        let earlier: Vec<Div> = view
            .events
            .iter()
            .rev()
            .take(5)
            .map(|e| self.line(e, false, cx))
            .collect();
        div()
            .w(px(PANEL_WIDTH - 2.))
            .p(px(10.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                div()
                    .px(px(8.))
                    .pb(px(8.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Live now"),
            )
            .children(rows)
            .when(!earlier.is_empty(), |panel| {
                panel
                    .child(div().h(px(1.)).mx(px(4.)).my(px(6.)).bg(color("line")))
                    .child(
                        div()
                            .px(px(8.))
                            .text_size(px(12.))
                            .text_color(color("text-3"))
                            .child("Earlier"),
                    )
                    .children(earlier)
            })
            .into_any_element()
    }

    /// A layer of the pill: `enter` and `leave` go from 0 to 1.
    fn layer(
        &self,
        center: &Center,
        leave: Option<f32>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let motion = theme::motion("motion-1");
        let moved = |i: usize, piece: AnyElement| {
            let (opacity, dy) = match leave {
                Some(t) => (1. - t, -7. * t),
                None => {
                    let t = theme::ease_out(progress(self.changed, 110 + 28 * i as u64, motion));
                    (t, 7. * (1. - t))
                }
            };
            div()
                .relative()
                .flex()
                .items_center()
                .min_w_0()
                .top(px(dy))
                .opacity(opacity)
                .child(piece)
        };
        if let Center::Open = center {
            return moved(0, self.panel(cx)).into_any_element();
        }
        let pieces = self.pieces(center, window, cx);
        div()
            .absolute()
            .top_0()
            .left_0()
            .h(px(28.))
            .pl(px(10.))
            .pr(px(6.))
            .flex()
            .items_center()
            .gap(px(9.))
            .whitespace_nowrap()
            .children(pieces.into_iter().enumerate().map(|(i, p)| moved(i, p)))
            .into_any_element()
    }
}

fn row() -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .h(px(36.))
        .px(px(10.))
        .rounded(px(11.))
}

impl Render for Pulse {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shape = theme::motion("motion-2");
        let ease = |growing: bool, t: f32| {
            if growing {
                theme::ease_grow(t)
            } else {
                theme::ease_out(t)
            }
        };
        let size_now = |this: &Self| {
            let growing = this.to.0 >= this.from.0 && this.to.1 >= this.from.1;
            let t = ease(growing, progress(this.changed, 0, shape));
            (
                this.from.0 + (this.to.0 - this.from.0) * t,
                this.from.1 + (this.to.1 - this.from.1) * t,
            )
        };

        let center = self.center();
        let to = self.measure(&center, window);
        if center.key() != self.shown.key() {
            self.from = size_now(self);
            self.leaving = Some(std::mem::replace(&mut self.shown, center));
            self.to = to;
            self.changed = Instant::now();
        } else {
            self.shown = center;
            if to != self.to {
                self.from = size_now(self);
                self.to = to;
                // The content stays: only the shape follows it.
                self.changed = Instant::now() - Duration::from_millis(0);
            }
        }
        if self.changed.elapsed() < Duration::from_millis(600) {
            window.request_animation_frame();
        } else {
            self.leaving = None;
        }

        let (width, height) = size_now(self);
        let left = (f32::from(WINDOW.width) - width) / 2.;
        // Only the pill takes the mouse: around it, clicks reach the app.
        window.set_input_region(Some(&[Bounds::new(
            point(px(left), px(TOP)),
            size(px(width), px(height)),
        )]));

        let shown = self.shown.clone();
        let leave = progress(self.changed, 0, theme::motion("motion-out"));
        let old = self
            .leaving
            .clone()
            .filter(|_| leave < 1.)
            .map(|c| self.layer(&c, Some(leave), window, cx));
        let new = self.layer(&shown, None, window, cx);

        let (border, live, label) = match &shown {
            Center::Rest => (color("line-strong"), false, "Search or ask Hubio".into()),
            Center::Open => (color("line-strong"), true, "What is happening now".into()),
            Center::Entry(e) => {
                let border = match (e.is_question(), e.tone.as_str()) {
                    (true, _) => color("warn-line"),
                    (_, "ok") => color("ok-line"),
                    (_, "danger") => color("danger-line"),
                    (_, "accent") => color("accent-line"),
                    _ => color("line-strong"),
                };
                (border, true, e.text())
            }
        };
        let open = matches!(shown, Center::Open);

        div()
            .size_full()
            .font_family(theme::FONT)
            .text_size(px(13.))
            .text_color(color("text"))
            .child(
                div()
                    .id("pulse")
                    .role(Role::Status)
                    .aria_label(label)
                    .absolute()
                    .top(px(TOP))
                    .left(px(left))
                    .w(px(width))
                    .h(px(height))
                    .rounded(px(if open { 20. } else { 15. }))
                    .border_1()
                    .border_color(border)
                    .bg(color(if live { "menu" } else { "panel" }))
                    .when(live, |pill| {
                        pill.shadow(if open {
                            theme::shadow(24., 60., 0.6)
                        } else {
                            theme::shadow(6., 20., 0.35)
                        })
                    })
                    .overflow_hidden()
                    .cursor_pointer()
                    .on_mouse_move(cx.listener(|this, e, _, cx| this.on_move(e, cx)))
                    .on_hover(cx.listener(|this, hovered, _, cx| this.on_hover(*hovered, cx)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open = !this.open;
                        this.by_hover = false;
                        cx.notify();
                    }))
                    .children(old)
                    .child(new),
            )
    }
}
