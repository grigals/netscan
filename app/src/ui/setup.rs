//! The setup window: install, update and remove.

use super::widgets::*;
use super::*;
use crate::install::{self, Options, Places};
use std::sync::{Mutex, PoisonError};

pub const SIZE: [f32; 2] = [520.0, 440.0];
const SIDE: f32 = 40.0;

enum Stage {
    Ask,
    Working,
    Done(Option<PathBuf>),
    Failed(String),
}

pub struct Setup {
    places: Option<Places>,
    remove: bool,
    update: bool,
    options: Options,
    with_data: bool,
    stage: Arc<Mutex<Stage>>,
    system: Option<egui::Theme>,
    /// For a picture: its file, and the frames drawn so far.
    shot: Option<(PathBuf, u32)>,
}

impl Setup {
    pub fn new(cc: &eframe::CreationContext<'_>, remove: bool, shot: Option<PathBuf>) -> Self {
        look(&cc.egui_ctx);
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(RawWindowHandle::Win32(h)) = cc.window_handle().map(|h| h.as_raw()) {
            win::set_main_window(h.hwnd.get());
        }
        use_look(&cc.egui_ctx, &Config::default(), shot.is_some());
        let places = Places::usual().filter(|_| shot.is_none());
        let update = !remove && places.as_ref().is_some_and(Places::installed);
        let fresh = Options {
            desktop: true,
            launch: true,
        };
        Setup {
            options: places
                .as_ref()
                .filter(|_| update)
                .map_or(fresh, Places::kept_options),
            places,
            remove,
            update,
            with_data: false,
            stage: Arc::new(Mutex::new(Stage::Ask)),
            system: cc.egui_ctx.system_theme(),
            shot: shot.map(|file| (file, 0)),
        }
    }

    fn head(&self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(56.0), Sense::hover());
            logo(ui.painter(), r);
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add_space(4.0);
                let text = match (self.remove, self.update) {
                    (true, _) => "Remove NetScan",
                    (_, true) => "Update NetScan",
                    _ => "Install NetScan",
                };
                heading(ui, text, HEADING);
                muted(ui, &format!("Version {}", env!("CARGO_PKG_VERSION")));
            });
        });
        ui.add_space(14.0);
    }

    fn questions(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 8.0;
        if self.remove {
            group(ui, |ui| {
                toggle_row(
                    ui,
                    "Delete my settings and devices too",
                    "Off: they are kept for next time",
                    &mut self.with_data,
                );
            });
            return;
        }
        group(ui, |ui| {
            if !self.update {
                toggle_row(ui, "Shortcut on the desktop", "", &mut self.options.desktop);
            }
            toggle_row(ui, "Open NetScan when done", "", &mut self.options.launch);
        });
        muted(ui, "Installs for you only; no administrator needed.");
        if self.update {
            muted(ui, "Your settings and devices stay.");
        }
    }

    fn body(&mut self, ui: &mut Ui) {
        self.head(ui);
        let shared = self.stage.clone();
        let stage = shared.lock().unwrap_or_else(PoisonError::into_inner);
        match &*stage {
            Stage::Ask => self.questions(ui),
            Stage::Working => {
                ui.add_space(50.0);
                ui.vertical_centered(|ui| {
                    ui.add(egui::Spinner::new().size(34.0).color(pal::accent()));
                    ui.add_space(8.0);
                    ui.label(if self.remove {
                        "Removing..."
                    } else {
                        "Installing..."
                    });
                });
            }
            Stage::Done(_) if self.remove => {
                message(ui, ic::ONLINE, pal::green(), "NetScan was removed", "")
            }
            Stage::Done(_) => message(
                ui,
                ic::ONLINE,
                pal::green(),
                "NetScan is ready",
                "You find it in the Start menu",
            ),
            Stage::Failed(e) => message(ui, ic::WARN, pal::dark_amber(), "That didn't work", e),
        }
    }

    /// The buttons at the bottom; true when the window should close.
    fn buttons(&mut self, ui: &mut Ui) -> bool {
        let shared = self.stage.clone();
        let stage = shared.lock().unwrap_or_else(PoisonError::into_inner);
        let enter = ui.input(|i| i.key_pressed(Key::Enter)) && ui.memory(|m| m.focused().is_none());
        match &*stage {
            Stage::Working => false,
            Stage::Done(exe) => {
                let done = button(ui, Some(ic::ONLINE), "Finish", Look::Primary).clicked() || enter;
                if done {
                    match (exe, &self.places) {
                        (Some(exe), _) if self.options.launch => install::launch(exe),
                        (None, Some(places)) => {
                            install::remove_program(places, &std::env::temp_dir())
                        }
                        _ => {}
                    }
                }
                done
            }
            Stage::Ask | Stage::Failed(_) => {
                let (glyph, text) = match (&*stage, self.remove, self.update) {
                    (Stage::Failed(_), ..) => (ic::SYNC, "Try again"),
                    (_, true, _) => (ic::DELETE, "Remove"),
                    (_, _, true) => (ic::SYNC, "Update"),
                    _ => (ic::DOWNLOAD, "Install"),
                };
                let start = button(ui, Some(glyph), text, Look::Primary).clicked() || enter;
                let cancel = ui
                    .add(Button::new("Cancel").min_size(vec2(88.0, 36.0)))
                    .clicked();
                drop(stage);
                if start {
                    self.start(ui.ctx());
                }
                cancel
            }
        }
    }

    /// Runs on its own thread, so the window stays alive.
    fn start(&self, ctx: &egui::Context) {
        let Some(places) = self.places.clone() else {
            return;
        };
        let (stage, ctx) = (self.stage.clone(), ctx.clone());
        let (options, remove, with_data) = (self.options, self.remove, self.with_data);
        *stage.lock().unwrap_or_else(PoisonError::into_inner) = Stage::Working;
        std::thread::spawn(move || {
            let result = if remove {
                install::uninstall(&places, with_data).map(|()| None)
            } else {
                let me = std::env::current_exe().map_err(|e| e.to_string());
                me.and_then(|me| install::install(&me, &places, options))
                    .map(Some)
            };
            *stage.lock().unwrap_or_else(PoisonError::into_inner) =
                result.map_or_else(Stage::Failed, Stage::Done);
            ctx.request_repaint();
        });
    }

    fn take_picture(&mut self, ctx: &egui::Context) {
        const SETTLED: u32 = 60;
        let Some((file, frames)) = &mut self.shot else {
            return;
        };
        *frames += 1;
        if *frames == SETTLED {
            let file = file.clone();
            ctx.request_screenshot(move |img| {
                std::process::exit(write_png(&file, &img).is_err() as i32)
            });
        }
        ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        ctx.request_repaint_after(Duration::from_millis(16));
    }
}

