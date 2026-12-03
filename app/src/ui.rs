//! The window.

use crate::engine::{Order, Shared, State};
use crate::net::{self, Adapter, Mac};
use crate::store::{self, Col, Config, Device, Sample};
use crate::update::{self, Status};
use crate::{export, win};
use eframe::egui::{
    self, Align, Align2, Button, Color32, CursorIcon, Event, FontData, FontDefinitions, FontFamily, FontId, Key, KeyboardShortcut,
    Modifiers, Painter, Pos2, Rect, Response, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2, ViewportCommand, pos2,
    vec2,
};
use std::cmp::Ordering;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

const ROW: f32 = 30.0;
const HEAD: f32 = 34.0;
const FONT: f32 = 13.0;
const LINE: Color32 = Color32::from_rgb(0xe6, 0xe8, 0xec);
const TEXT: Color32 = Color32::from_rgb(0x1b, 0x1d, 0x21);
const FAINT: Color32 = Color32::from_rgb(0x8b, 0x91, 0x9a);
const BLUE: Color32 = Color32::from_rgb(0x1f, 0x6f, 0xc4);
const GREEN: Color32 = Color32::from_rgb(0x2f, 0xa3, 0x4a);
const DARK_AMBER: Color32 = Color32::from_rgb(0xa8, 0x62, 0x00);
const AMBER: Color32 = Color32::from_rgb(0xe8, 0x9b, 0x12);
const RED: Color32 = Color32::from_rgb(0xd0, 0x3f, 0x3a);

mod device;
mod settings;
mod top;
mod widgets;

use device::Properties;
use settings::{Page, Settings};
use top::Show;
use widgets::{CARD_EDGE, MUTED, PAGE, card_fill, page_fill, semibold, star};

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
    Browser,
    Forget,
    Options,
    Columns,
    AutoSize,
    About,
    CheckUpdate,
    InstallUpdate,
    Watch,
    WatchMac,
    WatchIp,
    AllSeen,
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
    settings: Option<Settings>,
    columns: Option<Vec<store::ColumnSetup>>,
    column_pick: usize,
    show: Show,
    /// How many devices each filter has.
    counts: [usize; 6],
    find_focus: bool,
    find: String,
    note: String,
    about: bool,
    hidden: bool,
    shot: Option<Shot>,
}

