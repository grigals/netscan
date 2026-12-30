//! The settings page. Changes apply at once; text fields when they are left.

use super::widgets::*;
use super::*;
use crate::engine;
use crate::journal;
use crate::networks::Finder;
use crate::saved::Saved;
use crate::speedtest;
use crate::store::{Glass, NetworkSetup, Theme};
use crate::tags;

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    General,
    Appearance,
    List,
    Scanning,
    Notifications,
    Watch,
    Tags,
    Commands,
    Log,
    Map,
    Keys,
    Files,
    Updates,
    About,
}

/// Page, icon, name, what it is for, and whether it is still hardly tested. The order is the
/// one all grigals apps share: General, Appearance, the app's own pages, Shortcuts, Backup and
/// files, Updates, About.
const PAGES: [(Page, char, &str, &str, bool); 14] = [
    (
        Page::General,
        ic::SETTINGS,
        "General",
        "Starting, and the tray icon",
        false,
    ),
    (
        Page::Appearance,
        ic::BRUSH,
        "Appearance",
        "Theme, colours, glass and text size",
        false,
    ),
    (
        Page::List,
        ic::COMPACT,
        "List",
        "Rows, columns and the mini monitor",
        false,
    ),
    (
        Page::Scanning,
        ic::NETWORK,
        "Scanning",
        "Which network, and how often",
        false,
    ),
    (
        Page::Notifications,
        ic::BELL,
        "Notifications",
        "Sounds and tray messages",
        false,
    ),
    (
        Page::Watch,
        ic::STAR,
        "Monitored devices",
        "The devices you care about",
        false,
    ),
    (
        Page::Tags,
        ic::TAG,
        "Tags",
        "Your own labels for devices",
        false,
    ),
    (
        Page::Commands,
        ic::COMMAND,
        "Commands",
        "Run something when a device comes or goes",
        true,
    ),
    (
        Page::Log,
        ic::LOG,
        "Activity log",
        "A file of devices coming, going and moving",
        false,
    ),
    (
        Page::Map,
        ic::SYNC,
        crate::map::NAME,
        "The map of the network, its cards and live ping",
        true,
    ),
    (
        Page::Keys,
        ic::KEYBOARD,
        "Shortcuts",
        "Keys for everything",
        false,
    ),
    (
        Page::Files,
        ic::FOLDER,
        "Backup and files",
        "Where settings are kept, and starting over",
        false,
    ),
    (
        Page::Updates,
        ic::SYNC,
        "Updates",
        "New versions from GitHub",
        false,
    ),
    (
        Page::About,
        ic::INFO,
        "About",
        "Version and licences",
        false,
    ),
];

/// The settings that can be looked for. The keys of the Shortcuts page come from `KEYS`.
const TITLES: [(Page, &[&str]); 14] = [
    (
        Page::General,
        &["Start with Windows", "Close to tray", "Start in the tray"],
    ),
    (
        Page::Appearance,
        &[
            "Theme",
            "Accent colour",
            "Size",
            "Glass",
            "See-through",
            "Text size",
        ],
    ),
    (
        Page::List,
        &[
            "Compact list",
            "Striped rows",
            "Grid lines",
            "Only active devices",
            "Icons only in the side list",
            "Status bar",
            "Show the mini monitor",
            "Columns and their order",
        ],
    ),
    (
        Page::Scanning,
        &[
            "Network adapter",
            "Addresses",
            "Look for other networks",
            "Found networks",
            "Scan when NetScan starts",
            "Keep scanning in the background",
            "Time between scans",
            "Known networks",
        ],
    ),
    (
        Page::Notifications,
        &[
            "Tray message",
            "Sound",
            "Only monitored devices",
            "Only devices never seen before",
        ],
    ),
    (
        Page::Watch,
        &["Alert me about monitored devices", "IP or MAC address"],
    ),
    (Page::Tags, &["Add a tag"]),
    (
        Page::Commands,
        &["A new device appears", "A device disconnects"],
    ),
    (
        Page::Log,
        &[
            "Log activity",
            "All devices",
            "Monitored devices",
            "New devices",
            "Devices tagged",
            "Never log devices tagged",
            "Keep entries",
            "Stop logging at",
            "Test internet speed",
            "Test every",
            "Last speed test",
            "Log files",
            "Clear the log",
        ],
    ),
    (
        Page::Map,
        &[
            "Colour cards by VLAN",
            "Show devices that are away",
            "Show tags on cards",
            "Ask every",
            "Down after",
        ],
    ),
    (Page::Keys, &[]),
    (
        Page::Files,
        &["Settings file", "Data folder", "Reset all settings"],
    ),
    (
        Page::Updates,
        &[
            "Check automatically",
            "Include test versions",
            "Install another version",
        ],
    ),
    (
        Page::About,
        &[
            "Source and releases",
            "Licence",
            "Third-party licences",
            "Report a problem",
            "Details for a report",
            "Crash reports",
        ],
    ),
];

/// The size of a text field in a row, as in the other apps.
const FIELD_WIDTH: f32 = 200.0;
const OLDER_WIDTH: f32 = 140.0;

/// What a key does, and the key; a line without a key starts a group.
const KEYS: [(&str, &str); 22] = [
    ("Devices", ""),
    ("Scan / stop", "F5 / F8"),
    ("Open a device", "Enter, F2 or Alt+Enter"),
    ("Monitor a device", "Ctrl+T"),
    ("Tag the selected devices", "Ctrl+G"),
    ("Select all / none", "Ctrl+A / Ctrl+D"),
    ("Copy whole rows", "Ctrl+C"),
    ("Save the selected devices", "Ctrl+S"),
    ("Search / clear", "Ctrl+F / Esc"),
    ("View", ""),
    ("Compact list", "Ctrl+L"),
    ("Larger / smaller text", "Ctrl+Plus / Ctrl+Minus"),
    ("Usual text size", "Ctrl+0"),
    ("Fit columns", "Ctrl+E"),
    ("Icons only in the side list", "Ctrl+B"),
    ("Mini monitor", "Ctrl+M"),
    ("Map Builder", "Ctrl+Shift+M"),
    ("Move a map card to Uncategorised", "Delete"),
    ("Settings", ""),
    ("Open Settings", "Ctrl+Comma or F9"),
    ("Find a setting", "Ctrl+F"),
    ("Back to devices", "Esc"),
];

/// Every setting whose name, with that of its page, holds these words.
fn look_for(what: &str) -> Vec<(Page, &'static str)> {
    let what = what.to_lowercase();
    let words: Vec<&str> = what.split_whitespace().collect();
    let hit = |text: &str| words.iter().all(|w| text.contains(w));
    let titles = TITLES
        .iter()
        .flat_map(|(page, titles)| titles.iter().map(|t| (*page, *t)));
    let keys = KEYS
        .iter()
        .filter(|(_, key)| !key.is_empty())
        .map(|(what, _)| (Page::Keys, *what));
    titles
        .chain(keys)
        .filter(|(page, title)| hit(&format!("{title} {}", PAGES[*page as usize].2).to_lowercase()))
        .collect()
}

/// The range, the size and when it was last seen.
fn about_network(n: &Saved) -> String {
    let mut parts = Vec::new();
    if !n.range.is_empty() {
        parts.push(n.range.clone());
    }
    parts.push(match n.devices {
        1 => "1 device".to_owned(),
        count => format!("{count} devices"),
    });
    if let Some((day, _)) = win::stamp(n.last).filter(|_| n.last > 0) {
        parts.push(format!("last seen {day}"));
    }
    parts.join("  \u{00b7}  ")
}

/// Where a found network came from.
fn found_how(n: &NetworkSetup) -> String {
    if n.from_routes {
        format!("In the routing table, through {}", n.router)
    } else {
        format!("Your router answers at {}", n.router)
    }
}

