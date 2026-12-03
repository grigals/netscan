//! The settings page. Changes apply at once; text fields when they are left.

use super::widgets::*;
use super::*;
use crate::store::{Glass, Theme};

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    General,
    Scanning,
    Notifications,
    Watch,
    Commands,
    List,
    About,
}

/// Page, icon, name, what it is for, and whether it is still hardly tested.
const PAGES: [(Page, char, &str, &str, bool); 7] = [
    (Page::General, ic::SETTINGS, "General", "Tray icon and updates", false),
    (Page::Scanning, ic::NETWORK, "Scanning", "Which network, and how often", false),
    (Page::Notifications, ic::BELL, "Notifications", "Sounds and tray messages", true),
    (Page::Watch, ic::STAR, "Watch list", "The devices you care about", true),
    (Page::Commands, ic::COMMAND, "Commands", "Run something when a device comes or goes", true),
    (Page::List, ic::BRUSH, "Appearance", "Glass, colours and the list", false),
    (Page::About, ic::INFO, "About", "Version and licences", false),
];

pub struct Settings {
    page: Page,
    adapters: Vec<Adapter>,
    from: String,
    to: String,
    range_problem: String,
    command_new: String,
    command_gone: String,
    watch: String,
}

impl App {
    pub(super) fn open_settings(&mut self, page: Page) {
        let mut set = Settings {
            page,
            adapters: if self.s.demo { Vec::new() } else { net::adapters() },
            from: self.cfg.range_from.clone(),
            to: self.cfg.range_to.clone(),
            range_problem: String::new(),
            command_new: self.cfg.command_new.clone(),
            command_gone: self.cfg.command_gone.clone(),
            watch: String::new(),
        };
        if set.from.trim().is_empty() || set.to.trim().is_empty() {
            let (lo, hi) = self.s.state().range;
            if lo <= hi {
                (set.from, set.to) = (net::ip_str(lo), net::ip_str(hi));
            }
        }
        self.settings = Some(set);
    }

    /// After the settings changed elsewhere.
    pub(super) fn reopen_settings(&mut self) {
        if let Some(page) = self.settings.take().map(|s| s.page) {
            self.open_settings(page);
        }
    }

    /// Leaving the page also takes over text that is still being typed.
    pub(super) fn close_settings(&mut self) {
        if let Some(mut set) = self.settings.take() {
            let dirty = self.take_commands(&set) | self.take_range(&mut set);
            if dirty {
                self.apply();
            }
        }
    }

    fn apply(&mut self) {
        self.push();
        self.s.order(Order::Changed);
    }

    fn take_commands(&mut self, set: &Settings) -> bool {
        let new = set.command_new != self.cfg.command_new || set.command_gone != self.cfg.command_gone;
        self.cfg.command_new = set.command_new.clone();
        self.cfg.command_gone = set.command_gone.clone();
        new
    }

    /// Takes the typed range only when it can be scanned.
    fn take_range(&mut self, set: &mut Settings) -> bool {
        if !self.cfg.custom_range {
            set.range_problem.clear();
            return false;
        }
        let try_out = Config { range_from: set.from.clone(), range_to: set.to.clone(), ..self.cfg.clone() };
        set.range_problem = crate::engine::plan(&try_out).2;
        if !set.range_problem.is_empty() || (set.from == self.cfg.range_from && set.to == self.cfg.range_to) {
            return false;
        }
        self.cfg.range_from = set.from.clone();
        self.cfg.range_to = set.to.clone();
        true
    }