fn compare(a: &Device, b: &Device, col: Col) -> Ordering {
    let text = |d: &Device| d.cell(col).to_lowercase();
    match col {
        Col::Ip => Ordering::Equal,
        Col::First => a.first.cmp(&b.first),
        Col::Last => a.last.cmp(&b.last),
        Col::Count => a.count.cmp(&b.count),
        Col::Active => b.active.cmp(&a.active),
        Col::Ping => a.last_ping().unwrap_or(u32::MAX).cmp(&b.last_ping().unwrap_or(u32::MAX)),
        Col::Reliability | Col::History => a.reliability().unwrap_or(usize::MAX).cmp(&b.reliability().unwrap_or(usize::MAX)),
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
    let mut v: Vec<Device> = st.devices.iter().filter(|d| (lo..=hi).contains(&d.ip) && (d.active || !cfg.only_active)).cloned().collect();
    v.sort_by(|a, b| {
        let o = compare(a, b, cfg.sort).then(a.ip.cmp(&b.ip));
        if cfg.sort_desc { o.reverse() } else { o }
    });
    v
}

fn look(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let dir = std::env::var_os("WINDIR").map(PathBuf::from).unwrap_or_else(|| "C:\\Windows".into()).join("Fonts");
    if let Ok(bytes) = std::fs::read(dir.join("segoeui.ttf")) {
        fonts.font_data.insert("segoe".into(), Arc::new(FontData::from_owned(bytes)));
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "segoe".into());
    }
    let mut bold = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    if let Ok(bytes) = std::fs::read(dir.join("seguisb.ttf")) {
        fonts.font_data.insert("segoe-semibold".into(), Arc::new(FontData::from_owned(bytes)));
        bold.insert(0, "segoe-semibold".into());
    }
    fonts.families.insert(FontFamily::Name("semibold".into()), bold);
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Light);
    ctx.all_styles_mut(|st| {
        for id in st.text_styles.values_mut() {
            id.size = FONT;
        }
        st.spacing.scroll = egui::style::ScrollStyle::thin();
        st.spacing.scroll.content_margin = egui::Margin::ZERO;
        st.spacing.scroll.bar_inner_margin = 0.0;
        st.spacing.scroll.bar_width = 9.0;
        st.spacing.scroll.fade.strength = 0.0;
        st.spacing.item_spacing = vec2(6.0, 4.0);
        st.spacing.button_padding = vec2(8.0, 3.0);
        st.interaction.selectable_labels = false;
        st.animation_time = 0.0;
        let v = &mut st.visuals;
        v.panel_fill = Color32::WHITE;
        v.window_fill = Color32::WHITE;
        v.override_text_color = Some(TEXT);
        v.selection.bg_fill = Color32::from_rgb(0xcc, 0xe4, 0xfb);
        v.selection.stroke = Stroke::new(1.0, BLUE);
        // Fields and buttons need an outline on a white window.
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0xc3, 0xc8, 0xcf));
        v.widgets.inactive.weak_bg_fill = Color32::from_rgb(0xf3, 0xf4, 0xf6);
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, BLUE);
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(0xe4, 0xee, 0xf9);
        v.text_edit_bg_color = Some(Color32::WHITE);
    });
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, s: Arc<Shared>, shot: Option<PathBuf>, open: Option<String>) -> Self {
        look(&cc.egui_ctx);
        let _ = s.ctx.set(cc.egui_ctx.clone());
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(RawWindowHandle::Win32(h)) = cc.window_handle().map(|h| h.as_raw()) {
            win::set_main_window(h.hwnd.get());
        }
        let cfg = s.config().clone();
        widgets::set_glass(&cfg);
        if shot.is_none() {
            win::start_tray(&s);
            win::tray_show(cfg.tray);
            let shared = s.clone();
            update::start(cc.egui_ctx.clone(), move || shared.config().auto_update);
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
            settings: None,
            columns: None,
            column_pick: 0,
            show: Show::All,
            counts: [0; 6],
            find_focus: false,
            find: String::new(),
            note: String::new(),
            about: false,
            hidden: false,
            shot: shot.map(|file| Shot { file, frames: 0, since: Instant::now(), taken: false, open }),
        };
        // `--open` shows one dialog in the picture of a check.
        match app.shot.as_ref().and_then(|s| s.open.as_deref()) {
            Some("options") => app.run(&cc.egui_ctx, Cmd::Options),
            Some("scanning") => app.open_settings(Page::Scanning),
            Some("notifications") => app.open_settings(Page::Notifications),
            Some("columns") => app.run(&cc.egui_ctx, Cmd::Columns),
            Some("find") => app.run(&cc.egui_ctx, Cmd::Find),
            Some("look") => app.open_settings(Page::List),
            Some("watch") => app.run(&cc.egui_ctx, Cmd::Watch),
            Some("about") => app.run(&cc.egui_ctx, Cmd::About),
            _ => {}
        }
        app
    }

    /// Passes changed settings on to the scanner.
    fn push(&mut self) {
        *self.s.config() = self.cfg.clone();
        self.built = None;
        widgets::set_glass(&self.cfg);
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
        self.counts = Show::EVERY.map(|(show, _)| list.iter().filter(|d| show.takes(d, &self.cfg.watch)).count());
        list.retain(|d| self.show.takes(d, &self.cfg.watch));
        self.rows = list.into_iter().map(|dev| Row { cells: Col::ALL.iter().map(|c| dev.cell(*c)).collect(), dev }).collect();
        let what = self.find.trim().to_lowercase();
        if !what.is_empty() {
            self.rows.retain(|r| r.cells.iter().any(|c| c.to_lowercase().contains(&what)));
        }
        if !self.selected.is_empty() {
            let here: HashSet<RowKey> = self.rows.iter().map(|r| r.dev.key()).collect();
            self.selected.retain(|k| here.contains(k));
        }
    }

    fn shown_cols(&self) -> Vec<Col> {
        self.cfg.columns.iter().filter(|c| c.shown).map(|c| c.col).collect()
    }

    fn picked(&self) -> Vec<Device> {
        self.rows.iter().filter(|r| self.selected.contains(&r.dev.key())).map(|r| r.dev.clone()).collect()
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
        self.selected = self.rows[from.min(to)..=from.max(to)].iter().map(|r| r.dev.key()).collect();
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
            Cmd::Stop => self.s.stop.store(true, std::sync::atomic::Ordering::Relaxed),
            Cmd::Save => self.save(self.picked()),
            Cmd::SaveAll => self.save(self.rows.iter().map(|r| r.dev.clone()).collect()),
            Cmd::Copy => {
                let list = self.picked();
                if !list.is_empty() {
                    ctx.copy_text(export::tabbed(&list, &self.shown_cols(), false));
                }
            }
            Cmd::CopyIp | Cmd::CopyMac => {
                let col = if cmd == Cmd::CopyIp { Col::Ip } else { Col::Mac };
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
                let cur = self.index(self.cursor).filter(|i| self.selected.contains(&self.rows[*i].dev.key()));
                let i = cur.or_else(|| self.rows.iter().position(|r| self.selected.contains(&r.dev.key())));
                if let Some(i) = i {
                    let d = self.rows[i].dev.clone();
                    self.mark_seen(|o| o.key() == d.key());
                    self.properties = Some(Properties::new(&d, &self.s, ctx));
                }
            }
            Cmd::Browser => {
                if let Some(d) = self.picked().first() {
                    win::open(&format!("http://{}/", net::ip_str(d.ip)));
                }
            }
            Cmd::Forget => {
                let gone = std::mem::take(&mut self.selected);
                self.s.state().devices.retain(|d| d.active || !gone.contains(&d.key()));
                self.s.changed();
                self.s.save();
            }
            Cmd::Options => self.open_settings(Page::General),
            Cmd::Columns => self.columns = Some(self.cfg.columns.clone()),
            Cmd::AutoSize => self.auto_size = true,
            Cmd::About => self.about = true,
            Cmd::Watch => self.open_settings(Page::Watch),
            Cmd::WatchMac | Cmd::WatchIp => {
                let col = if cmd == Cmd::WatchIp { Col::Ip } else { Col::Mac };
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
            Cmd::AllSeen => self.mark_seen(|_| true),
            Cmd::CheckUpdate => update::check_now(ctx.clone()),
            Cmd::InstallUpdate => {
                update::relaunch();
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            Cmd::Exit => ctx.send_viewport_cmd(ViewportCommand::Close),
        }
    }

    /// These devices are no longer new.
    fn mark_seen(&self, which: impl Fn(&Device) -> bool) {
        let mut any = false;
        for d in self.s.state().devices.iter_mut().filter(|d| d.fresh && which(d)) {
            d.fresh = false;
            any = true;
        }
        if any {
            self.s.changed();
            self.s.save();
        }
    }

    fn toggle_watch(&mut self, d: &Device) {
        let on = store::toggle_watch(&mut self.cfg.watch, d);
        let who = device::name_of(d);
        self.note = if !on {
            format!("{who} is no longer watched")
        } else if self.cfg.alerts_on() {
            format!("Watching {who}")
        } else {
            format!("Watching {who}; alerts are off, see Settings > Watch list")
        };
        self.push();
    }

    fn save(&mut self, list: Vec<Device>) {
        if list.is_empty() {
            return;
        }
        let mut dlg = rfd::FileDialog::new().set_title("Save devices").set_file_name("devices");
        for (name, ext) in export::KINDS {
            dlg = dlg.add_filter(name, &[ext]);
        }
        if let Some(path) = dlg.save_file() {
            let kind = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            self.note = match std::fs::write(&path, export::render(&kind, &list, &self.shown_cols())) {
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
        let dialog = self.properties.is_some() || self.settings.is_some() || self.columns.is_some() || self.about;
        let hit = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k)));
        if hit(Modifiers::NONE, Key::Escape) {
            // What lies on top goes first.
            if self.columns.is_none() && self.properties.is_none() {
                self.close_settings();
            }
            if self.properties.take().is_some() {
                self.s.save(); // text that is still being typed
            }
            self.columns = None;
            if !dialog && !self.find.is_empty() {
                self.find.clear();
                self.built = None;
            }
            self.about = false;
        }
        let ctrl = Modifiers::COMMAND;
        let none = Modifiers::NONE;
        for (m, k, c) in [
            (none, Key::F5, Cmd::Start),
            (none, Key::F8, Cmd::Stop),
            (none, Key::F9, Cmd::Options),
            (ctrl, Key::F, Cmd::Find),
            (ctrl, Key::S, Cmd::Save),
            (Modifiers::ALT, Key::Enter, Cmd::Properties),
            (ctrl, Key::Plus, Cmd::AutoSize),
        ] {
            if !dialog && hit(m, k) {
                cmds.push(c);
            }
        }
        if dialog || ctx.text_edit_focused() {
            return;
        }
        for (m, k, c) in [
            (ctrl, Key::A, Cmd::SelectAll),
            (ctrl, Key::D, Cmd::SelectNone),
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
        let mv = step(Key::ArrowDown) - step(Key::ArrowUp) + 15 * (step(Key::PageDown) - step(Key::PageUp));
        let jump = if step(Key::Home) > 0 {
            Some(0)
        } else if step(Key::End) > 0 {
            Some(n - 1)
        } else if mv != 0 {
            Some(self.index(self.cursor).map_or(0, |i| (i as i64 + mv).clamp(0, n as i64 - 1) as usize))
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
        let font = FontId::proportional(FONT);
        if self.auto_size {
            self.auto_size = false;
            for k in 0..self.cfg.columns.len() {
                self.fit(ui, k, &font);
            }
            self.push();
        }
        let shown: Vec<usize> = (0..self.cfg.columns.len()).filter(|i| self.cfg.columns[*i].shown).collect();
        let total: f32 = shown.iter().map(|i| self.cfg.columns[*i].width).sum();
        let full = ui.available_rect_before_wrap();
        let head = Rect::from_min_size(full.min, vec2(full.width(), HEAD));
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
        let out = ScrollArea::both().auto_shrink(false).id_salt("devices").show_viewport(ui, |ui, view| {
            let width = total.max(view.width());
            ui.set_width(width);
            ui.set_height((n as f32 * ROW).max(view.height()));
            let origin = ui.min_rect().min;
            let rect_of = |i: usize| Rect::from_min_size(pos2(origin.x, origin.y + i as f32 * ROW), vec2(width, ROW));
            let visible_rect = view.translate(origin.to_vec2());
            let bg = ui.interact(visible_rect, ui.scope_id().with("background"), Sense::click());
            empty_click = bg.clicked();
            let first = (view.min.y / ROW).floor().max(0.0) as usize;
            let last = ((view.max.y / ROW).ceil().max(0.0) as usize).min(n);
            for i in first..last {
                let row = &self.rows[i];
                let r = rect_of(i);
                let picked = self.selected.contains(&row.dev.key());
                let resp = ui.interact(r, ui.scope_id().with(row.dev.key()), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Row, true, picked, row.cells.join(", ")));
                let painter = ui.painter();
                let fill = if picked {
                    if focused { Color32::from_rgb(0xe1, 0xee, 0xfb) } else { Color32::from_rgb(0xea, 0xec, 0xf0) }
                } else if resp.contains_pointer() {
                    Color32::from_rgb(0xf3, 0xf5, 0xf8)
                } else if self.cfg.shade_rows && i % 2 == 1 {
                    Color32::from_rgb(0xf4, 0xf7, 0xfb)
                } else {
                    Color32::TRANSPARENT
                };
                painter.rect_filled(r, 4.0, fill);
                if picked {
                    let mark = Rect::from_center_size(pos2(visible_rect.min.x + 1.5, r.center().y), vec2(3.0, 16.0));
                    painter.rect_filled(mark, 1.5, BLUE);
                }
                let mut x = r.min.x;
                for (k, ci) in shown.iter().enumerate() {
                    let c = &self.cfg.columns[*ci];
                    let cell = Rect::from_min_size(pos2(x, r.min.y), vec2(c.width, ROW));
                    x += c.width;
                    if cell.max.x < visible_rect.min.x || cell.min.x > visible_rect.max.x {
                        continue;
                    }
                    let mut left = 7.0;
                    if k == 0 {
                        status_light(painter, pos2(cell.min.x + 16.0, cell.center().y), &row.dev);
                        left = 50.0;
                        let on = store::watches(&self.cfg.watch, &row.dev);
                        let spot = Rect::from_center_size(pos2(cell.min.x + 37.0, cell.center().y), Vec2::splat(22.0));
                        let tip = if on { "Watched; click to stop" } else { "Watch this device" };
                        let hit = ui.interact(spot, ui.scope_id().with((row.dev.key(), "star")), Sense::CLICK);
                        hit.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, "Watch"));
                        star(painter, spot.center(), 6.5, on, hit.hovered());
                        if hit.on_hover_text(tip).clicked() {
                            starred = Some(i);
                        }
                    }
                    let over = resp.hovered() && ui.input(|s| s.pointer.hover_pos()).is_some_and(|p| cell.contains(p));
                    if over && matches!(c.col, Col::Ping | Col::Reliability | Col::History) && !row.dev.history.is_empty() {
                        resp.clone().on_hover_text_at_pointer(connection_text(&row.dev));
                    }
                    if c.col == Col::History {
                        history_strip(painter, cell, &row.dev);
                        continue;
                    }
                    let color = match c.col {
                        Col::Ip if row.dev.fresh => BLUE,
                        _ if !row.dev.active => FAINT,
                        Col::Ping => ping_color(&row.dev),
                        Col::Reliability if row.dev.unstable() => DARK_AMBER,
                        Col::Mac | Col::First | Col::Last | Col::Count | Col::Active => MUTED,
                        _ => TEXT,
                    };
                    let bold = semibold(FONT);
                    let font = if c.col == Col::Ip && row.dev.fresh { &bold } else { &font };
                    cell_text(painter, cell, left, &row.cells[c.col as usize], font, color);
                }
                if self.cfg.grid_lines {
                    painter.hline(r.x_range(), r.max.y - 0.5, Stroke::new(1.0, LINE));
                }
                if cursor == Some(i) && focused {
                    painter.rect_stroke(r.shrink(0.5), 4.0, Stroke::new(1.0, Color32::from_rgb(0xb4, 0xd3, 0xf2)), StrokeKind::Inside);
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
                    let all = |c: Col| {
                        self.rows
                            .iter()
                            .filter(|r| self.selected.contains(&r.dev.key()))
                            .all(|r| self.cfg.watch.contains(&r.cells[c as usize]))
                    };
                    row_menu(ui, row.dev.active, all(Col::Mac), all(Col::Ip), cmds)
                });
            }
            if scroll_to && let Some(i) = cursor {
                let r = rect_of(i);
                ui.scroll_to_rect(Rect::from_min_size(pos2(visible_rect.min.x, r.min.y), vec2(1.0, ROW)), None);
            }
        });
        if n == 0 {
            let t = if self.show == Show::Watched && self.cfg.watch.is_empty() {
                "Nothing is watched yet. Click the star next to a device."
            } else if self.show == Show::New && self.find.trim().is_empty() {
                "No new devices. One that was never seen before shows up here until you open it."
            } else if self.show != Show::All || !self.find.trim().is_empty() {
                "Nothing matches."
            } else if self.s.state().scanning {
                "Looking for devices..."
            } else {
                "No devices found yet."
            };
            ui.painter().text(pos2(full.center().x, full.min.y + 90.0), Align2::CENTER_CENTER, t, FontId::proportional(14.0), FAINT);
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
        let painter = ui.painter_at(head);
        painter.hline(head.x_range(), head.max.y - 0.5, Stroke::new(1.0, CARD_EDGE));
        let mut x = head.min.x - offset;
        let mut grips = Vec::new();
        let mut sort = None;
        for ci in shown {
            let c = &self.cfg.columns[*ci];
            let r = Rect::from_min_size(pos2(x, head.min.y), vec2(c.width, HEAD));
            x += c.width;
            let resp = ui.interact(r.intersect(head), ui.scope_id().with(("head", c.col)), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, c.col.title()));
            if resp.hovered() {
                painter.rect_filled(r.shrink(3.0), 4.0, Color32::from_rgb(0xee, 0xf0, 0xf3));
            }
            if resp.clicked() {
                sort = Some(c.col);
            }
            let on = self.cfg.sort == c.col;
            let (f, color) = if on { (semibold(12.0), TEXT) } else { (FontId::proportional(12.0), MUTED) };
            cell_text(&painter, r, 7.0, c.col.title(), &f, color);
            if self.cfg.sort == c.col {
                let p = pos2(r.center().x, r.min.y + 5.0);
                let dy = if self.cfg.sort_desc { -2.0 } else { 2.0 };
                painter.line(vec![p + vec2(-3.5, dy), p + vec2(0.0, -dy), p + vec2(3.5, dy)], Stroke::new(1.2, MUTED));
            }
            painter.vline(r.max.x - 0.5, r.shrink2(vec2(0.0, 10.0)).y_range(), Stroke::new(1.0, CARD_EDGE));
            grips.push((*ci, r.max.x));
        }
        let mut dirty = false;
        for (ci, gx) in grips {
            let r = Rect::from_center_size(pos2(gx, head.center().y), vec2(8.0, HEAD)).intersect(head);
            if !r.is_positive() {
                continue;
            }
            let resp = ui
                .interact(r, ui.scope_id().with(("grip", self.cfg.columns[ci].col)), Sense::click_and_drag())
                .on_hover_cursor(CursorIcon::ResizeHorizontal);
            if resp.dragged() {
                let w = &mut self.cfg.columns[ci].width;
                *w = (*w + resp.drag_delta().x).clamp(24.0, 1200.0);
            }
            if resp.double_clicked() {
                self.fit(ui, ci, font);
                dirty = true;
            }
            dirty |= resp.drag_stopped();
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

    /// Makes a column as wide as its longest text.
    fn fit(&mut self, ui: &Ui, ci: usize, font: &FontId) {
        let col = self.cfg.columns[ci].col;
        if col == Col::History {
            self.cfg.columns[ci].width = col.default_width();
            return;
        }
        let measure = |t: &str| ui.painter().layout_no_wrap(t.to_owned(), font.clone(), TEXT).size().x;
        let first = self.cfg.columns.iter().position(|c| c.shown) == Some(ci);
        let widest = self.rows.iter().map(|r| measure(&r.cells[col as usize])).fold(measure(col.title()), f32::max);
        self.cfg.columns[ci].width = (widest + if first { 62.0 } else { 20.0 }).clamp(24.0, 600.0);
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        self.properties_dialog(ctx);
        self.columns_dialog(ctx);
        if self.about {
            let mut open = true;
            dialog("About").open(&mut open).show(ctx, |ui| {
                ui.strong("NetScan");
                ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
                ui.add_space(6.0);
                ui.label("Shows every device on your network. Written in Rust.");
                ui.label("Maker names come from the public IEEE list.");
                ui.add_space(6.0);
                if ui.button("OK").clicked() {
                    self.about = false;
                }
            });
            self.about &= open;
        }
    }

    fn columns_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut cols) = self.columns.take() else { return };
        let (mut open, mut done, mut ok) = (true, false, false);
        dialog("Choose Columns").open(&mut open).show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    for (i, c) in cols.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut c.shown, "");
                            if ui.selectable_label(self.column_pick == i, c.col.title()).clicked() {
                                self.column_pick = i;
                            }
                        });
                    }
                });
                ui.vertical(|ui| {
                    let p = self.column_pick.min(cols.len() - 1);
                    let size = vec2(96.0, 24.0);
                    if ui.add_enabled(p > 0, Button::new("Move Up").min_size(size)).clicked() {
                        cols.swap(p, p - 1);
                        self.column_pick = p - 1;
                    }
                    if ui.add_enabled(p + 1 < cols.len(), Button::new("Move Down").min_size(size)).clicked() {
                        cols.swap(p, p + 1);
                        self.column_pick = p + 1;
                    }
                    if ui.add(Button::new("Show All").min_size(size)).clicked() {
                        cols.iter_mut().for_each(|c| c.shown = true);
                    }
                    if ui.add(Button::new("Default").min_size(size)).clicked() {
                        cols = store::default_columns();
                    }
                });
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ok = ui.add_enabled(cols.iter().any(|c| c.shown), Button::new("   OK   ")).clicked();
                done = ui.button("Cancel").clicked();
            });
        });
        if ok {
            self.cfg.columns = cols;
            self.push();
        } else if open && !done {
            self.columns = Some(cols);
        }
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
        next_in: st.next.map(|n| n.saturating_duration_since(Instant::now()).as_secs_f32().ceil() as u64),
        network: st.adapter.as_ref().map_or(String::new(), |a| format!("{}  {}/{}", a.name, net::ip_str(a.ip), a.prefix)),
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.shot.is_some() {
            ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
            ctx.request_repaint_after(Duration::from_millis(16));
            return;
        }
        // With the tray icon on, minimizing means going to the tray.
        let minimized = ctx.input(|i| i.viewport().minimized == Some(true));
        if minimized && self.cfg.tray && !self.hidden {
            win::hide_main();
        }
        self.hidden = minimized;
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        // The panels cover all of it, with more or less colour.
        if widgets::is_glass() { [0.0; 4] } else { PAGE.to_normalized_gamma_f32() }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.rebuild();
        let snap = snap(&self.s.state());
        let mut cmds = Vec::new();
        if self.shot.is_none() {
            self.keys(&ctx, &mut cmds);
            if let Some(r) = ctx.input(|i| i.viewport().inner_rect)
                && ctx.input(|i| i.viewport().maximized != Some(true) && i.viewport().minimized != Some(true))
            {
                self.cfg.window = [r.width(), r.height()];
                self.s.config().window = self.cfg.window;
            }
        }
        if self.settings.is_some() {
            self.settings_page(ui, &mut cmds);
        } else {
            let page = |x: i8, y: i8| egui::Frame::new().fill(page_fill()).inner_margin(egui::Margin::symmetric(x, y));
            egui::Panel::top("commands")
                .frame(page(12, 10))
                .show_separator_line(false)
                .show(ui, |ui| self.command_bar(ui, &mut cmds, &snap));
            egui::Panel::bottom("status")
                .frame(page(16, 2))
                .exact_size(28.0)
                .show_separator_line(false)
                .show(ui, |ui| self.status(ui, &snap, &mut cmds));
            egui::CentralPanel::default().frame(page(12, 0)).show(ui, |ui| {
                let card = egui::Frame::new().fill(card_fill()).stroke(Stroke::new(1.0, CARD_EDGE)).corner_radius(8.0);
                card.inner_margin(egui::Margin::same(2)).show(ui, |ui| self.table(ui, &mut cmds));
            });
        }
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

