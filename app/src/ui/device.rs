//! The device window, with a live ping graph.

use super::widgets::*;
use super::*;
use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering as Atomic};

pub const POINTS: usize = 60;

type Samples = Mutex<VecDeque<Option<u32>>>;

/// Asks one device every second until it is dropped.
pub struct Live {
    samples: Arc<Samples>,
    stop: Arc<AtomicBool>,
}

impl Live {
    pub(super) fn start(
        ip: u32,
        s: &Arc<Shared>,
        ctx: &egui::Context,
        window: egui::ViewportId,
    ) -> Self {
        let live = Live {
            samples: Arc::default(),
            stop: Arc::default(),
        };
        let (samples, stop, s, ctx) = (
            live.samples.clone(),
            live.stop.clone(),
            s.clone(),
            ctx.clone(),
        );
        std::thread::spawn(move || {
            while !stop.load(Atomic::Relaxed) {
                let start = Instant::now();
                let adapter = s.state().adapter.clone();
                let ms = adapter.and_then(|a| net::echo(ip, &a, 1000));
                if stop.load(Atomic::Relaxed) {
                    return;
                }
                push(&samples, ms);
                ctx.request_repaint_of(window);
                std::thread::sleep(Duration::from_secs(1).saturating_sub(start.elapsed()));
            }
        });
        live
    }

    /// Made-up answers for pictures.
    pub(super) fn demo() -> Self {
        let live = Live {
            samples: Arc::default(),
            stop: Arc::default(),
        };
        for i in 0..POINTS as u32 {
            let ms = 9 + (i * 37 + i * i * 11) % 13 + if i % 17 == 9 { 34 } else { 0 };
            push(&live.samples, (i != 22 && i != 47).then_some(ms));
        }
        live
    }

    pub(super) fn samples(&self) -> Vec<Option<u32>> {
        self.samples
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .copied()
            .collect()
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.stop.store(true, Atomic::Relaxed);
    }
}

fn push(samples: &Samples, ms: Option<u32>) {
    let mut v = samples.lock().unwrap_or_else(|e| e.into_inner());
    if v.len() >= POINTS {
        v.pop_front();
    }
    v.push_back(ms);
}

#[derive(Debug, PartialEq)]
struct Summary {
    now: Option<u32>,
    average: Option<u32>,
    best: Option<u32>,
    worst: Option<u32>,
    /// Mean change from one answer to the next.
    jitter: Option<u32>,
    loss: u32,
}

fn summary(v: &[Option<u32>]) -> Summary {
    let ok: Vec<u32> = v.iter().flatten().copied().collect();
    let n = ok.len() as u64;
    let steps: Vec<u64> = ok.windows(2).map(|w| w[0].abs_diff(w[1]) as u64).collect();
    Summary {
        now: v.last().copied().flatten(),
        average: (n > 0).then(|| (ok.iter().map(|x| *x as u64).sum::<u64>() / n) as u32),
        best: ok.iter().min().copied(),
        worst: ok.iter().max().copied(),
        jitter: (!steps.is_empty())
            .then(|| (steps.iter().sum::<u64>() / steps.len() as u64) as u32),
        loss: if v.is_empty() {
            0
        } else {
            ((v.len() - ok.len()) * 100 / v.len()) as u32
        },
    }
}

pub struct Properties {
    key: RowKey,
    user: String,
    /// The name of a tag being made.
    new_tag: String,
    /// The window with the icons is open.
    pub choosing_icon: bool,
    /// Drawn at least once, so the click that opened it is over.
    shown: bool,
    live: Live,
}

/// What to call a device: your own text first.
pub fn name_of(d: &Device) -> String {
    d.label()
}

impl Properties {
    pub fn new(d: &Device, s: &Arc<Shared>, ctx: &egui::Context) -> Self {
        let live = if s.demo {
            Live::demo()
        } else {
            Live::start(d.ip, s, ctx, egui::ViewportId::ROOT)
        };
        Properties {
            key: d.key(),
            user: d.user.clone(),
            new_tag: String::new(),
            choosing_icon: false,
            shown: false,
            live,
        }
    }
}

