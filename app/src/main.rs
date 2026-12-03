#![windows_subsystem = "windows"]

mod bench;
mod crash;
mod engine;
mod export;
mod net;
mod store;
mod ui;
mod update;
mod win;

use eframe::egui::{self, ViewportBuilder, WindowLevel};
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn main() -> eframe::Result {
    win::safe_libraries();
    crash::install();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();

    // Scan and save without a window, e.g. netscan /scomma devices.csv
    for (flag, kind) in [("/stext", "txt"), ("/scomma", "csv"), ("/stab", "tsv"), ("/shtml", "html"), ("/sxml", "xml"), ("/sjson", "json")]
    {
        if let Some(file) = value(flag) {
            return save_and_quit(&file, kind);
        }
    }

    if args.iter().any(|a| a == "--bench") {
        bench::run(args.iter().any(|a| a == "scan"));
        return Ok(());
    }

    let shot = value("--screenshot").map(PathBuf::from);
    let open = value("--dialog").or_else(|| value("--open"));
    let typed = value("--type");
    // Made-up devices, only for pictures.
    let demo = shot.is_some() && args.iter().any(|a| a == "--demo");
    let theme = if args.iter().any(|a| a == "--dark") { store::Theme::Dark } else { store::Theme::Light };
    let compact = args.iter().any(|a| a == "--compact");
    let config = if demo { store::Config { theme, compact, ..Default::default() } } else { store::load_config() };
    let mut viewport = ViewportBuilder::default()
        .with_title("NetScan")
        .with_decorations(false)
        .with_transparent(true)
        .with_inner_size(config.window)
        .with_min_inner_size([760.0, 420.0])
        .with_icon(egui::IconData { rgba: win::icon_rgba(64), width: 64, height: 64 });
    if shot.is_some() {
        viewport = viewport.with_active(false);
        if cfg!(windows) {
            viewport = viewport.with_window_level(WindowLevel::AlwaysOnBottom);
        }
    }
    let options = eframe::NativeOptions { viewport, persist_window: false, ..Default::default() };
    // The scan starts before the window does: the list is filling by the time it opens.
    let shared = if demo { engine::start_demo_with(config) } else { engine::start(config, shot.is_none(), true) };
    let keep = shared.clone();
    let result = eframe::run_native("NetScan", options, Box::new(move |cc| Ok(Box::new(ui::App::new(cc, shared, shot, open, typed)))));
    win::tray_remove();
    keep.save();
    update::apply_on_exit();
    // Don't wait for probes that are still listening for an answer.
    std::process::exit(result.is_err() as i32);
}

fn save_and_quit(file: &str, kind: &str) -> eframe::Result {
    let s = engine::start(store::load_config(), false, false);
    engine::scan(&s);
    let patience = Instant::now() + Duration::from_secs(8);
    while s.state().naming > 0 && Instant::now() < patience {
        std::thread::sleep(Duration::from_millis(50));
    }
    let cfg = s.config().clone();
    let list = ui::visible(&s.state(), &cfg);
    let ok = std::fs::write(file, export::render(kind, &list, &store::Col::ALL)).is_ok();
    std::process::exit(!ok as i32);
}