fn update_note(ui: &mut Ui, cmds: &mut Vec<Cmd>) {
    let text = match update::status() {
        Status::Idle => return,
        Status::Ready(v, _) => {
            ui.separator();
            if ui.link(format!("{v} is ready - restart to update")).clicked() {
                cmds.push(Cmd::InstallUpdate);
            }
            return;
        }
        Status::Available(v) => {
            ui.separator();
            if ui.link(format!("{v} is available")).clicked() {
                win::open(&update::releases_page());
            }
            return;
        }
        Status::Checking => "Checking for updates...".to_owned(),
        Status::Downloading(v) => format!("Downloading {v}..."),
        Status::UpToDate => "Up to date".to_owned(),
        Status::Failed(e) => {
            ui.separator();
            ui.label("Update check failed").on_hover_text(e);
            return;
        }
    };
    ui.separator();
    ui.label(text);
}

fn dialog(title: &str) -> egui::Window<'_> {
    egui::Window::new(title).collapsible(false).resizable(false).pivot(Align2::CENTER_CENTER).default_pos(pos2(590.0, 300.0))
}

fn row_menu(ui: &mut Ui, active: bool, mac_on: bool, ip_on: bool, cmds: &mut Vec<Cmd>) {
    ui.set_min_width(220.0);
    let mut item = |ui: &mut Ui, on: bool, text: &str, key: &str, c: Cmd| {
        if ui.add_enabled(on, Button::new(text).shortcut_text(key)).clicked() {
            cmds.push(c);
            ui.close();
        }
    };
    item(ui, true, "Properties", "Alt+Enter", Cmd::Properties);
    item(ui, true, "Set User Text...", "F2", Cmd::Properties);
    item(ui, active, "Open In Web Browser", "", Cmd::Browser);
    ui.separator();
    item(ui, true, "Copy IP Address", "", Cmd::CopyIp);
    item(ui, true, "Copy MAC Address", "", Cmd::CopyMac);
    item(ui, true, "Copy Selected Items", "Ctrl+C", Cmd::Copy);
    item(ui, true, "Save Selected Items...", "Ctrl+S", Cmd::Save);
    item(ui, true, "HTML Report - Selected Items", "", Cmd::ReportSelected);
    ui.separator();
    item(ui, true, if mac_on { "Stop Watching This Device (MAC)" } else { "Watch This Device (MAC)" }, "", Cmd::WatchMac);
    item(ui, true, if ip_on { "Stop Watching This IP Address" } else { "Watch This IP Address" }, "", Cmd::WatchIp);
    ui.separator();
    item(ui, !active, "Forget This Device", "", Cmd::Forget);
}

