//! The mini monitor: a small window in a corner with the live ping of watched devices.

use super::device::{Live, POINTS, ms, name_of, scale};
use super::widgets::*;
use super::*;
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering as Atomic};

const WIDTH: f32 = 292.0;
const HEAD_HEIGHT: f32 = 34.0;
const LINE: f32 = 42.0;
const MARGIN: f32 = 8.0;
const SOLID: u8 = 222;
/// More would no longer be mini.
const MOST: usize = 8;

fn window_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("mini-monitor")
}

/// What the small window needs; it paints on its own, also while the main one is hidden.
pub struct Mini {
    s: Arc<Shared>,
    lives: Mutex<HashMap<RowKey, Live>>,
    start: Pos2,
    close: AtomicBool,
    open_main: AtomicBool,
}

/// The watched devices, those that are here first.
fn watched(devices: &[Device], watch: &[String]) -> Vec<Device> {
    let mut list: Vec<Device> = devices
        .iter()
        .filter(|d| store::watches(watch, d))
        .cloned()
        .collect();
    list.sort_by_key(|d| (!d.active, d.ip));
    list.truncate(MOST);
    list
}

fn size(devices: usize) -> Vec2 {
    vec2(WIDTH, HEAD_HEIGHT + LINE * devices.max(1) as f32 + MARGIN)
}

impl Mini {
    fn devices(&self) -> Vec<Device> {
        let watch = self.s.config().watch.clone();
        let mut list = watched(&self.s.state().devices, &watch);
        let icons = &self.s.config().icons;
        for d in &mut list {
            d.icon = crate::icons::chosen(icons, &d.mac).map(|c| c.glyph);
        }
        list
    }

    /// The last pings of each device; starts and stops asking as devices come and go.
    fn samples(&self, list: &[Device], ctx: &egui::Context) -> Vec<Vec<Option<u32>>> {
        let mut lives = self.lives.lock().unwrap_or_else(|e| e.into_inner());
        lives.retain(|k, _| list.iter().any(|d| d.key() == *k));
        list.iter()
            .map(|d| {
                let new = || {
                    if self.s.demo {
                        Live::demo()
                    } else {
                        Live::start(d.ip, &self.s, ctx, window_id())
                    }
                };
                lives.entry(d.key()).or_insert_with(new).samples()
            })
            .collect()
    }