pub struct Settings {
    page: Page,
    adapters: Vec<Adapter>,
    from: String,
    to: String,
    range_problem: String,
    command_new: String,
    command_gone: String,
    watch: String,
    /// The name of a tag being added.
    new_tag: String,
    /// The tag being renamed, and what is typed so far.
    tag_name: Option<(usize, String)>,
    /// Delete was clicked once on this tag and waits to be confirmed.
    deleting_tag: Option<usize>,
    /// The earlier version picked in the list.
    older: String,
    pub(super) find: String,
    find_focus: bool,
    /// A colour is being chosen; it is saved when the pointer is let go.
    colouring: bool,
    /// Kept by Windows, not in the settings file.
    starts_with_windows: bool,
    /// Reset all settings was clicked once and waits to be confirmed.
    resetting: bool,
    /// What the log files take, counted when the page opens.
    log_bytes: u64,
    /// Clear the log was clicked once and waits to be confirmed.
    clearing: bool,
    /// Looking for other networks, while it lasts.
    finder: Option<Finder>,
    networks: Vec<Saved>,
    /// The number of scans when the networks were listed; a later one lists them again.
    listed: Option<u64>,
    /// The network being renamed or about to be forgotten.
    asking: Option<Asking>,
    /// The last rename or forget did not work.
    failed: bool,
    /// Go back to the devices after this frame.
    leave: bool,
}

enum Asking {
    Name { at: usize, text: String },
    Forget { at: usize },
}

impl App {
    pub(super) fn open_settings(&mut self, page: Page) {
        let mut set = Settings {
            page,
            adapters: if self.s.demo {
                Vec::new()
            } else {
                net::adapters()
            },
            from: self.cfg.range_from.clone(),
            to: self.cfg.range_to.clone(),
            range_problem: String::new(),
            command_new: self.cfg.command_new.clone(),
            command_gone: self.cfg.command_gone.clone(),
            watch: String::new(),
            new_tag: String::new(),
            tag_name: None,
            deleting_tag: None,
            older: String::new(),
            find: String::new(),
            find_focus: false,
            colouring: false,
            starts_with_windows: self.s.live && win::starts_with_windows(),
            resetting: false,
            log_bytes: if self.s.live { journal::total() } else { 0 },
            clearing: false,
            finder: None,
            networks: Vec::new(),
            listed: None,
            asking: None,
            failed: false,
            leave: false,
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
            let dirty =
                self.take_commands(&set) | self.take_range(&mut set) | self.take_tag_name(&mut set);
            if dirty {
                self.apply();
            }
        }
    }

    pub(super) fn apply(&mut self) {
        self.push();
        self.s.order(Order::Changed);
    }

    fn take_commands(&mut self, set: &Settings) -> bool {
        let new =
            set.command_new != self.cfg.command_new || set.command_gone != self.cfg.command_gone;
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
        let try_out = Config {
            range_from: set.from.clone(),
            range_to: set.to.clone(),
            ..self.cfg.clone()
        };
        set.range_problem = crate::engine::plan(&try_out).2;
        if !set.range_problem.is_empty()
            || (set.from == self.cfg.range_from && set.to == self.cfg.range_to)
        {
            return false;
        }
        self.cfg.range_from = set.from.clone();
        self.cfg.range_to = set.to.clone();
        true
    }