impl App {
    pub(super) fn properties_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut p) = self.properties.take() else {
            return;
        };
        let dev = self
            .s
            .state()
            .devices
            .iter()
            .find(|d| d.key() == p.key)
            .cloned();
        let Some(mut dev) = dev else { return };
        let chosen = crate::icons::chosen(&self.cfg.icons, &dev.mac);
        dev.icon = chosen.map(|c| c.glyph);
        let v: Vec<Option<u32>> = p.live.samples();
        let (mut done, mut left, mut watch, mut trace) = (false, false, false, false);
        let frame = egui::Frame::window(&ctx.global_style())
            .fill(pal::solid())
            .inner_margin(egui::Margin::same(14));
        let window = dialog(ctx, "Device")
            .title_bar(false)
            .frame(frame)
            .show(ctx, |ui| {
                let room = ctx.content_rect().size();
                ui.set_width((room.x - 60.0).clamp(320.0, 720.0));
                ScrollArea::vertical()
                    .max_height((room.y - 60.0).max(120.0))
                    .min_scrolled_height((room.y - 60.0).max(120.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (r, hit) =
                                ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
                            hit.widget_info(|| {
                                egui::WidgetInfo::labeled(egui::Role::Button, true, "Change icon")
                            });
                            tile(ui.painter(), r, &dev);
                            if hit.has_focus() {
                                let ring = Stroke::new(1.5, pal::accent());
                                ui.painter()
                                    .rect_stroke(r, 8.0, ring, egui::StrokeKind::Outside);
                            }
                            p.choosing_icon |= hit.on_hover_text("Change icon").clicked();
                            heading(ui, &name_of(&dev), SUBHEAD);
                            let state = if !dev.active {
                                "Offline"
                            } else if dev.unstable() {
                                "Unstable"
                            } else {
                                "Online"
                            };
                            ui.label(
                                RichText::new(state)
                                    .color(state_colour(&dev))
                                    .font(body(-1.0)),
                            );
                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                done = close_button(ui);
                                watch = star_button(ui, store::watches(&self.cfg.watch, &dev));
                                trace = icon_button(ui, true, ic::ROUTE, "Trace route (beta)")
                                    .clicked();
                            });
                        });
                        ui.add_space(6.0);
                        if let Some(problem) = &dev.problem {
                            card(ui, |ui| problem_card(ui, problem));
                            ui.add_space(8.0);
                        }
                        card(ui, |ui| ping_card(ui, &v, dev.active));
                        ui.add_space(8.0);
                        card(ui, |ui| {
                            ui.spacing_mut().item_spacing.x = 28.0;
                            ui.columns(2, |col| {
                                col.iter_mut()
                                    .for_each(|ui| ui.spacing_mut().item_spacing.x = 8.0);
                                let ui = &mut col[0];
                                ui.spacing_mut().item_spacing.y = 0.0;
                                for c in [Col::Ip, Col::Mac] {
                                    let mut copy = false;
                                    detail(ui, c.title(), |ui| {
                                        let tip = format!("Copy {}", c.title());
                                        copy = icon_button(ui, true, ic::COPY, &tip).clicked();
                                        value(ui, &dev.cell(c));
                                    });
                                    divider(ui);
                                    if copy {
                                        ctx.copy_text(dev.cell(c));
                                        self.note = format!("{} copied", c.title());
                                    }
                                }
                                for (title, c) in [("Name", Col::Name), ("Maker", Col::Company)] {
                                    detail(ui, title, |ui| value(ui, &dev.cell(c)));
                                    divider(ui);
                                }
                                detail(ui, "Friendly name", |ui| {
                                    let r = ui.add(
                                        TextEdit::singleline(&mut p.user)
                                            .desired_width(190.0)
                                            .hint_text("a name or note"),
                                    );
                                    left = r.lost_focus();
                                    if r.changed() {
                                        if let Some(d) = self
                                            .s
                                            .state()
                                            .devices
                                            .iter_mut()
                                            .find(|d| d.key() == p.key)
                                        {
                                            d.user = p.user.trim().to_owned();
                                        }
                                        self.s.changed();
                                    }
                                });
                                let ui = &mut col[1];
                                ui.spacing_mut().item_spacing.y = 0.0;
                                let rest = [
                                    ("Reliability", Col::Reliability),
                                    ("First seen", Col::First),
                                    ("Last seen", Col::Last),
                                    ("Times seen", Col::Count),
                                    ("Information", Col::Info),
                                ];
                                for (i, (title, c)) in rest.into_iter().enumerate() {
                                    if i > 0 {
                                        divider(ui);
                                    }
                                    detail(ui, title, |ui| value(ui, &dev.cell(c)));
                                }
                            });
                        });
                        ui.add_space(8.0);
                        card(ui, |ui| self.device_tags(ui, &dev.mac, &mut p.new_tag));
                    });
            });
        // A click elsewhere in the app closes it, unless another window lies on top.
        let away = window.is_some_and(|w| w.response.clicked_elsewhere());
        done |= away && p.shown && !p.choosing_icon && self.route.is_none();
        p.shown = true;
        if p.choosing_icon {
            let current = chosen.map(|c| c.key);
            if let Some(key) = self.icon_window(ctx, &mut p.choosing_icon, current) {
                self.set_icon(&[dev.mac], key);
            }
        }
        if watch {
            self.toggle_watch(&dev);
        }
        if trace {
            self.open_route(ctx, Some(dev.ip));
        }
        if left || done {
            self.s.save();
        }
        if !done {
            self.properties = Some(p);
        }
    }
}