    fn ui(&self, ui: &mut Ui, rect: Rect) {
        let ctx = ui.ctx().clone();
        let list = self.devices();
        let samples = self.samples(&list, &ctx);
        // Nothing is blurred behind a window that is not in front, so it is less clear than glass.
        let rim = Stroke::new(1.0, pal::rim());
        ui.painter().rect(
            rect,
            R_WINDOW,
            pal::alpha(pal::page(), SOLID),
            rim,
            StrokeKind::Inside,
        );
        let whole = ui.interact(rect, ui.scope_id().with("mini"), Sense::DRAG | Sense::CLICK);
        if whole.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if whole.double_clicked() {
            self.open_main.store(true, Atomic::Relaxed);
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
        let p = ui.painter();
        let middle = rect.min.y + HEAD_HEIGHT / 2.0 + 2.0;
        logo(
            p,
            Rect::from_center_size(pos2(rect.min.x + 20.0, middle), Vec2::splat(16.0)),
        );
        p.text(
            pos2(rect.min.x + 36.0, middle),
            Align2::LEFT_CENTER,
            "Monitored devices",
            bold(-1.0),
            pal::muted(),
        );
        let corner = Rect::from_center_size(pos2(rect.max.x - 22.0, middle), Vec2::splat(34.0));
        let mut top = ui.new_child(egui::UiBuilder::new().max_rect(corner));
        if icon_button(&mut top, true, ic::CLOSE, "Close").clicked()
            || ui.input(|i| i.viewport().close_requested())
        {
            self.close.store(true, Atomic::Relaxed);
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
        let p = ui.painter();
        if list.is_empty() {
            let at = pos2(rect.center().x, rect.min.y + HEAD_HEIGHT + LINE / 2.0);
            let text = "Click the star next to a device to see it here";
            p.text(at, Align2::CENTER_CENTER, text, body(-2.0), pal::faint());
        }
        for (i, (d, v)) in list.iter().zip(&samples).enumerate() {
            let min = pos2(
                rect.min.x + MARGIN,
                rect.min.y + HEAD_HEIGHT + i as f32 * LINE,
            );
            line(
                p,
                Rect::from_min_size(min, vec2(rect.width() - 2.0 * MARGIN, LINE - 2.0)),
                d,
                v,
            );
        }
    }
}

/// One device: what it is, its name, the last minute, and how long it takes to answer.
fn line(p: &Painter, r: Rect, d: &Device, v: &[Option<u32>]) {
    const GRAPH: f32 = 76.0;
    const NOW: f32 = 54.0;
    p.rect_filled(r, R_WIDGET, pal::card());
    tile(
        p,
        Rect::from_center_size(pos2(r.min.x + 20.0, r.center().y), Vec2::splat(26.0)),
        d,
    );
    let room = r.width() - 42.0 - GRAPH - NOW - 10.0;
    one_line(
        p,
        pos2(r.min.x + 42.0, r.center().y),
        &name_of(d),
        body(-1.0),
        pal::text(),
        room,
    );
    let end = r.max.x - NOW;
    graph(
        p,
        Rect::from_min_max(pos2(end - GRAPH, r.min.y + 9.0), pos2(end, r.max.y - 9.0)),
        v,
    );
    let now = v.last().copied().flatten();
    let (text, ink) = match now {
        None if !d.active => ("offline".to_owned(), pal::red()),
        None => (ms(None), pal::faint()),
        now => (ms(now), pal::blue()),
    };
    p.text(
        pos2(r.max.x - 8.0, r.center().y),
        Align2::RIGHT_CENTER,
        text,
        bold(-1.0),
        ink,
    );
}

/// The last pings as a line; red where an answer is missing.
fn graph(p: &Painter, r: Rect, v: &[Option<u32>]) {
    let top = scale(v.iter().flatten().max().copied().unwrap_or(0)) as f32;
    let step = r.width() / (POINTS - 1) as f32;
    let x = |i: usize| r.max.x - (v.len() - 1 - i) as f32 * step;
    let mut run = Vec::new();
    for i in 0..=v.len() {
        match v.get(i) {
            Some(Some(ms)) => run.push(pos2(
                x(i),
                r.max.y - r.height() * (*ms as f32 / top).min(1.0),
            )),
            end => {
                if end.is_some() {
                    p.vline(
                        x(i),
                        r.y_range(),
                        Stroke::new(1.5, pal::alpha(pal::red(), 60)),
                    );
                }
                p.add(egui::Shape::line(
                    std::mem::take(&mut run),
                    Stroke::new(1.5, pal::blue()),
                ));
            }
        }
    }
}

impl App {
    pub(super) fn toggle_mini(&mut self, ctx: &egui::Context) {
        self.cfg.mini = !self.cfg.mini;
        self.push();
        ctx.request_repaint();
    }

    /// What was asked for in the small window or the tray menu.
    pub(super) fn mini_wishes(&mut self, ctx: &egui::Context) {
        let mut change = win::mini_wish();
        if let Some(m) = &self.mini {
            change |= m.close.swap(false, Atomic::Relaxed);
            if m.open_main.swap(false, Atomic::Relaxed) {
                win::show_main();
            }
        }
        if change {
            self.toggle_mini(ctx);
        }
        if self.hidden && self.cfg.mini != self.mini.is_some() {
            // Windows are only opened and closed while painting.
            ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        }
    }

    /// Where it was last, or the lower right corner.
    fn mini_start(&self, ctx: &egui::Context) -> Pos2 {
        const FROM_EDGE: Vec2 = vec2(16.0, 64.0); // above the taskbar
        let scale = ctx.pixels_per_point();
        let last = self.cfg.mini_at.filter(|[x, y]| {
            win::on_screen((x + WIDTH / 2.0) * scale, (y + HEAD_HEIGHT / 2.0) * scale)
        });
        if let Some([x, y]) = last {
            return pos2(x, y);
        }
        let screen = ctx
            .input(|i| i.viewport().monitor_size)
            .unwrap_or(vec2(1280.0, 720.0));
        let devices = self.s.state().devices.clone();
        (screen - size(watched(&devices, &self.cfg.watch).len()) - FROM_EDGE).to_pos2()
    }

    pub(super) fn mini_window(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if !self.cfg.mini {
            self.mini = None;
            return;
        }
        let start = self
            .mini
            .as_ref()
            .map_or_else(|| self.mini_start(&ctx), |m| m.start);
        let shared = self.s.clone();
        let new = || {
            Arc::new(Mini {
                s: shared,
                lives: Mutex::default(),
                start,
                close: AtomicBool::new(false),
                open_main: AtomicBool::new(false),
            })
        };
        let mini = self.mini.get_or_insert_with(new).clone();
        let size = size(mini.devices().len());
        if self.shot.is_some() {
            // Part of the picture.
            let at = ui.max_rect().max - size - vec2(28.0, 60.0);
            let area = egui::Area::new(egui::Id::unique("mini"))
                .fixed_pos(at)
                .order(egui::Order::Foreground);
            area.show(&ctx, |ui| {
                let rect = Rect::from_min_size(at, size);
                ui.allocate_rect(rect, Sense::hover());
                mini.ui(ui, rect);
            });
            return;
        }
        let window = egui::ViewportBuilder::default()
            .with_title("NetScan mini monitor")
            .with_position(start)
            .with_inner_size(size)
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_taskbar(false)
            .with_active(false)
            .with_always_on_top();
        ctx.show_viewport_deferred(window_id(), window, move |ui, _| {
            mini.ui(ui, ui.max_rect());
            let at = ui
                .input(|i| i.viewport().outer_rect)
                .map(|r| [r.min.x, r.min.y]);
            if at.is_some() {
                mini.s.config().mini_at = at;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_watched_devices_are_shown_and_those_online_first() {
        let s = crate::engine::start_demo();
        let devices = s.state().devices.clone();
        let offline = devices.iter().find(|d| !d.active).unwrap();
        let online = devices.iter().rfind(|d| d.active).unwrap();
        let watch = [net::mac_str(&offline.mac), net::mac_str(&online.mac)];
        let list = watched(&devices, &watch);
        assert_eq!(
            list.iter().map(|d| d.ip).collect::<Vec<_>>(),
            [online.ip, offline.ip]
        );
        assert!(watched(&devices, &[]).is_empty());
    }

    #[test]
    fn a_click_on_the_cross_closes_it() {
        let ctx = egui::Context::default();
        look(&ctx);
        let flag = || AtomicBool::new(false);
        let s = crate::engine::start_demo();
        let m = Mini {
            s,
            lives: Mutex::default(),
            start: Pos2::ZERO,
            close: flag(),
            open_main: flag(),
        };
        let rect = Rect::from_min_size(Pos2::ZERO, size(2));
        let at = pos2(rect.max.x - 22.0, HEAD_HEIGHT / 2.0);
        let press = |pressed| Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        for events in [
            vec![],
            vec![Event::PointerMoved(at)],
            vec![press(true)],
            vec![press(false)],
        ] {
            let input = egui::RawInput {
                screen_rect: Some(rect),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| m.ui(ui, rect));
            out.textures_delta.clear(); // nothing is drawn
        }
        assert!(m.close.load(Atomic::Relaxed));
        assert!(!m.open_main.load(Atomic::Relaxed));
    }

    #[test]
    fn it_stays_small_however_many_are_watched() {
        let s = crate::engine::start_demo();
        let devices = s.state().devices.clone();
        let all: Vec<String> = devices.iter().map(|d| net::mac_str(&d.mac)).collect();
        assert_eq!(watched(&devices, &all).len(), MOST);
        assert_eq!(size(0), size(1));
    }
}