    pub(super) fn settings_page(
        &mut self,
        ui: &mut Ui,
        side: Rect,
        main: Rect,
        cmds: &mut Vec<Cmd>,
    ) {
        let Some(mut set) = self.settings.take() else {
            return;
        };
        let (mut back, mut dirty) = (false, false);
        let was = set.page;
        let ctrl_f = KeyboardShortcut::new(Modifiers::COMMAND, Key::F);
        if ui.input_mut(|i| i.consume_shortcut(&ctrl_f)) {
            set.find_focus = true;
            if self.cfg.side_small {
                cmds.push(Cmd::Side);
            }
        }
        ui.scope_builder(egui::UiBuilder::new().max_rect(side), |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            if side_head(ui, "Settings") {
                cmds.push(Cmd::Side);
            }
            back = nav(ui, ic::BACK, "Back to devices", Tail::Nothing, false, None);
            ui.add_space(6.0);
            find_box(ui, &mut set, cmds);
            ui.add_space(8.0);
            let finding = !set.find.trim().is_empty();
            for (page, glyph, name, _, beta) in PAGES {
                if nav(
                    ui,
                    glyph,
                    name,
                    if beta { Tail::Beta } else { Tail::Nothing },
                    set.page == page && !finding,
                    None,
                ) {
                    set.page = page;
                    set.find.clear();
                }
            }
        });
        panel(ui.painter(), main);
        if !set.find.trim().is_empty() && !back {
            findings(ui, main, &mut set);
            self.settings = Some(set);
            return;
        }
        ui.scope_builder(
            egui::UiBuilder::new().max_rect(main.shrink2(vec2(24.0, 2.0))),
            |ui| {
                ScrollArea::vertical()
                    .id_salt(set.page as usize)
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        page_column(ui, |ui| {
                            ui.add_space(18.0);
                            let (_, _, name, about, beta) = PAGES[set.page as usize];
                            if beta {
                                heading_beta(ui, name, HEADING);
                            } else {
                                heading(ui, name, HEADING);
                            }
                            muted(ui, about);
                            ui.add_space(8.0);
                            dirty |= match set.page {
                                Page::General => self.general(ui, &mut set),
                                Page::Appearance => self.appearance(ui, &mut set),
                                Page::List => self.list_look(ui, cmds),
                                Page::Scanning => self.scanning(ui, &mut set),
                                Page::Notifications => self.notifications(ui, &mut set),
                                Page::Watch => self.watch_list(ui, &mut set),
                                Page::Tags => self.tag_list(ui, &mut set),
                                Page::Commands => self.commands(ui, &mut set),
                                Page::Log => self.activity_log(ui, &mut set),
                                Page::Map => self.map_settings(ui),
                                Page::Keys => shortcuts(ui),
                                Page::Files => self.files(ui, &mut set),
                                Page::Updates => self.updates(ui, &mut set, cmds),
                                Page::About => self.about_page(ui),
                            };
                            ui.add_space(20.0);
                        });
                    });
            },
        );
        if was != set.page {
            (set.listed, set.asking, set.failed) = (None, None, false);
            set.deleting_tag = None;
            dirty |=
                self.take_commands(&set) | self.take_range(&mut set) | self.take_tag_name(&mut set);
        }
        if dirty {
            self.apply();
        }
        back |= set.leave;
        self.settings = Some(set);
        if back {
            self.close_settings();
        }
    }

    fn general(&mut self, ui: &mut Ui, set: &mut Settings) -> bool {
        let mut d = false;
        section(ui, "Startup");
        group(ui, |ui| {
            let live = self.s.live;
            if toggle_row(
                ui,
                "Start with Windows",
                "When you sign in, straight to the tray",
                &mut set.starts_with_windows,
            ) && live
            {
                win::start_with_windows(set.starts_with_windows);
                set.starts_with_windows = win::starts_with_windows();
            }
        });
        section(ui, "Tray");
        group(ui, |ui| {
            d |= toggle_row(
                ui,
                "Close to tray",
                "Closing the window keeps NetScan running by the clock",
                &mut self.cfg.tray,
            );
        });
        group(ui, |ui| {
            let tray = self.cfg.tray;
            let hint = if tray {
                "Only the tray icon shows; click it to open NetScan"
            } else {
                "Needs Close to tray"
            };
            ui.add_enabled_ui(tray, |ui| {
                d |= toggle_row(ui, "Start in the tray", hint, &mut self.cfg.start_in_tray)
            });
        });
        d
    }

    fn files(&mut self, ui: &mut Ui, set: &mut Settings) -> bool {
        let mut d = false;
        group(ui, |ui| {
            // Not the full path: it holds the user's name, also in pictures of the page.
            let file = store::settings_file();
            row(
                ui,
                "Settings file",
                "settings.json in %APPDATA%\\NetScan",
                |ui| {
                    if let Some(file) = file.filter(|f| f.exists())
                        && button(ui, Some(ic::OPEN), "Open", Look::Secondary).clicked()
                    {
                        win::open(&file.to_string_lossy());
                    }
                },
            );
            row(
                ui,
                "Data folder",
                "Settings, known devices and crash reports",
                |ui| {
                    if let Some(dir) = store::dir().filter(|d| d.exists())
                        && button(ui, Some(ic::OPEN), "Open folder", Look::Secondary).clicked()
                    {
                        win::open(&dir.to_string_lossy());
                    }
                },
            );
        });
        muted(
            ui,
            "Changes saved to the settings file apply at once, so a copy of it is a backup.",
        );
        group(ui, |ui| {
            row(
                ui,
                "Reset all settings",
                "Known and monitored devices stay",
                |ui| {
                    if !set.resetting {
                        set.resetting = ui.button("Reset...").clicked();
                        return;
                    }
                    if ui.button("Cancel").clicked() {
                        set.resetting = false;
                    }
                    if ui.button("Reset now").clicked() {
                        self.cfg = store::Config {
                            watch: std::mem::take(&mut self.cfg.watch),
                            window: self.cfg.window,
                            ..Default::default()
                        };
                        set.resetting = false;
                        d = true;
                    }
                },
            );
        });
        d
    }

    fn updates(&mut self, ui: &mut Ui, set: &mut Settings, cmds: &mut Vec<Cmd>) -> bool {
        let mut d = false;
        ui.spacing_mut().item_spacing.y = 8.0;
        let can_install = update::can_install();
        card(ui, |ui| update_card(ui, can_install, cmds));
        let cfg = &mut self.cfg;
        group(ui, |ui| {
            d |= toggle_row(
                ui,
                "Check automatically",
                "Once a day; nothing is downloaded until you choose",
                &mut cfg.auto_update,
            )
        });
        group(ui, |ui| {
            d |= toggle_row(
                ui,
                "Include test versions",
                "Newer, but less tried",
                &mut cfg.test_versions,
            )
        });
        if cfg!(feature = "self-update") {
            let (tests, live) = (cfg.test_versions, self.s.live);
            group(ui, |ui| {
                older_row(ui, &mut set.older, tests, can_install, live)
            });
        }
        muted(
            ui,
            "Every download is checked against its published checksum before it is installed. \
             Nothing installs unless you choose.",
        );
        d
    }

    fn about_page(&self, ui: &mut Ui) -> bool {
        ui.spacing_mut().item_spacing.y = 8.0;
        card(ui, about_head);
        let (known, here) = {
            let state = self.s.state();
            (
                state.devices.len(),
                state.devices.iter().filter(|d| d.active).count(),
            )
        };
        let repo = format!("https://github.com/{}", update::REPO);
        group(ui, |ui| {
            row(
                ui,
                "Source and releases",
                &format!("github.com/{}", update::REPO),
                |ui| {
                    if button(ui, Some(ic::OPEN), "Open", Look::Secondary).clicked() {
                        win::open(&repo);
                    }
                },
            );
            row(
                ui,
                "Devices",
                &format!("{known} known, {here} online"),
                |_| {},
            );
        });
        group(ui, |ui| {
            let beside = |name: &str| {
                std::env::current_exe()
                    .ok()
                    .map(|e| e.with_file_name(name))
                    .filter(|f| f.exists())
            };
            row(
                ui,
                "Licence",
                "MIT; maker names from the public IEEE list",
                |ui| {
                    if button(ui, Some(ic::OPEN), "Open", Look::Secondary).clicked() {
                        match beside("LICENSE") {
                            Some(file) => win::open(&file.to_string_lossy()),
                            None => win::open(&format!("{repo}/blob/main/LICENSE")),
                        }
                    }
                },
            );
            let file = beside("THIRD-PARTY-LICENSES.txt");
            let hint = if file.is_some() {
                ""
            } else {
                "Come with the installed program"
            };
            row(ui, "Third-party licences", hint, |ui| {
                if let Some(file) = file
                    && button(ui, Some(ic::OPEN), "Open", Look::Secondary).clicked()
                {
                    win::open(&file.to_string_lossy());
                }
            });
        });
        group(ui, |ui| {
            row(ui, "Report a problem", "On GitHub", |ui| {
                if button(ui, Some(ic::OPEN), "Open", Look::Secondary).clicked() {
                    win::open(&format!("{repo}/issues/new"));
                }
            });
            row(
                ui,
                "Details for a report",
                "Nothing names your files, drives or folders",
                |ui| {
                    if button(ui, Some(ic::COPY), "Copy", Look::Secondary).clicked() {
                        ui.ctx().copy_text(report_details(known));
                    }
                },
            );
            row(ui, "Crash reports", &crate::crash::limits(), |ui| {
                let folder = crate::crash::folder().filter(|_| !self.s.demo);
                let open = button(ui, Some(ic::OPEN), "Open folder", Look::Secondary);
                if open.clicked()
                    && let Some(folder) = folder
                {
                    // The folder only exists once something has crashed.
                    let _ = std::fs::create_dir_all(&folder);
                    win::open(&folder.to_string_lossy());
                }
            });
        });
        false
    }

    /// Networks beyond this computer's own: found on request and remembered.
    fn other_networks(&mut self, ui: &mut Ui, set: &mut Settings) -> bool {
        let mut d = toggle_row(
            ui,
            "Look for other networks",
            "Ones your router is also on, and ones in the routing table",
            &mut self.cfg.other_networks,
        );
        if !self.cfg.other_networks {
            set.finder = None;
            return d;
        }
        if d && self.cfg.networks.is_empty() {
            self.find_networks(ui.ctx(), set);
        }
        if let Some(found) = set.finder.as_ref().and_then(Finder::take) {
            self.cfg.networks = crate::networks::remember(&found);
            set.finder = None;
            d = true;
        }
        let looking = set.finder.is_some();
        let hint = match (looking, self.cfg.networks.is_empty()) {
            (true, _) => "Looking, this takes a few seconds",
            (false, true) => "None found",
            (false, false) => "Scanning them comes in a later version",
        };
        row(ui, "Found networks", hint, |ui| {
            if !looking && button(ui, Some(ic::OPEN), "Look again", Look::Secondary).clicked() {
                self.find_networks(ui.ctx(), set);
            }
        });
        for n in &self.cfg.networks {
            row(ui, &n.network, &found_how(n), |_| {});
        }
        d
    }

    fn find_networks(&self, ctx: &egui::Context, set: &mut Settings) {
        set.finder = if self.s.demo {
            Some(Finder::demo())
        } else {
            let ctx = ctx.clone();
            let adapter = self.s.state().adapter.clone();
            adapter.map(|a| Finder::start(a, move || ctx.request_repaint()))
        };
    }

    fn scanning(&mut self, ui: &mut Ui, set: &mut Settings) -> bool {
        let mut d = false;
        group(ui, |ui| {
            let label = super::top::adapter_label;
            row(
                ui,
                "Network adapter",
                "Automatic picks the one with internet access",
                |ui| {
                    let current = set
                        .adapters
                        .iter()
                        .find(|a| a.id == self.cfg.adapter)
                        .map_or("Automatic".to_owned(), label);
                    egui::ComboBox::from_id_salt("adapter")
                        .width(250.0)
                        .selected_text(current)
                        .show_ui(ui, |ui| {
                            d |= ui
                                .selectable_value(&mut self.cfg.adapter, String::new(), "Automatic")
                                .changed();
                            for a in &set.adapters {
                                d |= ui
                                    .selectable_value(&mut self.cfg.adapter, a.id.clone(), label(a))
                                    .changed();
                            }
                        });
                },
            );
            row(ui, "Addresses", "", |ui| {
                d |= segmented(
                    ui,
                    &mut self.cfg.custom_range,
                    &[(false, "Whole network"), (true, "A range")],
                );
            });
            if d {
                self.take_range(set);
            }
            if self.cfg.custom_range {
                row(ui, "Range", "Must lie inside your network", |ui| {
                    let b = ui.add(
                        TextEdit::singleline(&mut set.to)
                            .desired_width(110.0)
                            .hint_text("last address"),
                    );
                    ui.label("to");
                    let a = ui.add(
                        TextEdit::singleline(&mut set.from)
                            .desired_width(110.0)
                            .hint_text("first address"),
                    );
                    if a.lost_focus() || b.lost_focus() {
                        d |= self.take_range(set);
                    }
                });
                if !set.range_problem.is_empty() {
                    ui.colored_label(pal::red(), &set.range_problem);
                }
            }
        });
        section(ui, "Other networks");
        group(ui, |ui| d |= self.other_networks(ui, set));
        section(ui, "When");
        group(ui, |ui| {
            d |= toggle_row(
                ui,
                "Scan when NetScan starts",
                "",
                &mut self.cfg.scan_on_start,
            );
            d |= toggle_row(
                ui,
                "Keep scanning in the background",
                "Needed for notifications and history",
                &mut self.cfg.background,
            );
            if self.cfg.background {
                row(
                    ui,
                    "Time between scans",
                    "Drag or type; 5 seconds to a day",
                    |ui| {
                        let r = ui.add(
                            egui::DragValue::new(&mut self.cfg.interval_secs)
                                .range(5..=86_400)
                                .suffix(" s"),
                        );
                        d |= r.drag_stopped() || r.lost_focus();
                        d |= segmented(
                            ui,
                            &mut self.cfg.interval_secs,
                            &[(30, "30 s"), (60, "1 min"), (300, "5 min")],
                        );
                    },
                );
            }
        });
        section(ui, "Known networks");
        d |= self.saved_list(ui, set);
        d
    }

    /// Every network seen, to look at, name or forget.
    fn saved_list(&mut self, ui: &mut Ui, set: &mut Settings) -> bool {
        let scans = self.s.state().scans;
        // Not while a row is being worked on: its place in the list must not change.
        if set.listed != Some(scans) && set.asking.is_none() {
            set.networks = engine::saved_networks(&self.s);
            set.listed = Some(scans);
        }
        let mut done = None;
        let mut view = None;
        group(ui, |ui| {
            let count = format!("{} seen", set.networks.len());
            row(ui, "Networks seen", &count, |_| {});
            for (i, n) in set.networks.iter().enumerate() {
                let title = if n.here {
                    format!("{}  (this network)", n.name)
                } else {
                    n.name.clone()
                };
                let about = about_network(n);
                // A row in its own scope does not know that others stand above it.
                divider(ui);
                ui.push_id(i, |ui| match &mut set.asking {
                    Some(Asking::Name { at, text }) if *at == i => {
                        row(ui, &title, &about, |ui| {
                            if button(ui, None, "Cancel", Look::Secondary).clicked() {
                                done = Some(None);
                            }
                            let save = button(ui, Some(ic::SAVE), "Save", Look::Primary).clicked();
                            let field = ui.add(
                                TextEdit::singleline(text)
                                    .desired_width(FIELD_WIDTH)
                                    .hint_text("name"),
                            );
                            let enter =
                                field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                            if (save || enter) && !text.trim().is_empty() {
                                done = Some(Some(engine::rename_saved(&self.s, n, text)));
                            }
                        });
                    }
                    Some(Asking::Forget { at }) if *at == i => {
                        let warning = "Removes its map and the devices seen only here";
                        row(ui, &title, warning, |ui| {
                            if button(ui, None, "Cancel", Look::Secondary).clicked() {
                                done = Some(None);
                            }
                            if button(ui, Some(ic::DELETE), "Forget now", Look::Primary).clicked() {
                                done = Some(Some(engine::forget_network(&self.s, n)));
                            }
                        });
                    }
                    _ => row(ui, &title, &about, |ui| {
                        if button(ui, Some(ic::DELETE), "Forget...", Look::Secondary).clicked() {
                            set.asking = Some(Asking::Forget { at: i });
                        }
                        if button(ui, Some(ic::EDIT), "Rename", Look::Secondary).clicked() {
                            set.asking = Some(Asking::Name {
                                at: i,
                                text: n.name.clone(),
                            });
                        }
                        if button(ui, Some(ic::ALL), "View devices", Look::Secondary).clicked() {
                            view = Some(i);
                        }
                    }),
                });
            }
        });
        if set.failed {
            ui.colored_label(pal::red(), "That could not be saved.");
        }
        muted(
            ui,
            "A forgotten network comes back when this PC is on it again.",
        );
        if let Some(result) = done {
            (set.asking, set.listed) = (None, None);
            set.failed = result == Some(false);
            // An open map would save the old one again.
            self.map = None;
            self.built = None;
            ui.ctx().request_repaint();
        }
        if let Some(n) = view.and_then(|i| set.networks.get(i)) {
            engine::view_network(&self.s, n);
            self.built = None;
            self.show = Show::All;
            set.leave = true;
        }
        false
    }

    fn notifications(&mut self, ui: &mut Ui, set: &mut Settings) -> bool {
        let mut d = false;
        section(ui, "A device is new or comes back");
        group(ui, |ui| {
            d |= toggle_row(ui, "Tray message", "", &mut self.cfg.balloon_new);
            d |= toggle_row(ui, "Sound", "", &mut self.cfg.beep_new);
        });
        section(ui, "A device disconnects");
        group(ui, |ui| {
            d |= toggle_row(ui, "Tray message", "", &mut self.cfg.balloon_gone);
            d |= toggle_row(ui, "Sound", "", &mut self.cfg.beep_gone);
        });
        section(ui, "Which devices");
        group(ui, |ui| {
            d |= toggle_row(
                ui,
                "Only monitored devices",
                "When one disconnects or comes back",
                &mut self.cfg.watch_only,
            );
            d |= toggle_row(
                ui,
                "Only devices never seen before",
                "When one joins; not when a known device comes back",
                &mut self.cfg.new_only,
            );
            row(
                ui,
                "Monitored devices",
                &format!("{} address(es)", self.cfg.watch.len()),
                |ui| {
                    if ui.button("Edit").clicked() {
                        set.page = Page::Watch;
                    }
                },
            );
        });
        ui.add_space(6.0);
        muted(
            ui,
            "With both off, every device is announced. With both on, monitored devices and new ones are.",
        );
        let c = &self.cfg;
        if !c.background && c.alerts_on() {
            ui.colored_label(
                pal::dark_amber(),
                "Background scanning is off, so changes are only noticed when you scan.",
            );
        }
        if c.new_only && !c.beep_new && !c.balloon_new {
            ui.colored_label(
                pal::dark_amber(),
                "New devices are only announced with a tray message or sound for new devices on.",
            );
        }
        if c.watch_only && !c.new_only && c.watch.is_empty() {
            ui.colored_label(
                pal::dark_amber(),
                "No devices are monitored yet, so nothing will be announced.",
            );
        }
        d
    }

    fn watch_list(&mut self, ui: &mut Ui, set: &mut Settings) -> bool {
        let mut d = false;
        let mut remove = None;
        muted(
            ui,
            "1.  Click the star next to a device in the list. Monitored devices have their own filter there.",
        );
        muted(
            ui,
            "2.  Switch alerts on here. NetScan then tells you when one of them disconnects or comes back.",
        );
        ui.add_space(8.0);
        group(ui, |ui| {
            let covered = self.cfg.watch_only || !self.cfg.new_only;
            let mut on = covered && self.cfg.balloon_new && self.cfg.balloon_gone;
            if toggle_row(
                ui,
                "Alert me about monitored devices",
                "A tray message when one disconnects or comes back",
                &mut on,
            ) {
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
            row(
                ui,
                "IP or MAC address",
                "Also for something that is not in the list yet",
                |ui| {
                    let entry = store::watch_entry(&set.watch);
                    let add = ui
                        .add_enabled(entry.is_some(), Button::new("Add"))
                        .clicked();
                    let r = ui.add(
                        TextEdit::singleline(&mut set.watch)
                            .desired_width(170.0)
                            .hint_text("192.168.1.20"),
                    );
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if let (true, Some(a)) = (add || enter, store::watch_entry(&set.watch)) {
                        if !self.cfg.watch.contains(&a) {
                            self.cfg.watch.push(a);
                            d = true;
                        }
                        set.watch.clear();
                    }
                },
            );
        });
        section(ui, "Monitored");
        let devices = self.s.state().devices.clone();
        group(ui, |ui| {
            if self.cfg.watch.is_empty() {
                row(ui, "Nothing yet", "", |_| {});
            }
            for (i, a) in self.cfg.watch.iter().enumerate() {
                // Several may have had this address: the one that is here counts.
                let hits = || {
                    devices
                        .iter()
                        .filter(|d| store::watches(std::slice::from_ref(a), d))
                };
                let found = hits().find(|d| d.active).or_else(|| hits().next());
                let (who, state) = match found {
                    Some(d) => (
                        device::name_of(d),
                        if d.active { "online" } else { "offline" },
                    ),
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

    /// Takes the typed name, unless it is empty or another tag has it.
    fn take_tag_name(&mut self, set: &mut Settings) -> bool {
        let Some((at, name)) = set.tag_name.take() else {
            return false;
        };
        let before = self.cfg.tags.get(at).map(|t| t.name.clone());
        tags::rename(&mut self.cfg.tags, at, &name)
            && before != self.cfg.tags.get(at).map(|t| t.name.clone())
    }

    fn tag_list(&mut self, ui: &mut Ui, set: &mut Settings) -> bool {
        let mut d = false;
        muted(
            ui,
            "Right-click devices in the list and choose Tags to give or take them.",
        );
        ui.add_space(8.0);
        group(ui, |ui| {
            row(ui, "Add a tag", "", |ui| {
                let name = tags::clean_name(&set.new_tag);
                let add = ui.add_enabled(name.is_some(), Button::new("Add")).clicked();
                let r = ui.add(
                    TextEdit::singleline(&mut set.new_tag)
                        .desired_width(170.0)
                        .char_limit(tags::NAME_LONGEST)
                        .hint_text("such as server or iot"),
                );
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if add || enter && name.is_some() {
                    let color = super::tags::next_color(&self.cfg.tags);
                    d |= tags::add(&mut self.cfg.tags, &set.new_tag, &color).is_some();
                    set.new_tag.clear();
                }
            });
        });
        section(ui, "Your tags");
        let mut delete = None;
        let mut leaving = false;
        group(ui, |ui| {
            if self.cfg.tags.is_empty() {
                row(ui, "Nothing yet", "", |_| {});
            }
            for i in 0..self.cfg.tags.len() {
                let tag = &self.cfg.tags[i];
                let typed = set.tag_name.as_ref().filter(|(at, _)| *at == i);
                let mut name = typed.map_or_else(|| tag.name.clone(), |(_, t)| t.clone());
                let taken = tags::position(&self.cfg.tags, name.trim()).is_some_and(|o| o != i);
                let hint = match tag.devices.len() {
                    _ if taken => "Another tag has this name".to_owned(),
                    1 => "1 device".to_owned(),
                    n => format!("{n} devices"),
                };
                let title = tag.name.clone();
                ui.push_id(("tag", i), |ui| {
                    row(ui, &title, &hint, |ui| {
                        let sure = set.deleting_tag == Some(i);
                        let label = if sure { "Really delete" } else { "Delete" };
                        if ui.button(label).clicked() {
                            if sure {
                                delete = Some(i);
                            } else {
                                set.deleting_tag = Some(i);
                            }
                        }
                        let r = ui
                            .add(
                                TextEdit::singleline(&mut name)
                                    .desired_width(150.0)
                                    .char_limit(tags::NAME_LONGEST),
                            )
                            .on_hover_text("Rename");
                        r.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::Role::TextInput,
                                true,
                                "Name of the tag",
                            )
                        });
                        if r.changed() {
                            set.tag_name = Some((i, name.clone()));
                        }
                        leaving |= r.lost_focus();
                        let (picked, other) =
                            super::tags::color_choice(ui, &mut self.cfg.tags[i].color);
                        d |= picked;
                        set.colouring |= other;
                    });
                });
            }
        });
        if leaving {
            d |= self.take_tag_name(set);
        }
        if let Some(i) = delete {
            self.cfg.tags.remove(i);
            (set.tag_name, set.deleting_tag) = (None, None);
            d = true;
        }
        if set.colouring && !ui.input(|i| i.pointer.any_down()) {
            set.colouring = false;
            d = true;
        }
        d
    }

    fn commands(&mut self, ui: &mut Ui, set: &mut Settings) -> bool {
        let mut left = false;
        group(ui, |ui| {
            row(ui, "A new device appears", "", |ui| {
                left |= ui
                    .add(
                        TextEdit::singleline(&mut set.command_new)
                            .desired_width(330.0)
                            .hint_text("nothing"),
                    )
                    .lost_focus();
            });
            row(ui, "A device disconnects", "", |ui| {
                left |= ui
                    .add(
                        TextEdit::singleline(&mut set.command_gone)
                            .desired_width(330.0)
                            .hint_text("nothing"),
                    )
                    .lost_focus();
            });
        });
        ui.add_space(6.0);
        muted(
            ui,
            "%ip% and %mac% are replaced with the device's addresses. Commands run for every device, monitored or not.",
        );
        left && self.take_commands(set)
    }

    fn map_settings(&mut self, ui: &mut Ui) -> bool {
        let mut d = false;
        muted(
            ui,
            "What a card shows is chosen in the Map Builder itself. Maps are kept in the maps folder.",
        );
        group(ui, |ui| {
            d |= toggle_row(
                ui,
                "Colour cards by VLAN",
                "A stripe on the left of each card",
                &mut self.cfg.map_color_vlans,
            );
            d |= toggle_row(
                ui,
                "Show devices that are away",
                "Faded, so the map keeps its shape",
                &mut self.cfg.map_show_unseen,
            );
            d |= toggle_row(
                ui,
                "Show tags on cards",
                "The tags of a device, in their colours",
                &mut self.cfg.map_show_tags,
            );
        });
        section(ui, "Live ping");
        group(ui, |ui| {
            row(
                ui,
                "Ask every",
                "Live ping is off until it is switched on",
                |ui| {
                    let r = ui.add(
                        egui::DragValue::new(&mut self.cfg.map_ping_secs)
                            .range(crate::map::PING_SECS)
                            .suffix(" s"),
                    );
                    d |= r.drag_stopped() || r.lost_focus();
                },
            );
            row(
                ui,
                "Down after",
                "Misses in a row before a device counts as down",
                |ui| {
                    let r = ui.add(
                        egui::DragValue::new(&mut self.cfg.map_ping_misses)
                            .range(crate::map::PING_MISSES)
                            .suffix(" misses"),
                    );
                    d |= r.drag_stopped() || r.lost_focus();
                },
            );
        });
        d
    }

    fn activity_log(&mut self, ui: &mut Ui, set: &mut Settings) -> bool {
        let mut d = false;
        group(ui, |ui| {
            d |= toggle_row(
                ui,
                "Log activity",
                "Devices coming online, going offline and changing address",
                &mut self.cfg.log_on,
            );
        });
        ui.add_enabled_ui(self.cfg.log_on, |ui| {
            section(ui, "Which devices");
            group(ui, |ui| {
                d |= toggle_row(
                    ui,
                    "All devices",
                    "Every device on the network",
                    &mut self.cfg.log_all,
                );
                // All devices already covers the others.
                if !self.cfg.log_all {
                    d |= toggle_row(
                        ui,
                        "Monitored devices",
                        "The ones with a star",
                        &mut self.cfg.log_watched,
                    );
                    d |= toggle_row(
                        ui,
                        "New devices",
                        "Until they are opened or marked as known",
                        &mut self.cfg.log_new,
                    );
                    row(
                        ui,
                        "Devices tagged",
                        "Their own text or name has one of these words",
                        |ui| d |= tag_field(ui, &mut self.cfg.log_tags, "#iot, printer"),
                    );
                }
                row(
                    ui,
                    "Never log devices tagged",
                    "Left out even when monitored, new or tagged above",
                    |ui| d |= tag_field(ui, &mut self.cfg.log_skip, "#nolog"),
                );
            });
            section(ui, "How much");
            group(ui, |ui| {
                row(ui, "Keep entries", "Older days are deleted", |ui| {
                    if self.cfg.log_days > 0 {
                        let r = ui.add(
                            egui::DragValue::new(&mut self.cfg.log_days)
                                .range(1..=*journal::DAYS.end())
                                .suffix(" days"),
                        );
                        d |= r.drag_stopped() || r.lost_focus();
                    }
                    d |= segmented(
                        ui,
                        &mut self.cfg.log_days,
                        &[
                            (7, "7 days"),
                            (30, "30 days"),
                            (365, "A year"),
                            (0, "Forever"),
                        ],
                    );
                });
                row(
                    ui,
                    "Stop logging at",
                    "When the log files take this much",
                    |ui| {
                        let r = ui.add(
                            egui::DragValue::new(&mut self.cfg.log_max_mb)
                                .range(journal::SIZES_MB)
                                .suffix(" MB"),
                        );
                        d |= r.drag_stopped() || r.lost_focus();
                        d |= segmented(
                            ui,
                            &mut self.cfg.log_max_mb,
                            &[(10, "10 MB"), (100, "100 MB"), (1000, "1 GB")],
                        );
                    },
                );
            });
            if cfg!(feature = "speed-test") {
                d |= self.speed_test(ui);
            }
        });
        section(ui, "Files");
        group(ui, |ui| {
            // Not the full path: it holds the user's name, also in pictures of the page.
            let hint = format!(
                "{} in %APPDATA%\\NetScan\\logs, one file a day",
                size_text(set.log_bytes)
            );
            row(ui, "Log files", &hint, |ui| {
                if let Some(dir) = journal::folder().filter(|d| d.exists())
                    && button(ui, Some(ic::OPEN), "Open folder", Look::Secondary).clicked()
                {
                    win::open(&dir.to_string_lossy());
                }
            });
            row(ui, "Clear the log", "Deletes every log file", |ui| {
                if !set.clearing {
                    set.clearing = ui.button("Clear...").clicked();
                    return;
                }
                if ui.button("Cancel").clicked() {
                    set.clearing = false;
                }
                if ui.button("Delete now").clicked() {
                    if self.s.live {
                        self.s.journal().clear();
                    }
                    (set.clearing, set.log_bytes) = (false, 0);
                }
            });
        });
        ui.add_space(6.0);
        muted(
            ui,
            "Each line has the time, what happened, the device, its addresses and details, separated by tabs, so a spreadsheet opens the file as columns.",
        );
        let c = &self.cfg;
        if c.log_on && self.s.journal().full {
            ui.colored_label(
                pal::dark_amber(),
                "The log reached its size limit and stopped. Raise the limit, keep fewer days or clear it.",
            );
        }
        if c.log_on && !c.background {
            ui.colored_label(
                pal::dark_amber(),
                "Background scanning is off, so changes are only noticed when you scan.",
            );
        }
        let any_tag = c.log_tags.split([',', ' ']).any(|w| !w.trim().is_empty());
        let monitored = c.log_watched && !c.watch.is_empty();
        if c.log_on && !c.log_all && !monitored && !c.log_new && !any_tag {
            ui.colored_label(
                pal::dark_amber(),
                "No devices are picked, so only starts and network changes are logged.",
            );
        }
        d
    }

    fn speed_test(&mut self, ui: &mut Ui) -> bool {
        let mut d = false;
        section(ui, "Internet speed");
        group(ui, |ui| {
            d |= toggle_row(
                ui,
                "Test internet speed",
                "Download and upload to Cloudflare, and log the result",
                &mut self.cfg.speed_test,
            );
            ui.add_enabled_ui(self.cfg.speed_test, |ui| {
                row(ui, "Test every", "Skipped on metered connections", |ui| {
                    let r = ui.add(
                        egui::DragValue::new(&mut self.cfg.speed_minutes)
                            .range(speedtest::MINUTES)
                            .suffix(" min"),
                    );
                    d |= r.drag_stopped() || r.lost_focus();
                    d |= segmented(
                        ui,
                        &mut self.cfg.speed_minutes,
                        &[(30, "30 min"), (60, "1 h"), (180, "3 h"), (1440, "A day")],
                    );
                });
            });
            let status = speedtest::status();
            row(ui, "Last speed test", &speed_status(&status), |ui| {
                let idle = !matches!(status, speedtest::Status::Testing);
                let live = self.s.live;
                if ui
                    .add_enabled(idle && live, egui::Button::new("Test now"))
                    .clicked()
                {
                    speedtest::test_now(self.s.clone());
                }
            });
        });
        ui.add_space(6.0);
        muted(
            ui,
            &format!(
                "A test moves up to {} MB to and from speed.cloudflare.com, which sees your IP address. Nothing else is sent.",
                speedtest::MOST_MB
            ),
        );
        d
    }

    fn appearance(&mut self, ui: &mut Ui, set: &mut Settings) -> bool {
        section(ui, "Colours");
        let mut d = self.colours(ui, set);
        section(ui, "Glass");
        d |= self.glass(ui);
        section(ui, "Text");
        group(ui, |ui| {
            row(ui, "Text size", "Of the list", |ui| {
                let names = ["Smaller text (Ctrl+Minus)", "Larger text (Ctrl+Plus)"];
                d |= stepper(ui, &mut self.cfg.text_size, store::TEXT_SIZES, 0.5, names);
            });
        });
        d
    }

    fn list_look(&mut self, ui: &mut Ui, cmds: &mut Vec<Cmd>) -> bool {
        let mut d = false;
        group(ui, |ui| {
            d |= toggle_row(
                ui,
                "Compact list",
                "Low rows, so more devices fit on the screen (Ctrl+L)",
                &mut self.cfg.compact,
            );
            d |= toggle_row(
                ui,
                "Striped rows",
                "Every other row is shaded, so a line is easier to follow",
                &mut self.cfg.shade_rows,
            );
            d |= toggle_row(ui, "Grid lines", "", &mut self.cfg.grid_lines);
            d |= toggle_row(
                ui,
                "Only active devices",
                "Hides everything that is red",
                &mut self.cfg.only_active,
            );
            d |= toggle_row(
                ui,
                "Icons only in the side list",
                "More room for your devices (Ctrl+B)",
                &mut self.cfg.side_small,
            );
            d |= toggle_row(ui, "Status bar", "Below the list", &mut self.cfg.status_bar);
        });
        section(ui, "Mini monitor");
        group(ui, |ui| {
            let mut on = self.cfg.mini;
            if toggle_row(
                ui,
                "Show the mini monitor",
                "A small window with the live ping of monitored devices (Ctrl+M)",
                &mut on,
            ) {
                cmds.push(Cmd::Mini);
            }
        });
        section(ui, "Columns");
        group(ui, |ui| {
            let shown = self.cfg.columns.iter().filter(|c| c.shown).count();
            let hint = format!(
                "{shown} of {} shown. Drag to change the order, here or by their headings in the list",
                self.cfg.columns.len()
            );
            row(ui, "Columns and their order", &hint, |ui| {
                if ui.button("Default").clicked() {
                    self.cfg.columns = store::default_columns();
                    d = true;
                }
            });
            d |= column_list(ui, &mut self.cfg.columns);
        });
        d
    }

    fn colours(&mut self, ui: &mut Ui, set: &mut Settings) -> bool {
        let mut d = false;
        group(ui, |ui| {
            row(ui, "Theme", "", |ui| {
                let themes = [
                    (Theme::System, "Same as Windows"),
                    (Theme::Light, "Light"),
                    (Theme::Dark, "Dark"),
                ];
                d |= segmented(ui, &mut self.cfg.theme, &themes);
            });
            row(ui, "Accent colour", "Of what is chosen", |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let c = pal::hex(&self.cfg.accent);
                let mut rgb = [c.r(), c.g(), c.b()];
                if ui
                    .color_edit_button_srgb(&mut rgb)
                    .on_hover_text("Any other colour")
                    .changed()
                {
                    self.cfg.accent = format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]);
                    self.repaint_look = true;
                    set.colouring = true;
                }
                for (colour, name) in pal::ACCENTS.iter().rev() {
                    if swatch(
                        ui,
                        colour,
                        name,
                        self.cfg.accent.eq_ignore_ascii_case(colour),
                    ) {
                        self.cfg.accent = (*colour).to_owned();
                        d = true;
                    }
                }
            });
            row(
                ui,
                "Size",
                "Of everything in the window, in percent",
                |ui| {
                    let mut percent = f32::from(self.cfg.size);
                    let range = f32::from(*store::SIZES.start())..=f32::from(*store::SIZES.end());
                    if stepper(ui, &mut percent, range, 10.0, ["Smaller", "Larger"]) {
                        self.cfg.size = percent as u16;
                        d = true;
                    }
                },
            );
        });
        if set.colouring && !ui.input(|i| i.pointer.any_down()) {
            set.colouring = false;
            d = true;
        }
        d
    }

    fn glass(&mut self, ui: &mut Ui) -> bool {
        let mut d = false;
        group(ui, |ui| {
            let hint = if self.cfg.glass != Glass::Off && !pal::is_glass() && self.shot.is_none() {
                "Not available here: needs Windows 11 22H2 or newer"
            } else {
                "Acrylic blurs what is behind, Mica takes the wallpaper's colours"
            };
            row(ui, "Glass", hint, |ui| {
                let kinds = [
                    (Glass::Acrylic, "Acrylic"),
                    (Glass::Mica, "Mica"),
                    (Glass::Deep, "Deep Mica"),
                    (Glass::Off, "Off"),
                ];
                d |= segmented(ui, &mut self.cfg.glass, &kinds);
            });
            if self.cfg.glass != Glass::Off {
                row(
                    ui,
                    "See-through",
                    "0 is the clearest glass, 100 nearly solid",
                    |ui| {
                        slider_look(ui);
                        let r = ui.add(egui::Slider::new(&mut self.cfg.tint, 0..=100).suffix(" %"));
                        self.repaint_look |= r.changed();
                        d |= r.drag_stopped() || r.lost_focus();
                    },
                );
            }
        });
        d
    }
}

