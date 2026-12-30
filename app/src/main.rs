//! Start-up: reads the command line and opens the window, or does the one job it was asked for.
#![windows_subsystem = "windows"]

mod bench;
mod crash;
mod engine;
mod export;
mod icons;
#[cfg(feature = "installer")]
mod install;
mod journal;
mod map;
mod net;
mod networks;
mod problems;
mod route;
mod saved;
mod speedtest;
mod ssh;
mod store;
mod tags;
mod ui;
mod update;
mod win;

use eframe::egui::{ViewportBuilder, WindowLevel};
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn main() -> eframe::Result {
    win::safe_libraries();
    crash::install();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };

    // Scan and save without a window, e.g. netscan /scomma devices.csv
    for (flag, kind) in [
        ("/stext", "txt"),
        ("/scomma", "csv"),
        ("/stab", "tsv"),
        ("/shtml", "html"),
        ("/sxml", "xml"),
        ("/sjson", "json"),
    ] {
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
    #[cfg(feature = "installer")]
    {
        let name = std::env::current_exe()
            .ok()
            .and_then(|e| Some(e.file_stem()?.to_string_lossy().into_owned()))
            .unwrap_or_default();
        let wish = if shot.is_some() {
            open.as_deref().and_then(|o| match o {
                "setup" => Some(install::Wish::Install),
                "uninstall" => Some(install::Wish::Uninstall),
                _ => None,
            })
        } else {
            install::wish(&name, &args)
        };
        match wish {
            Some(quiet @ (install::Wish::QuietInstall(_) | install::Wish::QuietUninstall)) => {
                std::process::exit(!install::quietly(quiet) as i32)
            }
            Some(wish) => return setup_window(wish == install::Wish::Uninstall, shot),
            None => {}
        }
    }
    // Made-up devices, for pictures and for the CPU and memory probe: no network scan, nothing saved.
    let demo = args.iter().any(|a| a == "--demo");
    let at_startup = args.iter().any(|a| a == win::STARTUP_FLAG);
    // One window per user: a second start brings the first forward instead. Pictures and the
    // demo are exempt so they can run beside a real one.
    if !demo && shot.is_none() && win::another_is_running(!at_startup) {
        return Ok(());
    }
    let theme = if args.iter().any(|a| a == "--dark") {
        store::Theme::Dark
    } else {
        store::Theme::Light
    };
    let compact = args.iter().any(|a| a == "--compact");
    let config = if demo {
        store::Config {
            theme,
            compact,
            ..Default::default()
        }
    } else {
        store::load_config()
    };
    let mut viewport = ViewportBuilder::default()
        .with_title("NetScan")
        .with_decorations(false)
        .with_transparent(true)
        .with_inner_size(config.window.map(|v| v * f32::from(config.size) / 100.0))
        .with_min_inner_size(ui::LEAST)
        .with_icon(win::icon_data());
    if shot.is_some() {
        viewport = viewport.with_active(false);
        if cfg!(windows) {
            viewport = viewport.with_window_level(WindowLevel::AlwaysOnBottom);
        }
    }
    let options = eframe::NativeOptions {
        viewport,
        persist_window: false,
        ..Default::default()
    };
    // The scan starts before the window does: the list is filling by the time it opens.
    let shared = if demo {
        engine::start_demo_with(config)
    } else {
        engine::start(config, shot.is_none(), true)
    };
    let keep = shared.clone();
    let result = eframe::run_native(
        "NetScan",
        options,
        Box::new(move |cc| {
            let app = ui::App::new(cc, shared, shot, open, typed, at_startup);
            Ok(Box::new(app))
        }),
    );
    win::tray_remove();
    keep.save();
    update::apply_on_exit();
    // Don't wait for probes that are still listening for an answer.
    std::process::exit(result.is_err() as i32);
}

#[cfg(feature = "installer")]
fn setup_window(remove: bool, shot: Option<PathBuf>) -> eframe::Result {
    let mut viewport = ViewportBuilder::default()
        .with_title("NetScan Setup")
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(false)
        .with_inner_size(ui::setup::SIZE)
        .with_icon(win::icon_data());
    if shot.is_some() {
        viewport = viewport
            .with_active(false)
            .with_window_level(WindowLevel::AlwaysOnBottom);
    }
    let options = eframe::NativeOptions {
        viewport,
        persist_window: false,
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "NetScan Setup",
        options,
        Box::new(move |cc| Ok(Box::new(ui::setup::Setup::new(cc, remove, shot)))),
    )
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
