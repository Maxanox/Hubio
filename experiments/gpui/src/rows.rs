//! A very long list (100,000 lines of the audit log), to compare with the
//! same page in Servo (`compare/rows`). `--scroll` scrolls it by itself.

use gpui::{
    App, Bounds, Context, FontWeight, SharedString, UniformListScrollHandle, Window, WindowBounds,
    WindowOptions, div, point, prelude::*, px, size, uniform_list,
};

use crate::theme::{self, color};

const COUNT: usize = 100_000;

struct Rows {
    list: UniformListScrollHandle,
    scroll: bool,
    at: f32,
}

pub fn open(cx: &mut App, scroll: bool) {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.), px(0.)),
            size(px(1280.), px(800.)),
        ))),
        app_id: Some("org.hubio.rows".into()),
        ..Default::default()
    };
    cx.open_window(options, move |_, cx| {
        cx.new(|_| Rows {
            list: UniformListScrollHandle::new(),
            scroll,
            at: 0.,
        })
    })
    .detach_and_log_err(cx);
}

/// The line `i`, the same as in `compare/rows/index.html`.
fn line(i: usize) -> (String, &'static str, String) {
    const WHAT: [&str; 5] = ["fs_read", "fs_move", "web_read", "hub_note", "shell_exec"];
    let time = format!("{:02}:{:02}:{:02}", i / 3600 % 24, i / 60 % 60, i % 60);
    (
        time,
        WHAT[i % 5],
        format!("Thread {} · ~/Documents/file-{i}.pdf", i % 97),
    )
}

impl Render for Rows {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        if self.scroll {
            self.at = (self.at + 40.) % (COUNT as f32 * 32. - 800.);
            let handle = self.list.0.borrow().base_handle.clone();
            handle.set_offset(point(px(0.), px(-self.at)));
            window.request_animation_frame();
        }
        div()
            .size_full()
            .bg(color("bg"))
            .font_family(theme::FONT)
            .text_size(px(13.))
            .text_color(color("text"))
            .child(
                uniform_list("rows", COUNT, |range, _, _| {
                    range
                        .map(|i| {
                            let (time, what, detail) = line(i);
                            div()
                                .w_full()
                                .h(px(32.))
                                .px(px(20.))
                                .flex()
                                .items_center()
                                .gap(px(16.))
                                .border_b_1()
                                .border_color(color("line"))
                                .child(div().w(px(70.)).text_color(color("text-3")).child(time))
                                .child(div().w(px(90.)).font_weight(FontWeight::MEDIUM).child(what))
                                .child(
                                    div()
                                        .text_color(color("text-2"))
                                        .child(SharedString::from(detail)),
                                )
                        })
                        .collect()
                })
                .track_scroll(&self.list)
                .size_full(),
            )
    }
}