/// The keys, in groups; nothing here can be changed.
fn shortcuts(ui: &mut Ui) -> bool {
    let mut rest = &KEYS[..];
    while let Some(((name, _), after)) = rest.split_first() {
        let end = after
            .iter()
            .position(|(_, key)| key.is_empty())
            .unwrap_or(after.len());
        section(ui, name);
        tight_group(ui, |ui| {
            for (what, key) in &after[..end] {
                row_least(ui, what, "", KEY_ROW, |ui| keycaps(ui, key));
            }
        });
        rest = &after[end..];
    }
    false
}

/// The size of the mark in the header of the About page.
const ABOUT_MARK: f32 = 48.0;

fn about_head(ui: &mut Ui) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(ABOUT_MARK), Sense::hover());
        logo(ui.painter(), r);
        ui.add_space(8.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            heading(ui, "NetScan", HEADING);
            muted(
                ui,
                &format!(
                    "Version {}  \u{00b7}  a network scanner for Windows",
                    env!("CARGO_PKG_VERSION")
                ),
            );
        });
    });
}

/// What to paste into a problem report: the version and the size of the network, nothing that
/// names a file, drive or folder.
fn report_details(known: usize) -> String {
    format!(
        "NetScan {}\n{} {}\n{known} devices known\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
    )
}

