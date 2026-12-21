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
mod ssh;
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
    ssh: Option<ssh::SshAsk>,
    settings: Option<Settings>,
    show: Show,
    /// How many devices each filter has.
    counts: [usize; Show::EVERY.len()],
    find_focus: bool,
    find: String,
    note: String,
    hidden: bool,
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
        .filter(|d| (lo..=hi).contains(&d.ip) && (d.active || !cfg.only_active))
        .cloned()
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
        if shot.is_none() {
            win::start_tray(&s);
            win::tray_show(cfg.tray);
            if cfg.tray && cfg.start_in_tray {
                // A minimized window goes to the tray (see `logic`), and the tray icon brings it back.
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
            ssh: None,
            settings: None,
            show: Show::All,
            counts: [0; Show::EVERY.len()],
            find_focus: false,
            find: typed.unwrap_or_default(),
            note: String::new(),
            hidden: false,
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
            Some("maptree") => {
                app.open_map();
                app.map_hierarchy();
            }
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
            Some("ssh") => {
                let list = app.s.state().devices.clone();
                app.ask_ssh_first(&list);
            }
            _ => {}
        }
        app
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
            win::tray_show(self.cfg.tray);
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
            Cmd::Ssh => self.ask_ssh(),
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
            Cmd::UnacceptAll => {
                self.cfg.accepted.clear();
                self.push();
                engine::recheck(&self.s);
            }
            Cmd::CheckUpdate => update::check_now(ctx.clone(), update::Source::of(&self.cfg)),
            Cmd::DownloadUpdate if update::can_install(&update::Source::of(&self.cfg)) => {
                update::download_now(ctx.clone(), update::Source::of(&self.cfg))
            }
            Cmd::DownloadUpdate => win::open(&update::releases_page(&self.cfg.repository)),
            Cmd::InstallUpdate => {
                update::relaunch();
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            Cmd::Exit => ctx.send_viewport_cmd(ViewportCommand::Close),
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
            || self.ssh.is_some();
        let hit = |m: Modifiers, k: Key| {
            ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k)))
        };
        if hit(Modifiers::NONE, Key::Escape)
            && self.ssh.take().is_none()
            && self.route.take().is_none()
            && self.map.take().is_none()
        {
            // What lies on top goes first.
            if self.properties.is_none() {
                self.close_settings();
            }
            if self.properties.take().is_some() {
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

    fn table(&mut self, ui: &mut Ui, cmds: &mut Vec<Cmd>) {
        let z = Sizes::of(&self.cfg);
        let font = body(z.step);
        if self.auto_size {
            self.auto_size = false;
            for k in 0..self.cfg.columns.len() {
                self.fit(ui, k, &font);
            }
            self.push();
        }
        let shown: Vec<usize> = (0..self.cfg.columns.len())
            .filter(|i| self.cfg.columns[*i].shown)
            .collect();
        let total: f32 = shown
            .iter()
            .map(|i| self.cfg.columns[*i].width * z.wide)
            .sum();
        let full = ui.available_rect_before_wrap();
        let head = Rect::from_min_size(full.min, vec2(full.width(), z.head));
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        ui.allocate_rect(head, Sense::hover());

        let focused = ui.input(|i| i.viewport().focused.unwrap_or(true));
        let n = self.rows.len();
        let mut clicked: Option<(usize, Modifiers)> = None;
        let mut context: Option<usize> = None;
        let mut opened: Option<usize> = None;
        let mut starred: Option<usize> = None;
        let mut empty_click = false;
        let cursor = self.index(self.cursor);
        let scroll_to = std::mem::take(&mut self.scroll_to_cursor);
        let out = ScrollArea::both()
            .auto_shrink(false)
            .id_salt("devices")
            .show_viewport(ui, |ui, view| {
                let width = total.max(view.width());
                ui.set_width(width);
                ui.set_height((n as f32 * z.row).max(view.height()));
                let origin = ui.min_rect().min;
                let rect_of = |i: usize| {
                    Rect::from_min_size(
                        pos2(origin.x, origin.y + i as f32 * z.row),
                        vec2(width, z.row),
                    )
                };
                let visible_rect = view.translate(origin.to_vec2());
                let bg = ui.interact(
                    visible_rect,
                    ui.scope_id().with("background"),
                    Sense::click(),
                );
                empty_click = bg.clicked();
                let first = (view.min.y / z.row).floor().max(0.0) as usize;
                let last = ((view.max.y / z.row).ceil().max(0.0) as usize).min(n);
                for i in first..last {
                    let row = &self.rows[i];
                    let r = rect_of(i);
                    let picked = self.selected.contains(&row.dev.key());
                    let resp = ui.interact(r, ui.scope_id().with(row.dev.key()), Sense::click());
                    resp.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::Role::Row,
                            true,
                            picked,
                            row.cells.join(", "),
                        )
                    });
                    let painter = ui.painter();
                    let fill = if picked {
                        pal::accent_soft()
                    } else if resp.contains_pointer() {
                        pal::row_hover()
                    } else if self.cfg.shade_rows && i % 2 == 1 {
                        pal::row_striped()
                    } else {
                        Color32::TRANSPARENT
                    };
                    let slab = Rect::from_x_y_ranges(
                        visible_rect.x_range(),
                        r.shrink2(vec2(0.0, 1.0)).y_range(),
                    );
                    painter.rect_filled(slab, R_WIDGET, fill);
                    if picked || (cursor == Some(i) && focused) {
                        painter.rect_stroke(
                            slab,
                            R_WIDGET,
                            Stroke::new(1.0, pal::accent_edge()),
                            StrokeKind::Inside,
                        );
                    }
                    let mut x = r.min.x;
                    for (k, ci) in shown.iter().enumerate() {
                        let c = &self.cfg.columns[*ci];
                        let cell =
                            Rect::from_min_size(pos2(x, r.min.y), vec2(c.width * z.wide, z.row));
                        x += c.width * z.wide;
                        if cell.max.x < visible_rect.min.x || cell.min.x > visible_rect.max.x {
                            continue;
                        }
                        let mut left = 7.0;
                        if k == 0 {
                            tile(
                                painter,
                                Rect::from_center_size(
                                    pos2(cell.min.x + 8.0 + z.tile / 2.0, cell.center().y),
                                    Vec2::splat(z.tile),
                                ),
                                &row.dev,
                            );
                            left = z.first;
                            if let Some(p) = &row.dev.problem {
                                let spot = Rect::from_min_size(
                                    pos2(cell.min.x + 8.0, cell.center().y - z.tile / 2.0),
                                    Vec2::splat(z.tile),
                                );
                                if ui.rect_contains_pointer(spot) {
                                    resp.clone().on_hover_text_at_pointer(format!(
                                        "{}\n{}",
                                        p.kind.title(),
                                        p.text
                                    ));
                                }
                            }
                            let on = store::watches(&self.cfg.watch, &row.dev);
                            let spot = Rect::from_center_size(
                                pos2(
                                    cell.min.x + 8.0 + z.tile + 11.0 + z.star / 2.0,
                                    cell.center().y,
                                ),
                                Vec2::splat(z.star + 8.0),
                            );
                            let tip = if on {
                                "Monitored; click to stop"
                            } else {
                                "Monitor this device"
                            };
                            let hit = ui.interact(
                                spot,
                                ui.scope_id().with((row.dev.key(), "star")),
                                Sense::CLICK,
                            );
                            hit.widget_info(|| {
                                egui::WidgetInfo::selected(
                                    egui::Role::CheckBox,
                                    true,
                                    on,
                                    "Monitor",
                                )
                            });
                            star(painter, spot.center(), z.star, on, hit.hovered());
                            if hit.on_hover_text(tip).clicked() {
                                starred = Some(i);
                            }
                        }
                        let over = resp.hovered()
                            && ui
                                .input(|s| s.pointer.hover_pos())
                                .is_some_and(|p| cell.contains(p));
                        if over
                            && matches!(c.col, Col::Ping | Col::Reliability | Col::History)
                            && !row.dev.history.is_empty()
                        {
                            resp.clone()
                                .on_hover_text_at_pointer(connection_text(&row.dev));
                        }
                        if over
                            && c.col == Col::Info
                            && self.show == Show::Problems
                            && let Some(p) = &row.dev.problem
                        {
                            resp.clone().on_hover_text_at_pointer(&p.text);
                        }
                        if c.col == Col::History {
                            history_strip(painter, cell, &row.dev);
                            continue;
                        }
                        let color = match c.col {
                            Col::Ip if row.dev.fresh => pal::blue(),
                            _ if !row.dev.active => pal::faint(),
                            Col::Ping => ping_color(&row.dev),
                            Col::Reliability if row.dev.unstable() => pal::dark_amber(),
                            Col::Info if self.show == Show::Problems => pal::red(),
                            Col::Mac | Col::First | Col::Last | Col::Count | Col::Active => {
                                pal::muted()
                            }
                            _ => pal::text(),
                        };
                        let heavy = bold(z.step);
                        let font = if c.col == Col::Ip && row.dev.fresh {
                            &heavy
                        } else {
                            &font
                        };
                        let text = &row.cells[c.col as usize];
                        cell_text(painter, cell, left, text, font, color);
                    }
                    if self.cfg.grid_lines {
                        painter.hline(r.x_range(), r.max.y - 0.5, Stroke::new(1.0, pal::line()));
                    }
                    if resp.clicked() {
                        clicked = Some((i, ui.input(|s| s.modifiers)));
                    }
                    if resp.double_clicked() {
                        opened = Some(i);
                    }
                    if resp.secondary_clicked() {
                        context = Some(i);
                    }
                    resp.context_menu(|ui| {
                        let picked = || {
                            self.rows
                                .iter()
                                .filter(|r| self.selected.contains(&r.dev.key()))
                        };
                        let all = |c: Col| {
                            picked().all(|r| self.cfg.watch.contains(&r.cells[c as usize]))
                        };
                        let about = RowMenu {
                            active: row.dev.active,
                            mac_on: all(Col::Mac),
                            ip_on: all(Col::Ip),
                            fresh: picked().any(|r| r.dev.fresh),
                            any_new: self.counts[Show::New as usize] > 0,
                            issue: row.dev.problem.as_ref().map(|p| p.kind),
                            ssh: row.dev.active && row.dev.ssh.is_some(),
                        };
                        row_menu(ui, &about, cmds)
                    });
                }
                if scroll_to && let Some(i) = cursor {
                    let r = rect_of(i);
                    ui.scroll_to_rect(
                        Rect::from_min_size(pos2(visible_rect.min.x, r.min.y), vec2(1.0, z.row)),
                        None,
                    );
                }
            });
        if n == 0 {
            let t = if self.show == Show::Watched && self.cfg.watch.is_empty() {
                "Nothing is monitored yet. Click the star next to a device."
            } else if self.show == Show::Problems && self.find.trim().is_empty() {
                "No issues found. Two devices on one address, a router that changed, risky \
                 open ports and devices that move show up here."
            } else if self.show == Show::New && self.find.trim().is_empty() {
                "No new devices. One that was never seen before shows up here until you open it \
                 or mark it as seen."
            } else if self.show != Show::All || !self.find.trim().is_empty() {
                "Nothing matches."
            } else if self.s.state().scanning {
                "Looking for devices..."
            } else {
                "No devices found yet."
            };
            empty_note(ui.painter(), full, t);
        }
        // Ctrl and the wheel.
        let zoom = ui.input(|i| i.zoom_delta());
        if zoom != 1.0 && ui.rect_contains_pointer(full) {
            self.wheel += (zoom - 1.0) * 10.0;
            if self.wheel.abs() >= 1.0 {
                cmds.push(if self.wheel > 0.0 {
                    Cmd::Bigger
                } else {
                    Cmd::Smaller
                });
                self.wheel = 0.0;
            }
        }
        self.header(ui, head, &shown, out.state.clamped_offset().x, &font);

        if empty_click {
            self.selected.clear();
        }
        if let Some((i, m)) = clicked {
            self.click_row(i, m);
        }
        if let Some(i) = starred {
            let d = self.rows[i].dev.clone();
            self.toggle_watch(&d);
        }
        if let Some(i) = context
            && !self.selected.contains(&self.rows[i].dev.key())
        {
            self.select_only(i);
        }
        if let Some(i) = opened {
            self.select_only(i);
            cmds.push(Cmd::Properties);
        }
    }

    fn header(&mut self, ui: &mut Ui, head: Rect, shown: &[usize], offset: f32, font: &FontId) {
        let z = Sizes::of(&self.cfg);
        let painter = ui.painter_at(head);
        painter.hline(
            head.x_range(),
            head.max.y - 0.5,
            Stroke::new(1.0, pal::line()),
        );
        let mut x = head.min.x - offset;
        let mut cells = Vec::new();
        let mut sort = None;
        let mut moving = None;
        for ci in shown {
            let c = &self.cfg.columns[*ci];
            let r = Rect::from_min_size(pos2(x, head.min.y), vec2(c.width * z.wide, z.head));
            x += c.width * z.wide;
            let resp = ui.interact(
                r.intersect(head),
                ui.scope_id().with(("head", c.col)),
                Sense::click_and_drag(),
            );
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, c.col.title()));
            let dragging = resp.dragged() || resp.drag_stopped();
            if resp.hovered() || dragging {
                painter.rect_filled(r.shrink(3.0), R_WIDGET, pal::row_hover());
            }
            if resp.clicked() {
                sort = Some(c.col);
            }
            if dragging {
                moving = Some((*ci, resp.drag_stopped()));
            }
            let on = self.cfg.sort == c.col;
            let (f, color) = if on {
                (bold(-2.0), pal::text())
            } else {
                (body(-2.0), pal::muted())
            };
            cell_text(&painter, r, 7.0, c.col.title(), &f, color);
            if self.cfg.sort == c.col {
                let p = pos2(r.center().x, r.min.y + 5.0);
                let dy = if self.cfg.sort_desc { -2.0 } else { 2.0 };
                painter.line(
                    vec![p + vec2(-3.5, dy), p + vec2(0.0, -dy), p + vec2(3.5, dy)],
                    Stroke::new(1.2, pal::muted()),
                );
            }
            cells.push((*ci, r, resp));
        }
        let mut dirty = false;
        if let Some((ci, dropped)) = moving
            && let Some(at) = ui.ctx().pointer_interact_pos()
        {
            dirty |= self.drag_column(ui, head, &cells, ci, at, dropped);
        }
        for (ci, r, _) in &cells {
            let r = Rect::from_center_size(pos2(r.max.x, head.center().y), vec2(8.0, z.head))
                .intersect(head);
            if !r.is_positive() {
                continue;
            }
            let resp = ui
                .interact(
                    r,
                    ui.scope_id().with(("grip", self.cfg.columns[*ci].col)),
                    Sense::click_and_drag(),
                )
                .on_hover_cursor(CursorIcon::ResizeHorizontal);
            if resp.dragged() {
                let w = &mut self.cfg.columns[*ci].width;
                *w = (*w + resp.drag_delta().x / z.wide).clamp(24.0, 1200.0);
            }
            if resp.double_clicked() {
                self.fit(ui, *ci, font);
                dirty = true;
            }
            dirty |= resp.drag_stopped();
        }
        for (ci, _, resp) in &cells {
            resp.context_menu(|ui| dirty |= self.column_menu(ui, *ci, font));
        }
        if let Some(col) = sort {
            if self.cfg.sort == col {
                self.cfg.sort_desc = !self.cfg.sort_desc;
            } else {
                self.cfg.sort = col;
                self.cfg.sort_desc = false;
            }
            dirty = true;
        }
        if dirty {
            self.push();
        }
    }

    /// Shows where a dragged heading would go, and moves its column there when it is let go.
    fn drag_column(
        &mut self,
        ui: &Ui,
        head: Rect,
        cells: &[(usize, Rect, Response)],
        ci: usize,
        at: Pos2,
        dropped: bool,
    ) -> bool {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        let before = cells.iter().find(|(_, r, _)| at.x < r.center().x);
        let line_x = before.map_or_else(
            || cells.last().map_or(head.min.x, |(_, r, _)| r.max.x),
            |(_, r, _)| r.min.x,
        );
        let painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            ui.scope_id().with("dragged column"),
        ));
        let clip = painter.with_clip_rect(head.expand2(vec2(0.0, 2.0)));
        clip.vline(
            line_x.clamp(head.min.x + 1.0, head.max.x - 1.0),
            head.y_range(),
            Stroke::new(2.0, pal::accent()),
        );
        let z = Sizes::of(&self.cfg);
        let title = self.cfg.columns[ci].col.title();
        let width = (self.cfg.columns[ci].width * z.wide).clamp(60.0, 220.0);
        let ghost = Rect::from_center_size(pos2(at.x, head.center().y), vec2(width, z.head - 4.0));
        painter.rect(
            ghost,
            R_WIDGET,
            pal::alpha(pal::accent(), 40),
            Stroke::new(1.0, pal::accent()),
            StrokeKind::Inside,
        );
        cell_text(&painter, ghost, 8.0, title, &bold(-2.0), pal::text());
        if !dropped {
            return false;
        }
        let from_order = self.cfg.columns.clone();
        store::move_column(&mut self.cfg.columns, ci, before.map(|(b, _, _)| *b));
        from_order
            .iter()
            .map(|c| c.col)
            .ne(self.cfg.columns.iter().map(|c| c.col))
    }

    /// The menu of a column heading: hide it, pick the columns, fit or reset them.
    fn column_menu(&mut self, ui: &mut Ui, ci: usize, font: &FontId) -> bool {
        ui.set_min_width(220.0);
        let mut dirty = false;
        let title = self.cfg.columns[ci].col.title();
        let several = self.cfg.columns.iter().filter(|c| c.shown).count() > 1;
        if ui
            .add_enabled(several, Button::new(format!("Hide {title}")))
            .clicked()
        {
            dirty |= store::show_column(&mut self.cfg.columns, ci, false);
            ui.close();
        }
        if ui.button("Fit This Column").clicked() {
            self.fit(ui, ci, font);
            dirty = true;
            ui.close();
        }
        if ui
            .add(Button::new("Fit All Columns").shortcut_text("Ctrl+E"))
            .clicked()
        {
            self.auto_size = true;
            ui.close();
        }
        ui.separator();
        for k in 0..self.cfg.columns.len() {
            let mut on = self.cfg.columns[k].shown;
            if ui
                .checkbox(&mut on, self.cfg.columns[k].col.title())
                .changed()
            {
                dirty |= store::show_column(&mut self.cfg.columns, k, on);
            }
        }
        ui.separator();
        if ui.button("Default Columns").clicked() {
            self.cfg.columns = store::default_columns();
            dirty = true;
            ui.close();
        }
        if ui.button("Column Settings...").clicked() {
            self.open_settings(Page::List);
            widgets::mark_found(ui.ctx(), COLUMNS_TITLE);
            ui.close();
        }
        dirty
    }

    /// Makes a column as wide as its longest text.
    fn fit(&mut self, ui: &Ui, ci: usize, font: &FontId) {
        let z = Sizes::of(&self.cfg);
        let col = self.cfg.columns[ci].col;
        if col == Col::History {
            self.cfg.columns[ci].width = col.default_width();
            return;
        }
        let measure = |t: &str| {
            ui.painter()
                .layout_no_wrap(t.to_owned(), font.clone(), pal::text())
                .size()
                .x
        };
        let first = self.cfg.columns.iter().position(|c| c.shown) == Some(ci);
        let widest = self
            .rows
            .iter()
            .map(|r| measure(&r.cells[col as usize]))
            .fold(measure(col.title()), f32::max);
        self.cfg.columns[ci].width =
            ((widest + if first { z.first + 12.0 } else { 20.0 }) / z.wide).clamp(24.0, 600.0);
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        self.properties_dialog(ctx);
        self.route_dialog(ctx);
        self.ssh_dialog(ctx);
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
        network: st.adapter.as_ref().map_or(String::new(), |a| {
            format!("{}  {}/{}", a.name, net::ip_str(a.ip), a.prefix)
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
        // With the tray icon on, minimizing means going to the tray.
        let minimized = ctx.input(|i| i.viewport().minimized == Some(true));
        if minimized && self.cfg.tray && !self.hidden {
            win::hide_main();
        }
        self.hidden = minimized;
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

/// The sizes of the list, by text size and compactness.
#[derive(Clone, Copy)]
struct Sizes {
    /// How far the list text is from the base size.
    step: f32,
    row: f32,
    head: f32,
    tile: f32,
    star: f32,
    /// Where the text of the first column begins, after tile and star.
    first: f32,
    /// Columns are kept as they are at the usual text size.
    wide: f32,
}

impl Sizes {
    fn of(cfg: &Config) -> Self {
        const USUAL_GAP: f32 = 28.5;
        const COMPACT_GAP: f32 = 9.0;
        let font = if cfg.compact {
            cfg.text_size - 1.0
        } else {
            cfg.text_size
        };
        let row = (font + if cfg.compact { COMPACT_GAP } else { USUAL_GAP }).round();
        let tile = if cfg.compact {
            row - 4.0
        } else {
            row * 2.0 / 3.0
        }
        .round();
        let star = font - 0.5;
        Sizes {
            step: font - cfg.text_size,
            row,
            head: (font + 20.5).round().min(row.max(26.0)),
            tile,
            star,
            first: 8.0 + tile + star + 22.0,
            wide: font / store::TEXT_SIZE,
        }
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

/// The note in an empty list, wrapped so a long one stays inside the list.
fn empty_note(p: &egui::Painter, list: Rect, text: &str) {
    const SIDE_GAP: f32 = 24.0;
    const TOP: f32 = 80.0;
    /// Lines longer than this are hard to read.
    const MAX_WIDTH: f32 = 460.0;
    let mut job = egui::text::LayoutJob::simple(
        text.to_owned(),
        body(0.0),
        pal::faint(),
        (list.width() - 2.0 * SIDE_GAP).clamp(1.0, MAX_WIDTH),
    );
    job.halign = Align::Center;
    let galley = p.layout_job(job);
    p.galley(
        pos2(list.center().x, list.min.y + TOP),
        galley,
        pal::faint(),
    );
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

/// What the right-click menu of the list needs to know about the picked rows.
#[derive(Clone, Copy)]
struct RowMenu {
    active: bool,
    /// Every picked device is monitored by its MAC address.
    mac_on: bool,
    /// Every picked device is monitored by its IP address.
    ip_on: bool,
    /// Some picked device is still new.
    fresh: bool,
    /// Some device in the whole list is still new.
    any_new: bool,
    /// The issue of the right-clicked device, if it has one.
    issue: Option<crate::problems::Kind>,
    /// An SSH server answered on the right-clicked device.
    ssh: bool,
}

fn row_menu(ui: &mut Ui, about: &RowMenu, cmds: &mut Vec<Cmd>) {
    let RowMenu {
        active,
        mac_on,
        ip_on,
        fresh,
        any_new,
        issue,
        ssh,
    } = *about;
    ui.set_min_width(220.0);
    let mut item = |ui: &mut Ui, on: bool, text: &str, key: &str, c: Cmd| {
        let r = ui.add_enabled(on, Button::new(text).shortcut_text(key));
        if r.clicked() {
            cmds.push(c);
            ui.close();
        }
        // Where it went, so a mark can follow it.
        r.rect
    };
    item(ui, true, "Properties", "Alt+Enter", Cmd::Properties);
    item(ui, true, "Set User Text...", "F2", Cmd::Properties);
    let route = item(ui, true, "Trace Route (MTR)...", "", Cmd::Route);
    widgets::beta(ui.painter(), route.right_center() - vec2(6.0, 0.0));
    item(ui, active, "Open In Web Browser", "", Cmd::Browser);
    item(ui, ssh, "Connect With SSH...", "", Cmd::Ssh);
    let wake = item(ui, true, "Wake Up (Wake-on-LAN)", "", Cmd::Wake);
    widgets::beta(ui.painter(), wake.right_center() - vec2(6.0, 0.0));
    ui.separator();
    item(ui, true, "Copy IP Address", "", Cmd::CopyIp);
    item(ui, true, "Copy MAC Address", "", Cmd::CopyMac);
    item(ui, true, "Copy Selected Items", "Ctrl+C", Cmd::Copy);
    item(ui, true, "Save Selected Items...", "Ctrl+S", Cmd::Save);
    item(
        ui,
        true,
        "HTML Report - Selected Items",
        "",
        Cmd::ReportSelected,
    );
    ui.separator();
    item(
        ui,
        true,
        if mac_on {
            "Stop Monitoring This Device (MAC)"
        } else {
            "Monitor This Device (MAC)"
        },
        "",
        Cmd::WatchMac,
    );
    item(
        ui,
        true,
        if ip_on {
            "Stop Monitoring This IP Address"
        } else {
            "Monitor This IP Address"
        },
        "",
        Cmd::WatchIp,
    );
    ui.separator();
    item(ui, fresh, "Mark as Seen", "", Cmd::Seen);
    item(ui, any_new, "Mark All New as Seen", "", Cmd::AllSeen);
    if let Some(kind) = issue {
        ui.separator();
        let text = format!("Accept Issue: {}", kind.title());
        item(ui, true, &text, "", Cmd::Accept);
    }
    ui.separator();
    item(ui, !active, "Forget This Device", "", Cmd::Forget);
}

/// One line of text in a cell, cut with "..." when it doesn't fit.
/// Returns where the text ends, so something can follow it.
fn cell_text(p: &Painter, cell: Rect, left: f32, text: &str, font: &FontId, color: Color32) -> f32 {
    let room = cell.width() - left - 5.0;
    if text.is_empty() || room < 4.0 {
        return cell.min.x + left;
    }
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font.clone(), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(room);
    let g = p.layout_job(job);
    let y = (cell.center().y - g.size().y / 2.0).round();
    let end = cell.min.x + left + g.size().x;
    p.galley(pos2(cell.min.x + left, y), g, color);
    end
}

/// One bar per scan, the newest on the right.
fn history_strip(p: &Painter, cell: Rect, d: &Device) {
    let clip = p.with_clip_rect(cell.intersect(p.clip_rect()));
    let step = (cell.width() - 18.0) / store::HISTORY as f32;
    let (right, half) = (cell.max.x - 11.0, (cell.height() / 6.0).clamp(5.0, 10.0));
    for (k, s) in d.history.iter().rev().enumerate() {
        let x = right - step * (k + 1) as f32;
        let (top, color) = if *s == Sample::Miss {
            (cell.center().y + 2.0, pal::red())
        } else {
            (cell.center().y - half, pal::green())
        };
        clip.rect_filled(
            Rect::from_min_max(pos2(x, top), pos2(x + step * 0.75, cell.center().y + half)),
            1.5,
            color,
        );
    }
}

/// By the median: single answers of a dozing Wi-Fi device say little.
fn ping_color(d: &Device) -> Color32 {
    let v = d.pings();
    match v.get(v.len() / 2) {
        Some(ms) if *ms >= 200 => pal::red(),
        Some(ms) if *ms >= 80 => pal::dark_amber(),
        _ => pal::text(),
    }
}

fn connection_text(d: &Device) -> String {
    let seen = d.history.iter().filter(|s| **s != Sample::Miss).count();
    let mut t = format!("Answered {seen} of the last {} scans", d.history.len());
    let v = d.pings();
    if v.is_empty() {
        t += "\nNo answer to ping";
    } else {
        let sum: u64 = v.iter().map(|x| *x as u64).sum();
        t += &format!(
            "\nPing: median {} ms, average {} ms, worst {} ms",
            v[v.len() / 2],
            sum / v.len() as u64,
            v[v.len() - 1]
        );
    }
    t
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_compact_list_shows_far_more_rows() {
        let usual = Sizes::of(&Config::default());
        let compact = Sizes::of(&Config {
            compact: true,
            ..Config::default()
        });
        assert!(compact.row * 1.8 < usual.row);
        assert_eq!(usual.wide, 1.0);
    }

    #[test]
    fn rows_and_columns_grow_with_the_text() {
        for compact in [false, true] {
            let at = |text_size| {
                Sizes::of(&Config {
                    compact,
                    text_size,
                    ..Config::default()
                })
            };
            let (small, large) = (at(*store::TEXT_SIZES.start()), at(*store::TEXT_SIZES.end()));
            assert!(small.row < large.row && small.wide < large.wide);
            assert!(
                small.row > *store::TEXT_SIZES.start()
                    && small.tile < small.row
                    && large.tile < large.row
            );
        }
    }
}
