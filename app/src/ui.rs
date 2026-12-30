//! The window.

use crate::engine::{self, Order, Shared, State};
use crate::net::{self, Adapter, Mac};
use crate::problems::Accepted;
use crate::store::{self, Col, Config, Device, Sample};
use crate::update::{self, Status};
use crate::{export, win};
use eframe::egui::{
    self, Align, Align2, Button, Color32, CursorIcon, Event, FontData, FontDefinitions, FontFamily,
    FontId, Key, KeyboardShortcut, Modifiers, Painter, Pos2, Rect, Response, RichText, ScrollArea,
    Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2, ViewportCommand, pos2, vec2,
};
use std::cmp::Ordering;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

/// The smallest window.
pub const LEAST: [f32; 2] = [760.0, 420.0];

mod device;
mod find;
mod map;
mod mini;
mod pal;
mod route;
mod settings;
#[cfg(feature = "installer")]
pub mod setup;
mod table;
mod tags;
mod top;
mod widgets;

use device::Properties;
use settings::{Page, Settings};
use top::Show;
use widgets::{HEADING, R_MENU, R_WIDGET, R_WINDOW, body, bold, star, tile};

/// The setting the columns are chosen with; their menu leads there.
const COLUMNS_TITLE: &str = "Columns and their order";

type RowKey = (Mac, u32);

struct Row {
    dev: Device,
    cells: Vec<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Cmd {
    Start,
    Stop,
    Save,
    SaveAll,
    Copy,
    CopyIp,
    CopyMac,
    SelectAll,
    SelectNone,
    Find,
    Report,
    ReportSelected,
    Properties,
    Route,
    Browser,
    Ssh,
    Wake,
    Forget,
    Options,
    Columns,
    AutoSize,
    About,
    CheckUpdate,
    DownloadUpdate,
    InstallUpdate,
    Watch,
    WatchMac,
    WatchIp,
    Star,
    Mini,
    Map,
    Side,
    Compact,
    Bigger,
    Smaller,
    UsualSize,
    Seen,
    AllSeen,
    Accept,
    UnacceptAll,
    /// The tag at this place, for the picked devices.
    ToggleTag(usize),
    /// Gives the picked devices an icon; `None` goes back to the guessed one.
    SetIcon(Option<&'static str>),
    NewTag,
    ManageTags,
    Exit,
}

struct Shot {
    file: PathBuf,
    frames: u32,
    since: Instant,
    taken: bool,
    open: Option<String>,
}

pub struct App {
    s: Arc<Shared>,
    cfg: Config,
    rows: Vec<Row>,
    built: Option<u64>,
    selected: HashSet<RowKey>,
    anchor: Option<RowKey>,
    cursor: Option<RowKey>,
    scroll_to_cursor: bool,
    auto_size: bool,
    properties: Option<Properties>,
    route: Option<route::RouteWindow>,
    map: Option<map::MapWindow>,
    /// The network's name being typed in the corner; true until the box has the keyboard.
    renaming: Option<(String, bool)>,
    /// The last "yes, that map is this network's", so it isn't asked again.
    confirmed_site: Option<(crate::map::site::Network, String)>,
    new_tag: Option<tags::NewTag>,
    settings: Option<Settings>,
    show: Show,
    /// How many devices each filter has.
    counts: [usize; Show::EVERY.len()],
    find_focus: bool,
    find: String,
    note: String,
    hidden: bool,
    /// Windows started NetScan, so the tray icon shows whatever the settings say.
    at_startup: bool,
    /// The window still has to go to the tray it starts in.
    start_hidden: bool,
    /// The look has changed and is applied with the next frame.
    repaint_look: bool,
    /// Whether Windows is light or dark.
    system: Option<egui::Theme>,
    /// The size the smallest window was set for.
    zoom: f32,
    /// Part of a step of the wheel.
    wheel: f32,
    mini: Option<Arc<mini::Mini>>,
    /// Settings someone changed in the file.
    edited: mpsc::Receiver<Config>,
    shot: Option<Shot>,
    /// Read when the network corner is clicked, for its menu.
    adapters: Vec<Adapter>,
}

fn compare(a: &Device, b: &Device, col: Col) -> Ordering {
    let text = |d: &Device| d.cell(col).to_lowercase();
    match col {
        Col::Ip => Ordering::Equal,
        Col::First => a.first.cmp(&b.first),
        Col::Last => a.last.cmp(&b.last),
        Col::Count => a.count.cmp(&b.count),
        Col::Active => b.active.cmp(&a.active),
        Col::Ping => a
            .last_ping()
            .unwrap_or(u32::MAX)
            .cmp(&b.last_ping().unwrap_or(u32::MAX)),
        Col::Reliability | Col::History => a
            .reliability()
            .unwrap_or(usize::MAX)
            .cmp(&b.reliability().unwrap_or(usize::MAX)),
        _ => {
            // Empty cells go last.
            let (x, y) = (text(a), text(b));
            x.is_empty().cmp(&y.is_empty()).then(x.cmp(&y))
        }
    }
}

/// The devices the list shows, in order.
pub fn visible(st: &State, cfg: &Config) -> Vec<Device> {
    let (lo, hi) = st.range;
    let mut v: Vec<Device> = st
        .devices
        .iter()
        .filter(|d| {
            let here = match &st.viewing {
                Some(v) => d.nets.iter().any(|n| v.keys.contains(n)),
                None => (lo..=hi).contains(&d.ip) && st.on_site(d),
            };
            here && (d.active || !cfg.only_active)
        })
        .cloned()
        .map(|mut d| {
            d.tags = crate::tags::names_of(&cfg.tags, &d.mac);
            d.icon = crate::icons::chosen(&cfg.icons, &d.mac).map(|c| c.glyph);
            d
        })
        .collect();
    v.sort_by(|a, b| {
        let o = compare(a, b, cfg.sort).then(a.ip.cmp(&b.ip));
        if cfg.sort_desc { o.reverse() } else { o }
    });
    v
}

fn look(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let dir = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| "C:\\Windows".into())
        .join("Fonts");
    if let Ok(bytes) = std::fs::read(dir.join("segoeui.ttf")) {
        fonts
            .font_data
            .insert("segoe".into(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "segoe".into());
    }
    let mut bold = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    if let Ok(bytes) = std::fs::read(dir.join("seguisb.ttf")) {
        fonts.font_data.insert(
            "segoe-semibold".into(),
            Arc::new(FontData::from_owned(bytes)),
        );
        bold.insert(0, "segoe-semibold".into());
    }
    let mut icons = bold.clone();
    fonts
        .families
        .insert(FontFamily::Name("semibold".into()), bold);
    // Windows 11 has the first, Windows 10 only the second; both use the same numbers.
    if let Some(bytes) = ["SegoeIcons.ttf", "segmdl2.ttf"]
        .iter()
        .find_map(|f| std::fs::read(dir.join(f)).ok())
    {
        fonts
            .font_data
            .insert("icons".into(), Arc::new(FontData::from_owned(bytes)));
        icons.insert(0, "icons".into());
    }
    fonts
        .families
        .insert(FontFamily::Name("icons".into()), icons);
    ctx.set_fonts(fonts);
    // These keys change the text of the list instead.
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    ctx.all_styles_mut(|st| {
        st.spacing.scroll = egui::style::ScrollStyle::thin();
        st.spacing.scroll.content_margin = egui::Margin::ZERO;
        st.spacing.scroll.bar_inner_margin = 0.0;
        st.spacing.scroll.bar_width = 9.0;
        st.spacing.scroll.fade.strength = 0.0;
        st.spacing.item_spacing = vec2(8.0, 6.0);
        st.spacing.button_padding = vec2(12.0, 5.0);
        st.spacing.interact_size = vec2(36.0, 30.0);
        st.spacing.menu_margin = egui::Margin::same(8);
        st.spacing.window_margin = egui::Margin::same(18);
        st.interaction.selectable_labels = false;
        st.animation_time = 0.0;
    });
}

/// Applies the look of the settings. A picture has no desktop behind it, so it gets no glass.
fn use_look(ctx: &egui::Context, cfg: &Config, picture: bool) {
    let dark = match cfg.theme {
        store::Theme::System => ctx.system_theme() == Some(egui::Theme::Dark),
        theme => theme == store::Theme::Dark,
    };
    let glass = !picture && win::glass(cfg.glass, dark);
    pal::set(cfg, dark, glass);
    ctx.set_zoom_factor(f32::from(cfg.size) / 100.0);
    ctx.set_theme(if dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    });
    paint(ctx);
}

/// Tells when someone else changes the settings file.
fn watch_settings(ctx: egui::Context, tell: mpsc::Sender<Config>) {
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(1));
            if let Some(c) = store::edited_config() {
                if tell.send(c).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        }
    });
}