/// How it stands with updates, and the one thing to do about it.
/// What the update card and the note in the status bar say about the update.
pub(super) struct UpdateView {
    pub glyph: char,
    pub colour: Color32,
    pub title: String,
    pub more: String,
    pub action: Option<(char, &'static str, Cmd)>,
}

pub(super) fn update_view(status: &Status, can_install: bool) -> UpdateView {
    let here = format!("NetScan {}", env!("CARGO_PKG_VERSION"));
    let (glyph, colour, title, more) = match status {
        Status::Idle => (ic::SYNC, pal::accent(), "Not checked yet".to_owned(), here),
        Status::Checking => (ic::SYNC, pal::accent(), "Checking\u{2026}".to_owned(), here),
        Status::UpToDate => (
            ic::ONLINE,
            pal::green(),
            "You have the newest version".to_owned(),
            here,
        ),
        Status::Available(v) => (
            ic::DOWNLOAD,
            pal::accent(),
            format!("{v} is available"),
            format!("You have {here}"),
        ),
        Status::Downloading(v) => (
            ic::DOWNLOAD,
            pal::accent(),
            format!("Downloading {v}"),
            "NetScan restarts to install it".to_owned(),
        ),
        Status::Ready(v, _) => (
            ic::ONLINE,
            pal::green(),
            format!("{v} is ready"),
            "Or it installs when you close NetScan".to_owned(),
        ),
        Status::Failed(e) => (
            ic::WARN,
            pal::dark_amber(),
            "That didn't work".to_owned(),
            e.clone(),
        ),
    };
    let action = match status {
        Status::Available(_) if can_install => {
            Some((ic::DOWNLOAD, "Update now", Cmd::DownloadUpdate))
        }
        Status::Available(_) => Some((ic::OPEN, "Open the download page", Cmd::DownloadUpdate)),
        Status::Ready(..) => Some((ic::SYNC, "Install now", Cmd::InstallUpdate)),
        Status::Checking | Status::Downloading(_) => None,
        Status::Failed(_) => Some((ic::SYNC, "Try again", Cmd::CheckUpdate)),
        _ => Some((ic::SYNC, "Check now", Cmd::CheckUpdate)),
    };
    UpdateView {
        glyph,
        colour,
        title,
        more,
        action,
    }
}

fn update_card(ui: &mut Ui, can_install: bool, cmds: &mut Vec<Cmd>) {
    let status = update::status();
    let UpdateView {
        glyph,
        colour,
        title,
        more,
        action,
    } = update_view(&status, can_install);
    let downloading = matches!(status, Status::Downloading(_));
    const MEDAL: f32 = 42.0;
    let height = MEDAL + 8.0;
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), height),
        egui::Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_min_height(height);
            medal(ui, glyph, colour, MEDAL);
            let words = pos2(ui.cursor().min.x + 4.0, ui.max_rect().center().y);
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                match action {
                    Some((glyph, text, cmd)) => {
                        if button(ui, Some(glyph), text, Look::Primary).clicked() {
                            cmds.push(cmd);
                        }
                    }
                    None if downloading => {}
                    None => {
                        ui.spinner();
                    }
                }
                let room = ui.min_rect().min.x - words.x - 12.0;
                one_line(
                    ui.painter(),
                    words - vec2(0.0, 9.0),
                    &title,
                    bold(0.0),
                    pal::text(),
                    room,
                );
                one_line(
                    ui.painter(),
                    words + vec2(0.0, 10.0),
                    &more,
                    body(-2.0),
                    pal::faint(),
                    room,
                );
            });
        },
    );
    if downloading {
        ui.add_space(4.0);
        progress(ui, update::progress());
        // The bytes arrive without anyone asking the window to redraw.
        ui.ctx().request_repaint_after(Duration::from_millis(100));
    }
}