impl App {
    /// The window with every icon to pick from; picking one closes it.
    fn icon_window(
        &mut self,
        ctx: &egui::Context,
        open: &mut bool,
        current: Option<&str>,
    ) -> Option<Option<&'static str>> {
        let (mut picked, mut cancel) = (None, false);
        let frame = egui::Frame::window(&ctx.global_style())
            .fill(pal::solid())
            .inner_margin(egui::Margin::same(14));
        dialog(ctx, "Choose Icon")
            .title_bar(false)
            .frame(frame)
            // It stays above the device window, whichever is clicked.
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                let room = ctx.content_rect().size();
                ui.set_width((room.x - 60.0).clamp(320.0, 600.0));
                ui.horizontal(|ui| {
                    heading(ui, "Choose Icon", SUBHEAD);
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        cancel = close_button(ui);
                    });
                });
                ui.add_space(8.0);
                ScrollArea::vertical()
                    .max_height((room.y - 120.0).max(120.0))
                    .min_scrolled_height((room.y - 120.0).max(120.0))
                    .show(ui, |ui| picked = icon_grid(ui, current, true));
            });
        *open = !cancel && picked.is_none();
        picked
    }
}

fn detail(ui: &mut Ui, title: &str, right: impl FnOnce(&mut Ui)) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 29.0), Sense::hover());
    ui.painter().text(
        pos2(r.min.x, r.center().y),
        Align2::LEFT_CENTER,
        title,
        body(0.0),
        pal::muted(),
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(r)
            .layout(egui::Layout::right_to_left(Align::Center)),
    );
    right(&mut child);
}

/// Text that can be selected and copied.
fn value(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(text).selectable(true).truncate());
}

fn problem_card(ui: &mut Ui, p: &crate::problems::Problem) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
        icon_at(ui.painter(), r.center(), ic::PROBLEM, 15.0, pal::red());
        heading_beta(ui, p.kind.title(), -1.0);
    });
    ui.add(egui::Label::new(&p.text).wrap());
    ui.add_space(2.0);
}

pub fn ms(x: Option<u32>) -> String {
    match x {
        None => "\u{2013}".to_owned(),
        Some(0) => "<1 ms".to_owned(),
        Some(x) => format!("{x} ms"),
    }
}

fn ping_card(ui: &mut Ui, v: &[Option<u32>], active: bool) {
    let s = summary(v);
    ui.horizontal(|ui| {
        heading(ui, "Live ping", -1.0);
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            muted(ui, "last 60 pings")
        });
    });
    graph(ui, v, active);
    ui.add_space(4.0);
    let tiles = [
        ("Now", ms(s.now), pal::blue()),
        ("Average", ms(s.average), pal::text()),
        ("Best", ms(s.best), pal::text()),
        ("Worst", ms(s.worst), pal::text()),
        ("Jitter", ms(s.jitter), pal::text()),
        (
            "Lost",
            format!("{}%", s.loss),
            if s.loss > 0 { pal::red() } else { pal::text() },
        ),
    ];
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::hover());
    let w = r.width() / tiles.len() as f32;
    for (i, (name, text, color)) in tiles.iter().enumerate() {
        let x = r.min.x + i as f32 * w;
        ui.painter().text(
            pos2(x, r.min.y + 8.0),
            Align2::LEFT_CENTER,
            name,
            body(-2.0),
            pal::muted(),
        );
        ui.painter().text(
            pos2(x, r.min.y + 27.0),
            Align2::LEFT_CENTER,
            text,
            bold(2.0),
            *color,
        );
    }
}

/// The top of the scale: a round number a little above the slowest answer.
pub fn scale(worst: u32) -> u32 {
    let need = (worst as f32 * 1.15) as u32;
    [10, 20, 50, 100, 200, 500, 1000]
        .into_iter()
        .find(|t| *t >= need)
        .unwrap_or(2000)
}