/// One line of text in a cell, cut with "..." when it doesn't fit.
fn cell_text(p: &Painter, cell: Rect, left: f32, text: &str, font: &FontId, color: Color32) {
    let room = cell.width() - left - 5.0;
    if text.is_empty() || room < 4.0 {
        return;
    }
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font.clone(), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(room);
    let g = p.layout_job(job);
    let y = (cell.center().y - g.size().y / 2.0).round();
    p.galley(pos2(cell.min.x + left, y), g, color);
}

/// One bar per scan, the newest on the right.
fn history_strip(p: &Painter, cell: Rect, d: &Device) {
    let clip = p.with_clip_rect(cell.intersect(p.clip_rect()));
    let right = cell.min.x + 7.0 + store::HISTORY as f32 * 4.0;
    for (k, s) in d.history.iter().rev().enumerate() {
        let x = right - 4.0 * (k + 1) as f32;
        let (top, color) = if *s == Sample::Miss { (cell.center().y + 1.0, RED) } else { (cell.center().y - 6.0, GREEN) };
        clip.rect_filled(Rect::from_min_max(pos2(x, top), pos2(x + 3.0, cell.center().y + 6.0)), 0.0, color);
    }
}

/// By the median: single answers of a dozing Wi-Fi device say little.
fn ping_color(d: &Device) -> Color32 {
    let v = d.pings();
    match v.get(v.len() / 2) {
        Some(ms) if *ms >= 200 => RED,
        Some(ms) if *ms >= 80 => DARK_AMBER,
        _ => TEXT,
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
        t += &format!("\nPing: median {} ms, average {} ms, worst {} ms", v[v.len() / 2], sum / v.len() as u64, v[v.len() - 1]);
    }
    t
}