/// Going back to an earlier release. The list is fetched only when it is opened.
fn older_row(ui: &mut Ui, picked: &mut String, tests: bool, can_install: bool, live: bool) {
    let older = update::older();
    row(
        ui,
        "Install another version",
        "Older ones lack later fixes and may ignore newer settings",
        |ui| {
            let (glyph, text) = if can_install {
                (ic::DOWNLOAD, "Install")
            } else {
                (ic::OPEN, "Open page")
            };
            let chosen = !picked.is_empty();
            let clicked = ui
                .add_enabled_ui(chosen, |ui| {
                    button(ui, Some(glyph), text, Look::Secondary).clicked()
                })
                .inner;
            if clicked && can_install {
                update::download_version(ui.ctx().clone(), picked.clone());
            } else if clicked {
                win::open(&update::version_page(picked));
            }
            let shown = if chosen { picked.as_str() } else { "Choose" };
            let list = egui::ComboBox::from_id_salt("older")
                .width(OLDER_WIDTH)
                .selected_text(shown)
                .show_ui(ui, |ui| match &older {
                    update::Older::Unasked | update::Older::Asking => {
                        ui.label("Looking\u{2026}");
                    }
                    update::Older::Failed(e) => {
                        ui.label(e);
                    }
                    update::Older::Known(list) => {
                        let mut any = false;
                        for r in list.iter().filter(|r| tests || !r.test) {
                            ui.selectable_value(picked, r.tag.clone(), &r.tag);
                            any = true;
                        }
                        if !any {
                            ui.label("No earlier version");
                        }
                    }
                });
            // Asked when it is opened, and again after a failure.
            let ask = matches!(older, update::Older::Unasked) && list.inner.is_some()
                || matches!(older, update::Older::Failed(_)) && list.response.clicked();
            if ask && live {
                update::list_older(ui.ctx().clone());
            }
        },
    );
}