fn graph(ui: &mut Ui, v: &[Option<u32>], active: bool) {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 130.0), Sense::hover());
    let plot = Rect::from_min_max(
        pos2(r.min.x + 36.0, r.min.y + 8.0),
        pos2(r.max.x - 4.0, r.max.y - 8.0),
    );
    let p = ui.painter();
    let top = scale(v.iter().flatten().max().copied().unwrap_or(0));
    for k in 0..3 {
        let y = plot.min.y + plot.height() * k as f32 / 2.0;
        p.hline(plot.x_range(), y, Stroke::new(1.0, pal::line()));
        let t = format!("{}", top * (2 - k) / 2);
        p.text(
            pos2(plot.min.x - 8.0, y),
            Align2::RIGHT_CENTER,
            t,
            body(-2.0),
            pal::muted(),
        );
    }
    if v.iter().flatten().next().is_none() {
        let t = match (v.len() < 4, active) {
            (true, _) => "Measuring...",
            (_, true) => "This device does not answer ping",
            _ => "No answer",
        };
        p.text(
            plot.center(),
            Align2::CENTER_CENTER,
            t,
            body(-1.0),
            pal::muted(),
        );
        return;
    }
    let step = plot.width() / (POINTS - 1) as f32;
    let x = |i: usize| plot.max.x - (v.len() - 1 - i) as f32 * step;
    let y = |ms: u32| plot.max.y - plot.height() * (ms as f32 / top as f32).min(1.0);
    // Lost answers: a soft red band.
    for (i, _) in v.iter().enumerate().filter(|(_, s)| s.is_none()) {
        let band = Rect::from_center_size(
            pos2(x(i), plot.center().y),
            vec2(step.max(3.0), plot.height()),
        );
        p.rect_filled(band.intersect(plot), 0.0, pal::red().gamma_multiply(0.18));
    }
    // Each unbroken run: a filled area and a line.
    let mut run: Vec<Pos2> = Vec::new();
    for i in 0..=v.len() {
        if let Some(Some(ms)) = v.get(i) {
            run.push(pos2(x(i), y(*ms)));
            continue;
        }
        if run.len() > 1 {
            let mut mesh = egui::Mesh::default();
            let shade = |alpha| pal::blue().gamma_multiply_u8(alpha);
            for (k, a) in run.iter().enumerate() {
                mesh.colored_vertex(*a, shade(64));
                mesh.colored_vertex(pos2(a.x, plot.max.y), shade(6));
                if k > 0 {
                    let b = 2 * k as u32;
                    mesh.add_triangle(b - 2, b - 1, b);
                    mesh.add_triangle(b - 1, b, b + 1);
                }
            }
            p.add(egui::Shape::mesh(mesh));
            p.add(egui::Shape::line(
                std::mem::take(&mut run),
                Stroke::new(1.8, pal::blue()),
            ));
        } else if let Some(a) = run.pop() {
            p.circle_filled(a, 1.8, pal::blue());
        }
    }
    if let Some(Some(ms)) = v.last() {
        let c = pos2(x(v.len() - 1), y(*ms));
        p.circle_filled(c, 6.0, pal::blue().gamma_multiply(0.2));
        p.circle_filled(c, 3.2, pal::blue());
    }
    if let Some(h) = resp.hover_pos().filter(|h| plot.contains(*h)) {
        let back = ((plot.max.x - h.x) / step).round() as usize;
        if let Some(i) = (v.len() - 1).checked_sub(back) {
            p.vline(x(i), plot.y_range(), Stroke::new(1.0, pal::faint()));
            let t = v[i].map_or("No answer".to_owned(), |ms| format!("{ms} ms"));
            resp.on_hover_text_at_pointer(format!("{t}, {back} pings ago"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_counts_losses_but_does_not_average_them() {
        let s = summary(&[Some(10), None, Some(20), Some(30)]);
        assert_eq!(
            s,
            Summary {
                now: Some(30),
                average: Some(20),
                best: Some(10),
                worst: Some(30),
                jitter: Some(10),
                loss: 25
            }
        );
        assert_eq!(summary(&[None]).loss, 100);
        assert_eq!(summary(&[]).average, None);
    }

    #[test]
    fn scale_leaves_room() {
        assert_eq!(
            (scale(0), scale(8), scale(46), scale(1000)),
            (10, 10, 100, 2000)
        );
    }

    #[test]
    fn only_the_last_sixty_are_kept() {
        let s = Samples::default();
        (0..100).for_each(|i| push(&s, Some(i)));
        let v = s.lock().unwrap();
        assert_eq!((v.len(), v.back()), (POINTS, Some(&Some(99))));
    }
}