/// Colours of egui's own parts, for the light or the dark look.
fn paint(ctx: &egui::Context) {
    ctx.all_styles_mut(|st| {
        use egui::TextStyle::{Body, Button, Heading, Monospace, Small};
        for (style, font) in [
            (Body, body(0.0)),
            (Button, body(0.0)),
            (Small, body(-2.0)),
            (Heading, bold(HEADING)),
            (Monospace, FontId::monospace(pal::size() - 0.5)),
        ] {
            st.text_styles.insert(style, font);
        }
        st.visuals = if pal::is_dark() {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        let v = &mut st.visuals;
        v.panel_fill = Color32::TRANSPARENT;
        v.window_fill = pal::solid();
        v.window_stroke = Stroke::new(1.0, pal::line());
        v.window_corner_radius = R_WINDOW.into();
        v.menu_corner_radius = R_MENU.into();
        let shadow = |down, blur| egui::Shadow {
            offset: [0, down],
            blur,
            spread: 0,
            color: Color32::from_black_alpha(90),
        };
        v.window_shadow = shadow(10, 32);
        v.popup_shadow = shadow(6, 22);
        v.extreme_bg_color = pal::field();
        v.text_edit_bg_color = Some(pal::field());
        v.faint_bg_color = pal::row_striped();
        v.override_text_color = Some(pal::text());
        v.selection.bg_fill = pal::alpha(pal::accent(), 110);
        v.selection.stroke = Stroke::new(1.0, pal::text());
        v.hyperlink_color = pal::blue();
        v.slider_trailing_fill = true;
        let w = &mut v.widgets;
        w.noninteractive.bg_stroke = Stroke::new(1.0, pal::line());
        for (state, fill, edge) in [
            (&mut w.inactive, pal::button(), pal::line()),
            (&mut w.hovered, pal::hover(), pal::accent_edge()),
            (&mut w.active, pal::accent_soft(), pal::accent()),
            (&mut w.open, pal::hover(), pal::accent_edge()),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::new(1.0, edge);
            state.corner_radius = R_WIDGET.into();
            state.expansion = 0.0;
        }
    });
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        s: Arc<Shared>,
        shot: Option<PathBuf>,
        open: Option<String>,
        typed: Option<String>,
        at_startup: bool,
    ) -> Self {
        look(&cc.egui_ctx);
        let _ = s.ctx.set(cc.egui_ctx.clone());
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(RawWindowHandle::Win32(h)) = cc.window_handle().map(|h| h.as_raw()) {
            win::set_main_window(h.hwnd.get());
        }
        let cfg = s.config().clone();
        use_look(&cc.egui_ctx, &cfg, shot.is_some());
        let (tell, edited) = mpsc::channel();
        let start_hidden = shot.is_none() && (at_startup || (cfg.tray && cfg.start_in_tray));
        if shot.is_none() {
            win::start_tray(&s);
            win::tray_show(cfg.tray || at_startup);
            win::update_startup_command();
            if start_hidden {
                // Once minimized it goes to the tray (see `logic`), and the tray icon brings it back.
                cc.egui_ctx
                    .send_viewport_cmd(ViewportCommand::Minimized(true));
            }
            watch_settings(cc.egui_ctx.clone(), tell);
            let shared = s.clone();
            update::start(cc.egui_ctx.clone(), move || {
                let cfg = shared.config().clone();
                (cfg.auto_update && store::update_check_due()).then(|| update::Source::of(&cfg))
            });
        } else {
            // Never hangs a check, whatever happens.
            std::thread::spawn(|| {
                std::thread::sleep(Duration::from_secs(40));
                std::process::exit(2);
            });
        }
        let mut app = App {
            s,
            cfg,
            rows: Vec::new(),
            built: None,
            selected: HashSet::new(),
            anchor: None,
            cursor: None,
            scroll_to_cursor: false,
            auto_size: false,
            properties: None,
            route: None,
            map: None,
            renaming: None,
            confirmed_site: None,
            new_tag: None,
            settings: None,
            show: Show::All,
            counts: [0; Show::EVERY.len()],
            find_focus: false,
            find: typed.unwrap_or_default(),
            note: String::new(),
            hidden: false,
            at_startup,
            start_hidden,
            zoom: 1.0,
            wheel: 0.0,
            mini: None,
            repaint_look: false,
            system: cc.egui_ctx.system_theme(),
            edited,
            adapters: Vec::new(),
            shot: shot.map(|file| Shot {
                file,
                frames: 0,
                since: Instant::now(),
                taken: false,
                open,
            }),
        };
        // `--open` shows one dialog in the picture of a check.
        match app.shot.as_ref().and_then(|s| s.open.as_deref()) {
            Some("options") => app.run(&cc.egui_ctx, Cmd::Options),
            Some("scanning") => app.open_settings(Page::Scanning),
            Some("notifications") => app.open_settings(Page::Notifications),
            Some("columns") => app.run(&cc.egui_ctx, Cmd::Columns),
            Some("find") => app.run(&cc.egui_ctx, Cmd::Find),
            Some("look") => app.open_settings(Page::Appearance),
            Some("list") => app.open_settings(Page::List),
            Some("updates") => app.open_settings(Page::Updates),
            Some("shortcuts") => app.open_settings(Page::Keys),
            Some("files") => app.open_settings(Page::Files),
            Some("tags") => app.open_settings(Page::Tags),
            Some("log") => app.open_settings(Page::Log),
            Some("setting") => {
                app.open_settings(Page::General);
                if let Some(set) = &mut app.settings {
                    set.find = std::mem::take(&mut app.find);
                }
            }
            Some("watch") => app.run(&cc.egui_ctx, Cmd::Watch),
            Some("about") => app.run(&cc.egui_ctx, Cmd::About),
            Some("mini") => app.run(&cc.egui_ctx, Cmd::Mini),
            Some("map") => app.open_map(),
            Some("mapselect") => {
                app.open_map();
                app.map_select();
            }
            Some("maptree") => {
                app.open_map();
                app.map_hierarchy();
            }
            Some("newtag") => {
                app.rebuild();
                app.select_only(0);
                app.ask_new_tag();
            }
            Some("new") => app.show = Show::New,
            Some("issues" | "problems") => app.show = Show::Problems,
            Some("issue" | "problem") => {
                let d = app
                    .s
                    .state()
                    .devices
                    .iter()
                    .find(|d| d.problem.is_some())
                    .cloned();
                if let Some(d) = d {
                    app.properties = Some(Properties::new(&d, &app.s, &cc.egui_ctx));
                }
            }
            Some("route") => app.open_route(&cc.egui_ctx, net::parse_ip("203.0.113.9")),
            _ => {}
        }
        app
    }

    fn set_icon(&mut self, macs: &[net::Mac], key: Option<&str>) {
        crate::icons::set(&mut self.cfg.icons, macs, key);
        self.push();
    }

    /// Passes changed settings on to the scanner.
    fn push(&mut self) {
        // The small window notes itself where it is.
        self.cfg.mini_at = self.s.config().mini_at.or(self.cfg.mini_at);
        let before = update::Source::of(&self.s.config());
        if before != update::Source::of(&self.cfg) {
            update::forget();
        }
        *self.s.config() = self.cfg.clone();
        self.built = None;
        self.repaint_look = true;
        if self.s.live {
            let _ = store::save_config(&self.cfg);
            win::tray_show(self.cfg.tray || self.at_startup);
        }
    }

    fn rebuild(&mut self) {
        let g = self.s.generation.load(std::sync::atomic::Ordering::Relaxed);
        if self.built == Some(g) {
            return;
        }
        self.built = Some(g);
        let mut list = visible(&self.s.state(), &self.cfg);
        self.counts = Show::EVERY.map(|(show, _)| {
            list.iter()
                .filter(|d| show.takes(d, &self.cfg.watch))
                .count()
        });
        list.retain(|d| self.show.takes(d, &self.cfg.watch));
        self.rows = list
            .into_iter()
            .map(|dev| {
                let mut cells: Vec<String> = Col::ALL.iter().map(|c| dev.cell(*c)).collect();
                // Here the information is what's wrong, so it can be read and searched.
                // The whole text is too long for a cell: it is in the tooltip.
                if let (Show::Problems, Some(p)) = (self.show, &dev.problem) {
                    cells[Col::Info as usize] = p.kind.title().to_owned();
                }
                Row { cells, dev }
            })
            .collect();
        let query = find::Query::parse(&self.find);
        if !query.is_empty() {
            self.rows.retain(|r| query.matches(&r.cells));
        }
        if !self.selected.is_empty() {
            let here: HashSet<RowKey> = self.rows.iter().map(|r| r.dev.key()).collect();
            self.selected.retain(|k| here.contains(k));
        }
    }

    fn shown_cols(&self) -> Vec<Col> {
        self.cfg
            .columns
            .iter()
            .filter(|c| c.shown)
            .map(|c| c.col)
            .collect()
    }

    fn picked(&self) -> Vec<Device> {
        self.rows
            .iter()
            .filter(|r| self.selected.contains(&r.dev.key()))
            .map(|r| r.dev.clone())
            .collect()
    }

    fn index(&self, k: Option<RowKey>) -> Option<usize> {
        let k = k?;
        self.rows.iter().position(|r| r.dev.key() == k)
    }

    fn select_only(&mut self, i: usize) {
        let k = self.rows[i].dev.key();
        self.selected.clear();
        self.selected.insert(k);
        self.anchor = Some(k);
        self.cursor = Some(k);
    }

    fn select_range(&mut self, to: usize) {
        let from = self.index(self.anchor).unwrap_or(to);
        self.selected = self.rows[from.min(to)..=from.max(to)]
            .iter()
            .map(|r| r.dev.key())
            .collect();
        self.cursor = Some(self.rows[to].dev.key());
        if self.anchor.is_none() {
            self.anchor = self.cursor;
        }
    }

    fn click_row(&mut self, i: usize, m: Modifiers) {
        if m.shift {
            self.select_range(i);
        } else if m.command {
            let k = self.rows[i].dev.key();
            if !self.selected.remove(&k) {
                self.selected.insert(k);
            }
            self.anchor = Some(k);
            self.cursor = Some(k);
        } else {
            self.select_only(i);
        }
    }

    fn run(&mut self, ctx: &egui::Context, cmd: Cmd) {
        match cmd {
            Cmd::Start => self.s.order(Order::Scan),
            Cmd::Stop => self
                .s
                .stop
                .store(true, std::sync::atomic::Ordering::Relaxed),
            Cmd::Save => self.save(self.picked()),
            Cmd::SaveAll => self.save(self.rows.iter().map(|r| r.dev.clone()).collect()),
            Cmd::Copy => {
                let list = self.picked();
                if !list.is_empty() {
                    ctx.copy_text(export::tabbed(&list, &self.shown_cols(), false));
                }
            }
            Cmd::CopyIp | Cmd::CopyMac => {
                let col = if cmd == Cmd::CopyIp {
                    Col::Ip
                } else {
                    Col::Mac
                };
                let t: Vec<String> = self.picked().iter().map(|d| d.cell(col)).collect();
                if !t.is_empty() {
                    ctx.copy_text(t.join("\r\n"));
                }
            }
            Cmd::SelectAll => self.selected = self.rows.iter().map(|r| r.dev.key()).collect(),
            Cmd::SelectNone => self.selected.clear(),
            Cmd::Find => self.find_focus = true,
            Cmd::Report => self.report(self.rows.iter().map(|r| r.dev.clone()).collect()),
            Cmd::ReportSelected => self.report(self.picked()),
            Cmd::Properties => {
                let cur = self
                    .index(self.cursor)
                    .filter(|i| self.selected.contains(&self.rows[*i].dev.key()));
                let i = cur.or_else(|| {
                    self.rows
                        .iter()
                        .position(|r| self.selected.contains(&r.dev.key()))
                });
                if let Some(i) = i {
                    let d = self.rows[i].dev.clone();
                    self.mark_seen(|o| o.key() == d.key());
                    self.properties = Some(Properties::new(&d, &self.s, ctx));
                }
            }
            Cmd::Route => {
                let ip = self.picked().first().map(|d| d.ip);
                self.open_route(ctx, ip);
            }
            Cmd::Browser => {
                if let Some(d) = self.picked().first() {
                    win::open(&format!("http://{}/", net::ip_str(d.ip)));
                }
            }
            Cmd::Ssh => self.open_ssh(),
            Cmd::Wake => self.wake(),
            Cmd::Forget => {
                let gone = std::mem::take(&mut self.selected);
                self.s
                    .state()
                    .devices
                    .retain(|d| d.active || !gone.contains(&d.key()));
                self.s.changed();
                self.s.save();
            }
            Cmd::Options => self.open_settings(Page::General),
            Cmd::Columns => {
                self.open_settings(Page::List);
                widgets::mark_found(ctx, COLUMNS_TITLE);
            }
            Cmd::AutoSize => self.auto_size = true,
            Cmd::About => self.open_settings(Page::About),
            Cmd::Watch => self.open_settings(Page::Watch),
            Cmd::WatchMac | Cmd::WatchIp => {
                let col = if cmd == Cmd::WatchIp {
                    Col::Ip
                } else {
                    Col::Mac
                };
                let list: Vec<String> = self.picked().iter().map(|d| d.cell(col)).collect();
                // Off only when every one of them is already on.
                if list.iter().all(|a| self.cfg.watch.contains(a)) {
                    self.cfg.watch.retain(|a| !list.contains(a));
                } else {
                    for a in list {
                        if !self.cfg.watch.contains(&a) {
                            self.cfg.watch.push(a);
                        }
                    }
                }
                self.push();
            }
            Cmd::Star => {
                for d in self.picked() {
                    self.toggle_watch(&d);
                }
            }
            Cmd::Mini => self.toggle_mini(ctx),
            Cmd::Map => self.open_map(),
            Cmd::Compact => {
                self.cfg.compact = !self.cfg.compact;
                self.push();
            }
            Cmd::Bigger => self.set_text_size(self.cfg.text_size + 0.5),
            Cmd::Smaller => self.set_text_size(self.cfg.text_size - 0.5),
            Cmd::UsualSize => self.set_text_size(store::TEXT_SIZE),
            Cmd::Side => {
                self.cfg.side_small = !self.cfg.side_small;
                self.push();
            }
            Cmd::Seen => {
                let picked: HashSet<RowKey> = self.picked().iter().map(Device::key).collect();
                self.mark_seen(|d| picked.contains(&d.key()));
            }
            Cmd::AllSeen => self.mark_seen(|_| true),
            Cmd::Accept => self.accept_issues(),
            Cmd::ToggleTag(at) => self.toggle_tag(at),
            Cmd::SetIcon(key) => {
                let macs: Vec<_> = self.picked().iter().map(|d| d.mac).collect();
                self.set_icon(&macs, key);
            }
            Cmd::NewTag => self.ask_new_tag(),
            Cmd::ManageTags => self.open_settings(Page::Tags),
            Cmd::UnacceptAll => {
                self.cfg.accepted.clear();
                self.push();
                engine::recheck(&self.s);
            }
            Cmd::CheckUpdate => update::check_now(ctx.clone(), update::Source::of(&self.cfg)),
            Cmd::DownloadUpdate if update::can_install() => {
                update::download_now(ctx.clone(), update::Source::of(&self.cfg))
            }
            Cmd::DownloadUpdate => win::open(&update::releases_page()),
            Cmd::InstallUpdate => {
                update::relaunch();
                win::quit();
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            Cmd::Exit => {
                win::quit();
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    fn set_text_size(&mut self, size: f32) {
        self.cfg.text_size = size.clamp(*store::TEXT_SIZES.start(), *store::TEXT_SIZES.end());
        self.push();
    }

    /// The selected devices' issues are known and stay as they are.
    fn accept_issues(&mut self) {
        let mut any = false;
        for d in self.picked() {
            if let Some(p) = &d.problem {
                crate::problems::accept(&mut self.cfg.accepted, Accepted::of(&d, p.kind));
                any = true;
            }
        }
        if any {
            self.push();
            engine::recheck(&self.s);
        }
    }

    /// These devices are no longer new.
    fn mark_seen(&self, which: impl Fn(&Device) -> bool) {
        let mut any = false;
        for d in self
            .s
            .state()
            .devices
            .iter_mut()
            .filter(|d| d.fresh && which(d))
        {
            d.fresh = false;
            any = true;
        }
        if any {
            self.s.changed();
            self.s.save();
        }
    }

    /// Opens a terminal with SSH to the first picked device.
    fn open_ssh(&mut self) {
        let Some(d) = self.picked().into_iter().next() else {
            return;
        };
        // The port a server was found on, else the usual one.
        let port = d.ssh.unwrap_or(net::SSH_PORTS[0]);
        let opened = if self.s.demo {
            Ok(())
        } else {
            crate::ssh::open(d.ip, port)
        };
        if let Err(e) = opened {
            self.note = e.text().to_owned();
        }
    }

    /// Sends a Wake-on-LAN packet to each selected device.
    fn wake(&mut self) {
        let list = self.picked();
        let adapter = self.s.state().adapter.clone();
        let Some(adapter) = adapter.filter(|_| !list.is_empty()) else {
            return;
        };
        let sent = if self.s.demo {
            list.len()
        } else {
            list.iter().filter(|d| net::wake(&d.mac, &adapter)).count()
        };
        self.note = match (sent, list.len()) {
            (0, _) => "The wake-up could not be sent".to_owned(),
            (1, 1) => format!("Wake-up sent to {}", device::name_of(&list[0])),
            (n, _) => format!("Wake-up sent to {n} devices"),
        };
    }

    fn toggle_watch(&mut self, d: &Device) {
        let on = store::toggle_watch(&mut self.cfg.watch, d);
        let who = device::name_of(d);
        self.note = if !on {
            format!("{who} is no longer monitored")
        } else if self.cfg.alerts_on() {
            format!("Monitoring {who}")
        } else {
            format!("Monitoring {who}; alerts are off, see Settings > Monitored devices")
        };
        self.push();
    }

    fn save(&mut self, list: Vec<Device>) {
        if list.is_empty() {
            return;
        }
        let mut dlg = rfd::FileDialog::new()
            .set_title("Save devices")
            .set_file_name("devices");
        for (name, ext) in export::KINDS {
            dlg = dlg.add_filter(name, &[ext]);
        }
        if let Some(path) = dlg.save_file() {
            let kind = path
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            self.note =
                match std::fs::write(&path, export::render(&kind, &list, &self.shown_cols())) {
                    Ok(()) => format!("Saved {} item(s)", list.len()),
                    Err(e) => format!("Could not save: {e}"),
                };
        }
    }

    fn report(&mut self, list: Vec<Device>) {
        if list.is_empty() {
            return;
        }
        let path = std::env::temp_dir().join("network-devices.html");
        match std::fs::write(&path, export::render("html", &list, &self.shown_cols())) {
            Ok(()) => win::open(&path.to_string_lossy()),
            Err(e) => self.note = format!("Could not write the report: {e}"),
        }
    }

    fn keys(&mut self, ctx: &egui::Context, cmds: &mut Vec<Cmd>) {
        let dialog = self.properties.is_some()
            || self.settings.is_some()
            || self.route.is_some()
            || self.map.is_some()
            || self.new_tag.is_some();
        let hit = |m: Modifiers, k: Key| {
            ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k)))
        };
        if hit(Modifiers::NONE, Key::Escape)
            && self.renaming.take().is_none()
            && self.new_tag.take().is_none()
            && self.route.take().is_none()
            && !self.leave_map()
        {
            // What lies on top goes first.
            if let Some(p) = self.properties.as_mut().filter(|p| p.choosing_icon) {
                p.choosing_icon = false;
            } else if self.properties.is_none() {
                self.close_settings();
            } else if self.properties.take().is_some() {
                self.s.save(); // text that is still being typed
            }
            if !dialog && !self.find.is_empty() {
                self.find.clear();
                self.built = None;
            }
        }
        let ctrl = Modifiers::COMMAND;
        let ctrl_shift = Modifiers::COMMAND | Modifiers::SHIFT;
        let none = Modifiers::NONE;
        for (m, k, c) in [
            (none, Key::F5, Cmd::Start),
            (none, Key::F8, Cmd::Stop),
            (none, Key::F9, Cmd::Options),
            (ctrl, Key::Comma, Cmd::Options),
            (ctrl, Key::F, Cmd::Find),
            (ctrl_shift, Key::M, Cmd::Map),
            (ctrl, Key::M, Cmd::Mini),
            (ctrl, Key::S, Cmd::Save),
            (Modifiers::ALT, Key::Enter, Cmd::Properties),
            (ctrl, Key::E, Cmd::AutoSize),
            (ctrl, Key::L, Cmd::Compact),
            (ctrl, Key::Plus, Cmd::Bigger),
            (ctrl, Key::Equals, Cmd::Bigger),
            (ctrl, Key::Minus, Cmd::Smaller),
            (ctrl, Key::Num0, Cmd::UsualSize),
        ] {
            if !dialog && hit(m, k) {
                cmds.push(c);
            }
        }
        if hit(ctrl, Key::B) {
            cmds.push(Cmd::Side);
        }
        if dialog || ctx.text_edit_focused() {
            return;
        }
        for (m, k, c) in [
            (ctrl, Key::A, Cmd::SelectAll),
            (ctrl, Key::D, Cmd::SelectNone),
            (ctrl, Key::T, Cmd::Star),
            (ctrl, Key::G, Cmd::NewTag),
            (none, Key::Enter, Cmd::Properties),
            (none, Key::F2, Cmd::Properties),
        ] {
            if hit(m, k) {
                cmds.push(c);
            }
        }
        if ctx.input(|i| i.events.iter().any(|e| matches!(e, Event::Copy))) {
            cmds.push(Cmd::Copy);
        }
        let n = self.rows.len();
        if n == 0 {
            return;
        }
        let shift = ctx.input(|i| i.modifiers.shift);
        let step = |k| ctx.input(|i| i.num_presses(k)) as i64;
        let mv = step(Key::ArrowDown) - step(Key::ArrowUp)
            + 15 * (step(Key::PageDown) - step(Key::PageUp));
        let jump = if step(Key::Home) > 0 {
            Some(0)
        } else if step(Key::End) > 0 {
            Some(n - 1)
        } else if mv != 0 {
            Some(
                self.index(self.cursor)
                    .map_or(0, |i| (i as i64 + mv).clamp(0, n as i64 - 1) as usize),
            )
        } else {
            None
        };
        if let Some(i) = jump {
            if shift {
                self.select_range(i)
            } else {
                self.select_only(i)
            }
            self.scroll_to_cursor = true;
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        self.properties_dialog(ctx);
        self.route_dialog(ctx);
        self.new_tag_dialog(ctx);
    }

    /// Takes the picture for `--screenshot` once the list has settled.
    fn take_picture(&mut self, ctx: &egui::Context, busy: bool) {
        let Some(shot) = &mut self.shot else { return };
        shot.frames += 1;
        let waited = shot.since.elapsed();
        if shot.frames == 100 && shot.open.as_deref() == Some("properties") && self.rows.len() > 5 {
            self.auto_size = true;
            self.select_only(5);
            self.run(ctx, Cmd::Properties);
            ctx.request_repaint();
            return;
        }
        if !shot.taken && shot.frames >= 120 && (!busy || waited > Duration::from_secs(9)) {
            shot.taken = true;
            let file = shot.file.clone();
            ctx.request_screenshot(move |img| {
                let ok = write_png(&file, &img).is_ok();
                std::process::exit(!ok as i32);
            });
        }
        ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        ctx.request_repaint_after(Duration::from_millis(16));
    }
}

/// What the status bar needs, taken out of the lock once per frame.
struct Snap {
    scanning: bool,
    busy: bool,
    done: usize,
    total: usize,
    last_ms: Option<u64>,
    error: String,
    next_in: Option<u64>,
    network: String,
}

fn snap(st: &State) -> Snap {
    Snap {
        scanning: st.scanning,
        busy: st.scanning || st.naming > 0 || (st.scans == 0 && st.error.is_empty()),
        done: st.done,
        total: st.total,
        last_ms: st.last_ms,
        error: st.error.clone(),
        next_in: st.next.map(|n| {
            n.saturating_duration_since(Instant::now())
                .as_secs_f32()
                .ceil() as u64
        }),
        // Two spaces part the two lines of the corner.
        network: st.adapter.as_ref().map_or(String::new(), |a| {
            let address = format!("{}/{}", net::ip_str(a.ip), a.prefix);
            if st.site_name.is_empty() {
                format!("{}  {address}", a.name)
            } else {
                format!("{}  {} \u{b7} {address}", st.site_name, a.name)
            }
        }),
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.shot.is_some() {
            ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
            ctx.request_repaint_after(Duration::from_millis(16));
            return;
        }
        let system = ctx.system_theme();
        if std::mem::take(&mut self.repaint_look) | (system != self.system) {
            self.system = system;
            use_look(ctx, &self.cfg, false);
        }
        win::tidy_frame();
        if ctx.zoom_factor() != self.zoom {
            self.zoom = ctx.zoom_factor();
            ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(LEAST.into()));
        }
        if let Some(c) = self.edited.try_iter().last() {
            self.cfg = c;
            self.push();
            self.s.order(Order::Changed);
            self.reopen_settings();
            self.note = "Settings read again from the file".to_owned();
        }
        self.mini_wishes(ctx);
        // Asking for the download asked for the install too.
        if matches!(update::status(), Status::Ready(..)) {
            self.run(ctx, Cmd::InstallUpdate);
        }
        if ctx.input(|i| i.viewport().close_requested()) && self.cfg.tray && !win::quitting() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            win::hide_main();
        }
        self.hidden = ctx.input(|i| i.viewport().minimized == Some(true));
        if self.hidden && std::mem::take(&mut self.start_hidden) {
            win::hide_main();
        }
    }

    fn raw_input_hook(&mut self, _ctx: &egui::Context, input: &mut egui::RawInput) {
        // The pointer may happen to be where a picture is taken.
        if self.shot.is_some() {
            input
                .events
                .retain(|e| !matches!(e, Event::PointerMoved(_) | Event::PointerButton { .. }));
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        // The backdrop covers all of it, with more or less colour.
        [0.0; 4]
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.rebuild();
        let snap = snap(&self.s.state());
        let mut cmds = Vec::new();
        if self.shot.is_none() {
            self.keys(&ctx, &mut cmds);
            if let Some(r) = ctx.input(|i| i.viewport().inner_rect)
                && ctx.input(|i| {
                    i.viewport().maximized != Some(true) && i.viewport().minimized != Some(true)
                })
            {
                self.cfg.window = [r.width(), r.height()];
                self.s.config().window = self.cfg.window;
            }
        }
        let rect = ui.max_rect();
        let [bar, side, main] = layout(rect, self.cfg.side_small);
        let maximized = ctx.input(|i| i.viewport().maximized == Some(true));
        widgets::backdrop(ui.painter(), rect, if maximized { 0.0 } else { CORNER });
        title_bar(ui, bar);
        if self.settings.is_some() {
            self.settings_page(ui, side, main, &mut cmds);
        } else {
            self.side(ui, side, &mut cmds, &snap);
            if self.map_open() {
                self.map_page(ui, main);
            } else {
                self.content(ui, main, &mut cmds, &snap);
            }
        }
        widgets::resize_edges(&ctx, rect);
        self.mini_window(ui);
        self.dialogs(&ctx);
        for c in cmds {
            self.run(&ctx, c);
        }
        if snap.next_in.is_some() {
            ctx.request_repaint_after(Duration::from_secs(1)); // the countdown
        }
        self.take_picture(&ctx, snap.busy);
    }
}

/// The height of the title bar, as in the other apps (PowerToys proportions).
pub const TITLE_BAR_HEIGHT: f32 = 40.0;

/// The mark in the title bar and its distance from the left edge.
const TITLE_MARK: f32 = 20.0;
const TITLE_MARK_INSET: f32 = 12.0;
/// The gap between the mark and the name.
const TITLE_GAP: f32 = 8.0;

/// How round Windows 11 makes a window.
const CORNER: f32 = 8.0;

/// Where the title bar, the side list and the rest lie.
fn layout(all: Rect, small: bool) -> [Rect; 3] {
    const SIDE: f32 = 216.0;
    const SMALL: f32 = 64.0;
    let (top, split) = (
        all.min.y + TITLE_BAR_HEIGHT,
        all.min.x + if small { SMALL } else { SIDE },
    );
    [
        Rect::from_min_max(all.min, pos2(all.max.x, top)),
        Rect::from_min_max(
            pos2(all.min.x + 12.0, top),
            pos2(split - 8.0, all.max.y - 12.0),
        ),
        Rect::from_min_max(pos2(split + 4.0, top), all.max - vec2(12.0, 12.0)),
    ]
}

/// The title bar the other apps copy: the mark, the name, and the caption buttons.
fn title_bar(ui: &mut Ui, bar: Rect) {
    widgets::caption_buttons(ui, bar, CORNER);
    title_bar_mark(ui.painter(), bar);
    title_bar_name(ui.painter(), bar, "NetScan");
}

/// The app's mark, 20 points wide, in the left corner of a title bar.
fn title_bar_mark(p: &Painter, bar: Rect) {
    widgets::logo(
        p,
        Rect::from_center_size(
            pos2(
                bar.min.x + TITLE_MARK_INSET + TITLE_MARK / 2.0,
                bar.center().y,
            ),
            Vec2::splat(TITLE_MARK),
        ),
    );
}

/// The app's name, after the mark, in a title bar.
fn title_bar_name(p: &Painter, bar: Rect, name: &str) {
    p.text(
        pos2(
            bar.min.x + TITLE_MARK_INSET + TITLE_MARK + TITLE_GAP,
            bar.center().y,
        ),
        Align2::LEFT_CENTER,
        name,
        bold(-1.0),
        pal::text(),
    );
}

fn update_note(ui: &mut Ui, cmds: &mut Vec<Cmd>) {
    let status = update::status();
    if matches!(status, Status::Idle) {
        return;
    }
    let view = settings::update_view(&status, true);
    ui.separator();
    let icons = FontId::new(pal::size() - 1.0, FontFamily::Name("icons".into()));
    ui.label(
        RichText::new(view.glyph.to_string())
            .font(icons)
            .color(view.colour),
    );
    let label = ui.label(&view.title);
    if matches!(status, Status::Failed(_)) {
        label.on_hover_text(&view.more);
    }
    // Only an update that waits needs a button here; checking again is for the settings.
    let waiting = matches!(status, Status::Available(_) | Status::Ready(..));
    if let Some((_, text, cmd)) = view.action.filter(|_| waiting)
        && ui.link(text).clicked()
    {
        cmds.push(cmd);
    }
}

fn dialog<'a>(ctx: &egui::Context, title: &'a str) -> egui::Window<'a> {
    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .pivot(Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
}

fn write_png(
    file: &std::path::Path,
    img: &egui::ColorImage,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(d) = file.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(d)?;
    }
    let out = std::io::BufWriter::new(std::fs::File::create(file)?);
    let mut enc = png::Encoder::new(out, img.resolution()[0] as u32, img.resolution()[1] as u32);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let data: Vec<u8> = img
        .pixels()
        .iter()
        .flat_map(|p| [p.r(), p.g(), p.b()])
        .collect();
    enc.write_header()?.write_image_data(&data)?;
    Ok(())
}