/// The box that looks for a setting; only its icon where the side list is small.
fn find_box(ui: &mut Ui, set: &mut Settings, cmds: &mut Vec<Cmd>) {
    if ui.available_width() < ICONS_ONLY {
        if nav(
            ui,
            ic::SEARCH,
            "Find a setting (Ctrl+F)",
            Tail::Nothing,
            false,
            None,
        ) {
            cmds.push(Cmd::Side);
            set.find_focus = true;
        }
        return;
    }
    let id = egui::Id::unique("find a setting");
    if std::mem::take(&mut set.find_focus) {
        ui.memory_mut(|m| m.request_focus(id));
    }
    let entered = search_field(ui, &mut set.find, "Find a setting", id).lost_focus()
        && ui.input(|i| i.key_pressed(Key::Enter));
    if entered
        && !set.find.trim().is_empty()
        && let Some(first) = look_for(&set.find).first()
    {
        go_to(ui, set, *first);
    }
}

fn go_to(ui: &Ui, set: &mut Settings, (page, title): (Page, &str)) {
    set.page = page;
    set.find.clear();
    mark_found(ui.ctx(), title);
}

/// The settings that were found, in place of a page.
fn findings(ui: &mut Ui, main: Rect, set: &mut Settings) {
    let list = look_for(&set.find);
    ui.scope_builder(
        egui::UiBuilder::new().max_rect(main.shrink2(vec2(24.0, 2.0))),
        |ui| {
            ScrollArea::vertical()
                .id_salt("findings")
                .auto_shrink(false)
                .show(ui, |ui| {
                    page_column(ui, |ui| {
                        ui.add_space(18.0);
                        heading(ui, "Settings", HEADING);
                        muted(
                            ui,
                            if list.is_empty() {
                                "Nothing found"
                            } else {
                                "Enter opens the first one"
                            },
                        );
                        ui.add_space(8.0);
                        if list.is_empty() {
                            return;
                        }
                        group(ui, |ui| {
                            for found in list {
                                row(ui, found.1, PAGES[found.0 as usize].2, |ui| {
                                    if ui.button("Show").clicked() {
                                        go_to(ui, set, found);
                                    }
                                });
                            }
                        });
                    });
                });
        },
    );
}