fn status_light(p: &Painter, c: Pos2, d: &Device) {
    let col = if !d.active {
        RED
    } else if d.unstable() {
        AMBER
    } else {
        GREEN
    };
    p.circle_filled(c, 4.5, col);
    if d.is_self || d.is_router {
        p.circle_stroke(c, 7.2, Stroke::new(1.2, BLUE));
    }
}

#[derive(Clone, Copy)]
enum Icon {
    Save,
    Copy,
    Report,
    Gear,
    More,
}

fn icon_button(ui: &mut Ui, on: bool, icon: Icon, tip: &str) -> Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(32.0), if on { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, tip));
    let p = ui.painter();
    let back = if on && resp.is_pointer_button_down_on() {
        Color32::from_rgb(0xdd, 0xdf, 0xe3)
    } else if on && (resp.hovered() || resp.has_focus()) {
        Color32::from_rgb(0xe7, 0xe9, 0xec)
    } else {
        Color32::TRANSPARENT
    };
    p.rect_filled(r, 6.0, back);
    let c = r.center();
    let ink = if on { Color32::from_rgb(0x3b, 0x42, 0x4c) } else { Color32::from_rgb(0xb9, 0xbe, 0xc6) };
    let line = Stroke::new(1.4, ink);
    let boxed = |a: Vec2, b: Vec2| p.rect_stroke(Rect::from_min_max(c + a, c + b), 2.0, line, StrokeKind::Middle);
    match icon {
        Icon::Save => {
            p.line_segment([c + vec2(0.0, -7.0), c + vec2(0.0, 2.5)], line);
            p.line(vec![c + vec2(-3.8, -1.0), c + vec2(0.0, 2.8), c + vec2(3.8, -1.0)], line);
            p.line(vec![c + vec2(-7.0, 3.0), c + vec2(-7.0, 6.5), c + vec2(7.0, 6.5), c + vec2(7.0, 3.0)], line);
        }
        Icon::Copy => {
            let behind = [(-2.5, 3.5), (-6.0, 3.5), (-6.0, -7.0), (3.0, -7.0), (3.0, -3.5)];
            p.line(behind.map(|(x, y)| c + vec2(x, y)).to_vec(), line);
            boxed(vec2(-2.5, -3.5), vec2(6.5, 7.0));
        }
        Icon::Report => {
            boxed(vec2(-6.0, -7.0), vec2(6.0, 7.0));
            for (y, w) in [(-3.0, 6.0), (0.5, 6.0), (4.0, 3.5)] {
                p.line_segment([c + vec2(-3.0, y), c + vec2(-3.0 + w, y)], line);
            }
        }
        Icon::Gear => {
            for k in 0..8 {
                let a = k as f32 * std::f32::consts::TAU / 8.0;
                let d = vec2(a.cos(), a.sin());
                p.line_segment([c + d * 5.2, c + d * 7.4], Stroke::new(2.2, ink));
            }
            p.circle_stroke(c, 5.0, line);
            p.circle_stroke(c, 2.0, line);
        }
        Icon::More => {
            for x in [-5.0, 0.0, 5.0] {
                p.circle_filled(c + vec2(x, 0.0), 1.6, ink);
            }
        }
    }
    resp.on_hover_text(tip)
}

fn write_png(file: &std::path::Path, img: &egui::ColorImage) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(d) = file.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(d)?;
    }
    let out = std::io::BufWriter::new(std::fs::File::create(file)?);
    let mut enc = png::Encoder::new(out, img.resolution()[0] as u32, img.resolution()[1] as u32);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let data: Vec<u8> = img.pixels().iter().flat_map(|p| [p.r(), p.g(), p.b()]).collect();
    enc.write_header()?.write_image_data(&data)?;
    Ok(())
}