fn message(ui: &mut Ui, glyph: char, colour: Color32, title: &str, more: &str) {
    ui.add_space(24.0);
    ui.vertical_centered(|ui| {
        medal(ui, glyph, colour, 72.0);
        ui.add_space(6.0);
        heading(ui, title, SUBHEAD);
        if !more.is_empty() {
            muted(ui, more);
        }
    });
}

impl eframe::App for Setup {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let system = ctx.system_theme();
        if self.shot.is_some() {
            ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
            ctx.request_repaint_after(Duration::from_millis(16));
        } else if system != self.system {
            self.system = system;
            use_look(ctx, &Config::default(), false);
        }
        win::tidy_frame();
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let rect = ui.max_rect();
        backdrop(ui.painter(), rect, CORNER);
        let bar = Rect::from_min_size(rect.min, vec2(rect.width(), 44.0));
        if ui
            .interact(bar, ui.scope_id().with("titlebar"), Sense::DRAG)
            .drag_started()
        {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        let mut corner = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(
            pos2(rect.max.x - 40.0, rect.min.y + 6.0),
            Vec2::splat(34.0),
        )));
        let working = matches!(
            &*self.stage.lock().unwrap_or_else(PoisonError::into_inner),
            Stage::Working
        );
        let mut close = close_button(&mut corner) || ui.input(|i| i.key_pressed(Key::Escape));
        let inner = Rect::from_min_max(
            pos2(rect.min.x + SIDE, rect.min.y + 52.0),
            rect.max - vec2(SIDE, 80.0),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| self.body(ui));
        let foot = Rect::from_min_max(
            pos2(rect.min.x + SIDE, rect.max.y - 66.0),
            rect.max - vec2(SIDE, 26.0),
        );
        let layout = egui::Layout::right_to_left(Align::Center);
        ui.scope_builder(egui::UiBuilder::new().max_rect(foot).layout(layout), |ui| {
            close |= self.buttons(ui)
        });
        // Not in the middle of copying.
        if close && !working {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        self.take_picture(&ctx);
    }
}