/// Widest a settings page gets, so rows stay easy to follow on a wide window.
const PAGE_WIDTH: f32 = 860.0;

/// The last test, the way the page shows it.
fn speed_status(status: &speedtest::Status) -> String {
    use speedtest::Status;
    let at = |t: &u64| win::stamp(*t).map_or(String::new(), |(_, time)| format!("{time}: "));
    match status {
        Status::Idle => "None yet in this session".into(),
        Status::Testing => "Testing...".into(),
        Status::Done(t, s) => format!("{}{}", at(t), s.text()),
        Status::Failed(t, why) => format!("{}Failed: {why}", at(t)),
        Status::Skipped(t, why) => format!("{}Skipped: {why}", at(t)),
    }
}

/// Space to the left of a page so that it sits in the middle of `room`.
/// Bytes as KB, MB or GB.
fn size_text(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    match bytes as f64 {
        b if b < KB * KB => format!("{:.0} KB", (b / KB).ceil()),
        b if b < KB * KB * KB => format!("{:.1} MB", b / KB / KB),
        b => format!("{:.1} GB", b / KB / KB / KB),
    }
}

fn page_inset(room: f32) -> f32 {
    ((room - PAGE_WIDTH) / 2.0).max(0.0)
}

/// A page column no wider than [`PAGE_WIDTH`], centred when there is room to spare. The
/// scroll bar stays at the panel's edge.
fn page_column(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let room = ui.available_width();
    let at = ui.cursor().min + vec2(page_inset(room), 0.0);
    let size = vec2(room.min(PAGE_WIDTH), ui.available_height());
    ui.scope_builder(
        egui::UiBuilder::new().max_rect(Rect::from_min_size(at, size)),
        |ui| {
            ui.set_width(size.x);
            add(ui);
        },
    );
}

/// Every column with a toggle, in their order; dragged by the grip to move.
fn column_list(ui: &mut Ui, cols: &mut Vec<store::ColumnSetup>) -> bool {
    const HEIGHT: f32 = 38.0;
    let mut dirty = false;
    let mut rows = Vec::with_capacity(cols.len());
    let mut moving = None;
    for k in 0..cols.len() {
        divider(ui);
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::drag());
        let title = cols[k].col.title();
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ListItem, true, title));
        let held = resp.dragged() || resp.drag_stopped();
        if held {
            moving = Some((k, resp.drag_stopped()));
        }
        let resp = resp.on_hover_cursor(if held {
            CursorIcon::Grabbing
        } else {
            CursorIcon::Grab
        });
        if resp.hovered() || held {
            ui.painter()
                .rect_filled(r.shrink2(vec2(0.0, 2.0)), R_WIDGET, pal::hover());
        }
        let p = ui.painter();
        icon_at(
            p,
            pos2(r.min.x + 12.0, r.center().y),
            ic::GRIP,
            13.0,
            pal::faint(),
        );
        let colour = if cols[k].shown {
            pal::text()
        } else {
            pal::muted()
        };
        p.text(
            pos2(r.min.x + 32.0, r.center().y),
            Align2::LEFT_CENTER,
            title,
            body(0.0),
            colour,
        );
        let place = Rect::from_min_max(pos2(r.max.x - 60.0, r.min.y), r.max);
        let mut right = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(place)
                .layout(egui::Layout::right_to_left(Align::Center)),
        );
        let mut on = cols[k].shown;
        if toggle(&mut right, &mut on, title) {
            dirty |= store::show_column(cols, k, on);
        }
        rows.push(r);
    }
    let Some((from, dropped)) = moving else {
        return dirty;
    };
    let Some(at) = ui.ctx().pointer_interact_pos() else {
        return dirty;
    };
    let before = rows.iter().position(|r| at.y < r.center().y);
    let y = before.map_or_else(|| rows.last().map_or(0.0, |r| r.max.y), |b| rows[b].min.y);
    let x = rows
        .first()
        .map_or(ui.max_rect().x_range(), |r| r.x_range());
    ui.painter().hline(x, y, Stroke::new(2.0, pal::accent()));
    if dropped
        && before != Some(from)
        && before != Some(from + 1)
        && !(before.is_none() && from + 1 == cols.len())
    {
        store::move_column(cols, from, before);
        dirty = true;
    }
    dirty
}

/// Words that pick devices by their own text or name; applies as it is typed.
fn tag_field(ui: &mut Ui, text: &mut String, hint: &str) -> bool {
    ui.add(
        TextEdit::singleline(text)
            .desired_width(220.0)
            .hint_text(hint),
    )
    .changed()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wide_page_is_centred_and_a_narrow_one_starts_at_the_edge() {
        assert_eq!(page_inset(PAGE_WIDTH + 400.0), 200.0);
        assert_eq!(page_inset(PAGE_WIDTH), 0.0);
        assert_eq!(page_inset(500.0), 0.0);
    }

    #[test]
    fn log_sizes_are_written_in_the_largest_fitting_unit() {
        assert_eq!(size_text(0), "0 KB");
        assert_eq!(size_text(1), "1 KB");
        assert_eq!(size_text(5 * 1024 * 1024 + 512 * 1024), "5.5 MB");
        assert_eq!(size_text(3 << 30), "3.0 GB");
    }

    #[test]
    fn a_setting_is_found_by_its_name_or_its_page() {
        // The setting comes before its key.
        assert!(
            look_for("COMPACT") == [(Page::List, "Compact list"), (Page::Keys, "Compact list")]
        );
        assert!(look_for("bar status") == [(Page::List, "Status bar")]);
        assert!(look_for("updates").iter().all(|f| f.0 == Page::Updates));
        assert!(look_for("no such setting").is_empty());
        assert!(look_for("see-through") == [(Page::Appearance, "See-through")]);
    }

    #[test]
    fn keys_are_found_on_the_shortcuts_page() {
        assert!(look_for("fit columns") == [(Page::Keys, "Fit columns")]);
        assert!(
            look_for("shortcuts").len() == KEYS.iter().filter(|(_, key)| !key.is_empty()).count()
        );
        assert!(
            KEYS[0].1.is_empty(),
            "the keys start with the name of a group"
        );
    }

    #[test]
    fn pages_come_in_the_shared_order() {
        let names: Vec<&str> = PAGES.iter().map(|p| p.2).collect();
        let at = |name| names.iter().position(|n| *n == name).unwrap_or(usize::MAX);
        let shared = [
            "General",
            "Appearance",
            "List",
            "Shortcuts",
            "Backup and files",
            "Updates",
            "About",
        ];
        assert!(shared.windows(2).all(|w| at(w[0]) < at(w[1])), "{names:?}");
        assert_eq!(
            (at("General"), at("Appearance"), at("About")),
            (0, 1, names.len() - 1)
        );
        assert_eq!(at("Backup and files") + 1, at("Updates"));
    }

    #[test]
    fn every_setting_that_can_be_found_is_on_a_page() {
        let bare = |t: &str| t.split_whitespace().collect::<String>();
        let code = bare(include_str!("settings.rs"));
        for (i, (page, titles)) in TITLES.iter().enumerate() {
            assert!(
                *page as usize == i
                    && PAGES[i].0 == *page
                    && (!titles.is_empty() || *page == Page::Keys)
            );
            for title in *titles {
                let as_row = bare(&format!("(ui, \"{title}\","));
                let as_heading = bare(&format!("section(ui, \"{title}\")"));
                assert!(
                    code.contains(&as_row) || code.contains(&as_heading),
                    "{title}"
                );
            }
        }
        assert!(
            TITLES
                .iter()
                .any(|(_, t)| t.contains(&super::super::COLUMNS_TITLE)),
            "the column menu leads to a setting"
        );
    }
}