    pub(super) fn settings_page(&mut self, ui: &mut Ui, side: Rect, main: Rect, cmds: &mut Vec<Cmd>) {
        let Some(mut set) = self.settings.take() else { return };
        let (mut back, mut dirty) = (false, false);
        let was = set.page;
        ui.scope_builder(egui::UiBuilder::new().max_rect(side), |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            if side_head(ui, "Settings") {
                cmds.push(Cmd::Side);
            }
            back = nav(ui, ic::BACK, "Back to devices", Tail::Nothing, false, None);
            ui.add_space(8.0);
            for (page, glyph, name, _, beta) in PAGES {
                if nav(ui, glyph, name, if beta { Tail::Beta } else { Tail::Nothing }, set.page == page, None) {
                    set.page = page;
                }
            }
        });
        panel(ui.painter(), main);
        ui.scope_builder(egui::UiBuilder::new().max_rect(main.shrink2(vec2(24.0, 2.0))), |ui| {
            ScrollArea::vertical().id_salt(set.page as usize).auto_shrink(false).show(ui, |ui| {
                ui.set_width(ui.available_width().min(860.0));
                ui.add_space(18.0);
                let (_, _, name, about, beta) = PAGES[set.page as usize];
                if beta {
                    heading_beta(ui, name, 22.0);
                } else {
                    heading(ui, name, 22.0);
                }
                muted(ui, about);
                ui.add_space(8.0);
                dirty |= match set.page {
                    Page::General => self.general(ui, cmds),
                    Page::Scanning => self.scanning(ui, &mut set),
                    Page::Notifications => self.notifications(ui, &mut set),
                    Page::Watch => self.watch_list(ui, &mut set),
                    Page::Commands => self.commands(ui, &mut set),
                    Page::List => self.list_look(ui, cmds),
                    Page::About => about_page(ui),
                };
                ui.add_space(20.0);
            });
        });
        if was != set.page {
            dirty |= self.take_commands(&set) | self.take_range(&mut set);
        }
        if dirty {
            self.apply();
        }
        self.settings = Some(set);
        if back {
            self.close_settings();
        }
    }

    fn general(&mut self, ui: &mut Ui, cmds: &mut Vec<Cmd>) -> bool {
        let mut d = false;
        group(ui, |ui| {
            d |= switch_row(ui, "Icon in the tray", "Minimizing then hides the window there", &mut self.cfg.tray);
        });
        section_beta(ui, "Updates");
        group(ui, |ui| {
            d |= switch_row(ui, "Look for updates", "Once a day; nothing is downloaded until you ask", &mut self.cfg.auto_update);
            let text = match update::status() {
                Status::Idle => "Not checked yet".to_owned(),
                Status::Checking => "Checking...".to_owned(),
                Status::Downloading(v) => format!("Downloading {v}..."),
                Status::Ready(v, _) => format!("{v} is ready; installed when you close NetScan"),
                Status::UpToDate => "You have the newest version".to_owned(),
                Status::Available(v) => format!("{v} is available"),
                Status::Failed(e) => format!("The check failed: {e}"),
            };
            row(ui, "Check for updates", &text, |ui| {
                if matches!(update::status(), Status::Ready(..)) {
                    if ui.button("Restart to update").clicked() {
                        cmds.push(Cmd::InstallUpdate);
                    }
                } else if matches!(update::status(), Status::Available(_)) {
                    let text = if update::installed() { "Download" } else { "Open the download page" };
                    if ui.button(text).clicked() {
                        cmds.push(Cmd::DownloadUpdate);
                    }
                } else if ui.button("Check now").clicked() {
                    cmds.push(Cmd::CheckUpdate);
                }
            });
        });
        d
    }

    fn scanning(&mut self, ui: &mut Ui, set: &mut Settings) -> bool {
        let mut d = false;
        group(ui, |ui| {
            let label = |a: &Adapter| format!("{}  -  {}/{}", a.name, net::ip_str(a.ip), a.prefix);
            row(ui, "Network adapter", "Automatic picks the one with internet access", |ui| {
                let current = set.adapters.iter().find(|a| a.id == self.cfg.adapter).map_or("Automatic".to_owned(), label);
                egui::ComboBox::from_id_salt("adapter").width(250.0).selected_text(current).show_ui(ui, |ui| {
                    d |= ui.selectable_value(&mut self.cfg.adapter, String::new(), "Automatic").changed();
                    for a in &set.adapters {
                        d |= ui.selectable_value(&mut self.cfg.adapter, a.id.clone(), label(a)).changed();
                    }
                });
            });
            row(ui, "Addresses", "", |ui| {
                d |= segmented(ui, &mut self.cfg.custom_range, &[(false, "Whole network"), (true, "A range")]);
            });
            if d {
                self.take_range(set);
            }
            if self.cfg.custom_range {
                row(ui, "Range", "Must lie inside your network", |ui| {
                    let b = ui.add(TextEdit::singleline(&mut set.to).desired_width(110.0).hint_text("last address"));
                    ui.label("to");
                    let a = ui.add(TextEdit::singleline(&mut set.from).desired_width(110.0).hint_text("first address"));
                    if a.lost_focus() || b.lost_focus() {
                        d |= self.take_range(set);
                    }
                });
                if !set.range_problem.is_empty() {
                    ui.colored_label(pal::red(), &set.range_problem);
                }
            }
        });
        section(ui, "When");
        group(ui, |ui| {
            d |= switch_row(ui, "Scan when NetScan starts", "", &mut self.cfg.scan_on_start);
            d |= switch_row(ui, "Keep scanning in the background", "Needed for notifications and history", &mut self.cfg.background);
            if self.cfg.background {
                row(ui, "Time between scans", "Drag or type; 5 seconds to a day", |ui| {
                    let r = ui.add(egui::DragValue::new(&mut self.cfg.interval_secs).range(5..=86_400).suffix(" s"));
                    d |= r.drag_stopped() || r.lost_focus();
                    d |= segmented(ui, &mut self.cfg.interval_secs, &[(30, "30 s"), (60, "1 min"), (300, "5 min")]);
                });
            }
        });
        d
    }

    fn notifications(&mut self, ui: &mut Ui, set: &mut Settings) -> bool {
        let mut d = false;
        section(ui, "A device is new or comes back");
        group(ui, |ui| {
            d |= switch_row(ui, "Tray message", "", &mut self.cfg.balloon_new);
            d |= switch_row(ui, "Sound", "", &mut self.cfg.beep_new);
        });
        section(ui, "A device disconnects");
        group(ui, |ui| {
            d |= switch_row(ui, "Tray message", "", &mut self.cfg.balloon_gone);
            d |= switch_row(ui, "Sound", "", &mut self.cfg.beep_gone);
        });
        section(ui, "Which devices");
        group(ui, |ui| {
            d |= switch_row(ui, "Only devices on the watch list", "When one disconnects or comes back", &mut self.cfg.watch_only);
            d |= switch_row(
                ui,
                "Only devices never seen before",
                "When one joins; not when a known device comes back",
                &mut self.cfg.new_only,
            );
            row(ui, "Watch list", &format!("{} address(es)", self.cfg.watch.len()), |ui| {
                if ui.button("Edit").clicked() {
                    set.page = Page::Watch;
                }
            });
        });
        ui.add_space(6.0);
        muted(ui, "With both off, every device is announced. With both on, watched devices and new ones are.");
        let c = &self.cfg;
        if !c.background && c.alerts_on() {
            ui.colored_label(pal::dark_amber(), "Background scanning is off, so changes are only noticed when you scan.");
        }
        if c.new_only && !c.beep_new && !c.balloon_new {
            ui.colored_label(pal::dark_amber(), "New devices are only announced with a tray message or sound for new devices on.");
        }
        if c.watch_only && !c.new_only && c.watch.is_empty() {
            ui.colored_label(pal::dark_amber(), "The watch list is empty, so nothing will be announced.");
        }
        d
    }

    fn watch_list(&mut self, ui: &mut Ui, set: &mut Settings) -> bool {
        let mut d = false;
        let mut remove = None;
        muted(ui, "1.  Click the star next to a device in the list. Devices you watch have their own filter there.");
        muted(ui, "2.  Switch alerts on here. NetScan then tells you when one of them disconnects or comes back.");
        ui.add_space(8.0);
        group(ui, |ui| {
            let covered = self.cfg.watch_only || !self.cfg.new_only;
            let mut on = covered && self.cfg.balloon_new && self.cfg.balloon_gone;
            if switch_row(ui, "Alert me about watched devices", "A tray message when one disconnects or comes back", &mut on) {
                if on {
                    (self.cfg.balloon_new, self.cfg.balloon_gone) = (true, true);
                    self.cfg.watch_only = true;
                    self.cfg.background = true;
                } else if self.cfg.new_only {
                    self.cfg.watch_only = false; // new devices are still announced
                } else {
                    (self.cfg.balloon_new, self.cfg.balloon_gone) = (false, false);
                }
                d = true;
            }
            row(ui, "Sounds and other choices", "", |ui| {
                if ui.button("Notifications").clicked() {
                    set.page = Page::Notifications;
                }
            });
        });
        section(ui, "Add by address");
        group(ui, |ui| {
            row(ui, "IP or MAC address", "Also for something that is not in the list yet", |ui| {
                let entry = store::watch_entry(&set.watch);
                let add = ui.add_enabled(entry.is_some(), Button::new("Add")).clicked();
                let r = ui.add(TextEdit::singleline(&mut set.watch).desired_width(170.0).hint_text("192.168.1.20"));
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if let (true, Some(a)) = (add || enter, store::watch_entry(&set.watch)) {
                    if !self.cfg.watch.contains(&a) {
                        self.cfg.watch.push(a);
                        d = true;
                    }
                    set.watch.clear();
                }
            });
        });
        section(ui, "Watched");
        let devices = self.s.state().devices.clone();
        group(ui, |ui| {
            if self.cfg.watch.is_empty() {
                row(ui, "Nothing yet", "", |_| {});
            }
            for (i, a) in self.cfg.watch.iter().enumerate() {
                // Several may have had this address: the one that is here counts.
                let hits = || devices.iter().filter(|d| store::watches(std::slice::from_ref(a), d));
                let found = hits().find(|d| d.active).or_else(|| hits().next());
                let (who, state) = match found {
                    Some(d) => (device::name_of(d), if d.active { "online" } else { "offline" }),
                    None => (a.clone(), "never seen"),
                };
                row(ui, &who, &format!("{a}  \u{00b7}  {state}"), |ui| {
                    if ui.button("Remove").clicked() {
                        remove = Some(i);
                    }
                });
            }
        });
        if let Some(i) = remove {
            self.cfg.watch.remove(i);
            d = true;
        }
        d
    }

    fn commands(&mut self, ui: &mut Ui, set: &mut Settings) -> bool {
        let mut left = false;
        group(ui, |ui| {
            row(ui, "A new device appears", "", |ui| {
                left |= ui.add(TextEdit::singleline(&mut set.command_new).desired_width(330.0).hint_text("nothing")).lost_focus();
            });
            row(ui, "A device disconnects", "", |ui| {
                left |= ui.add(TextEdit::singleline(&mut set.command_gone).desired_width(330.0).hint_text("nothing")).lost_focus();
            });
        });
        ui.add_space(6.0);
        muted(ui, "%ip% and %mac% are replaced with the device's addresses. Commands run for every device, watched or not.");
        left && self.take_commands(set)
    }

    fn list_look(&mut self, ui: &mut Ui, cmds: &mut Vec<Cmd>) -> bool {
        let mut d = false;
        group(ui, |ui| {
            row(ui, "Theme", "", |ui| {
                let themes = [(Theme::System, "Like Windows"), (Theme::Dark, "Dark"), (Theme::Light, "Light")];
                d |= segmented(ui, &mut self.cfg.theme, &themes);
            });
            let hint = if self.cfg.glass != Glass::Off && !pal::is_glass() && self.shot.is_none() {
                "Not available here: needs Windows 11 22H2 or newer"
            } else {
                "Acrylic blurs what is behind, Mica takes the wallpaper's colours"
            };
            row(ui, "Glass", hint, |ui| {
                let kinds = [(Glass::Acrylic, "Acrylic"), (Glass::Mica, "Mica"), (Glass::Deep, "Deep Mica"), (Glass::Off, "Off")];
                d |= segmented(ui, &mut self.cfg.glass, &kinds);
            });
            if self.cfg.glass != Glass::Off {
                row(ui, "Tint", "0 is the clearest glass, 100 nearly solid", |ui| {
                    let r = ui.add(egui::Slider::new(&mut self.cfg.tint, 0..=100).suffix(" %"));
                    self.repaint_look |= r.changed();
                    d |= r.drag_stopped() || r.lost_focus();
                });
            }
            row(ui, "Accent colour", "", |ui| {
                for (colour, name) in pal::ACCENTS.iter().rev() {
                    if swatch(ui, colour, name, self.cfg.accent.eq_ignore_ascii_case(colour)) {
                        self.cfg.accent = (*colour).to_owned();
                        d = true;
                    }
                }
            });
        });
        section(ui, "List");
        group(ui, |ui| {
            row(ui, "Text size", "Also Ctrl+Plus, Ctrl+Minus and Ctrl+0, or Ctrl and the mouse wheel over the list", |ui| {
                let r = ui.add(egui::Slider::new(&mut self.cfg.text_size, store::TEXT_SIZES).step_by(0.5).suffix(" px"));
                d |= r.drag_stopped() || r.lost_focus() || (r.changed() && !r.dragged());
            });
            d |= switch_row(ui, "Compact list", "Low rows, so more devices fit on the screen (Ctrl+L)", &mut self.cfg.compact);
            d |= switch_row(ui, "Grid lines", "", &mut self.cfg.grid_lines);
            d |= switch_row(ui, "Striped rows", "", &mut self.cfg.shade_rows);
            d |= switch_row(ui, "Only active devices", "Hides everything that is red", &mut self.cfg.only_active);
        });
        section_beta(ui, "Mini monitor");
        group(ui, |ui| {
            let mut on = self.cfg.mini;
            if switch_row(ui, "Show the mini monitor", "A small window with the live ping of watched devices (Ctrl+M)", &mut on) {
                cmds.push(Cmd::Mini);
            }
        });
        section(ui, "Columns");
        group(ui, |ui| {
            let shown = self.cfg.columns.iter().filter(|c| c.shown).count();
            row(ui, "Columns and their order", &format!("{shown} of {} shown", self.cfg.columns.len()), |ui| {
                if ui.button("Choose").clicked() {
                    cmds.push(Cmd::Columns);
                }
            });
        });
        d
    }
}

fn about_page(ui: &mut Ui) -> bool {
    group(ui, |ui| {
        row(ui, "NetScan", &format!("Version {}", env!("CARGO_PKG_VERSION")), |_| {});
        row(ui, "Licence", "MIT", |_| {});
        row(ui, "Maker names", "From the public IEEE list", |_| {});
        let crashes = crate::crash::folder().filter(|f| !crate::crash::reports(f).is_empty());
        if let Some(folder) = crashes {
            row(ui, "Crash reports", "They stay on this computer", |ui| {
                if ui.button("Open folder").clicked() {
                    win::open(&folder.to_string_lossy());
                }
            });
        }
        let file = std::env::current_exe().ok().map(|e| e.with_file_name("THIRD-PARTY-NOTICES.txt")).filter(|f| f.exists());
        if let Some(file) = file {
            row(ui, "Third-party notices", "", |ui| {
                if ui.button("Open").clicked() {
                    win::open(&file.to_string_lossy());
                }
            });
        }
    });
    false
}

/// Settings that belong together.
fn group(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        add(ui);
    });
}
