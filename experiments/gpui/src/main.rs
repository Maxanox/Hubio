//! Pieces of Hubio drawn with GPUI: see README.md.

mod core;
mod icons;
mod lock;
mod pulse;
mod rows;
mod switcher;
mod theme;

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let piece = args.first().cloned().unwrap_or_default();
    if !["pulse", "lock", "switcher", "rows"].contains(&piece.as_str()) {
        eprintln!("hubio-gpui-lab pulse | lock | switcher | rows [--scroll]");
        std::process::exit(2);
    }
    gpui_platform::application().run(move |cx| {
        if let Err(err) = theme::load_fonts(cx) {
            eprintln!("fonts: {err:#}");
        }
        match piece.as_str() {
            "pulse" => pulse::open(cx),
            "lock" => lock::open(cx),
            "switcher" => switcher::open(cx),
            _ => rows::open(cx, args.iter().any(|a| a == "--scroll")),
        }
    });
}
