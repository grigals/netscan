//! The trace route window: each router on the way, with its losses and answer times.

use super::widgets::*;
use super::*;
use crate::route::{Hop, Tracer};

pub struct RouteWindow {
    /// The address or name, as typed.
    target: String,
    tracer: Option<Tracer>,
    error: String,
}

/// Room between columns.
const GAP: f32 = 10.0;

/// Columns: title, width, right-aligned.
const COLUMNS: [(&str, f32, bool); 9] = [
    ("#", 26.0, true),
    ("Address", 118.0, false),
    ("Name", 170.0, false),
    ("Loss", 50.0, true),
    ("Sent", 44.0, true),
    ("Last", 58.0, true),
    ("Avg", 58.0, true),
    ("Best", 58.0, true),
    ("Worst", 58.0, true),
];

impl RouteWindow {
    pub fn new(target: Option<u32>) -> Self {
        RouteWindow {
            target: target.map(net::ip_str).unwrap_or_default(),
            tracer: None,
            error: String::new(),
        }
    }

    /// Starts again with what is typed.
    fn start(&mut self, s: &Arc<Shared>, ctx: &egui::Context) {
        self.tracer = None;
        self.error.clear();
        let Some(dest) = net::resolve(&self.target) else {
            self.error = "Type an IPv4 address or a name.".to_owned();
            return;
        };
        if s.demo {
            self.tracer = Some(Tracer::demo(dest));
            return;
        }
        let Some(adapter) = s.state().adapter.clone() else {
            self.error = "No network connection was found.".to_owned();
            return;
        };
        let ctx = ctx.clone();
        self.tracer = Some(Tracer::start(dest, adapter, move || ctx.request_repaint()));
    }
}

impl App {
    /// Opens the window for the selected device, and starts at once.
    pub(super) fn open_route(&mut self, ctx: &egui::Context, ip: Option<u32>) {
        let mut w = RouteWindow::new(ip);
        if ip.is_some() {
            w.start(&self.s, ctx);
        }
        self.route = Some(w);
    }

    pub(super) fn route_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.route.take() else {
            return;
        };
        let mut done = false;
        let frame = egui::Frame::window(&ctx.global_style())
            .fill(pal::solid())
            .inner_margin(egui::Margin::same(14));
        dialog(ctx, "Trace route")
            .title_bar(false)
            .frame(frame)
            .show(ctx, |ui| {
                let wide = COLUMNS.iter().map(|c| c.1 + GAP).sum::<f32>();
                ui.set_width(wide + 32.0);
                ui.horizontal(|ui| {
                    heading_beta(ui, "Trace route", SUBHEAD);
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        done = close_button(ui);
                    });
                });
                muted(
                    ui,
                    "Every router on the way, asked again each second. Loss at one router \
                     but not after it is usually harmless: routers answer these last.",
                );
                ui.add_space(8.0);
                let mut go = false;
                ui.horizontal(|ui| {
                    let field = ui.add(
                        TextEdit::singleline(&mut w.target)
                            .desired_width(260.0)
                            .hint_text("address or name, such as 192.168.1.1"),
                    );
                    go = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    let (glyph, text) = if w.tracer.is_some() {
                        (ic::SYNC, "Start again")
                    } else {
                        (ic::PLAY, "Start")
                    };
                    go |= button(ui, Some(glyph), text, Look::Primary).clicked();
                    if w.tracer.is_some() && ui.button("Stop").clicked() {
                        w.tracer = None;
                    }
                });
                if go {
                    w.start(&self.s, ctx);
                }
                if !w.error.is_empty() {
                    ui.colored_label(pal::red(), &w.error);
                }
                ui.add_space(8.0);
                if let Some(t) = &w.tracer {
                    card(ui, |ui| hops(ui, t));
                }
            });
        if !done {
            self.route = Some(w);
        }
    }
}

fn hops(ui: &mut Ui, t: &Tracer) {
    let trace = t.trace();
    egui::Grid::new("hops")
        .striped(true)
        .spacing(vec2(GAP, 6.0))
        .show(ui, |ui| {
            for (title, width, right) in COLUMNS {
                cell(
                    ui,
                    width,
                    right,
                    RichText::new(title).color(pal::muted()).font(body(-2.0)),
                );
            }
            ui.end_row();
            for (i, h) in trace.shown().iter().enumerate() {
                row(ui, i + 1, h);
            }
        });
    let note = match (trace.reached, trace.rounds) {
        (_, 0) => "Asking...".to_owned(),
        (Some(_), n) => format!("Reached {} after {n} rounds", net::ip_str(t.dest)),
        (None, n) => format!(
            "{} has not answered yet ({n} rounds); it may ignore echo requests",
            net::ip_str(t.dest)
        ),
    };
    ui.add_space(4.0);
    muted(ui, &note);
}

fn row(ui: &mut Ui, n: usize, h: &Hop) {
    let silent = h.addr.is_none();
    let ink = if silent { pal::faint() } else { pal::text() };
    let text = |t: String| RichText::new(t).color(ink);
    let loss = h.loss();
    let loss_ink = match loss {
        0 => ink,
        1..=10 => pal::dark_amber(),
        _ => pal::red(),
    };
    let values = [
        text(n.to_string()),
        text(h.addr.map_or("*".to_owned(), net::ip_str)),
        text(if silent {
            "no answer".to_owned()
        } else {
            h.name.clone()
        }),
        RichText::new(format!("{loss}%")).color(loss_ink),
        text(h.sent.to_string()),
        text(device::ms(h.last)),
        text(device::ms(h.average())),
        text(device::ms(h.best)),
        text(device::ms(h.worst)),
    ];
    for ((_, width, right), v) in COLUMNS.into_iter().zip(values) {
        cell(ui, width, right, v);
    }
    ui.end_row();
}

fn cell(ui: &mut Ui, width: f32, right: bool, text: RichText) {
    let layout = if right {
        egui::Layout::right_to_left(Align::Center)
    } else {
        egui::Layout::left_to_right(Align::Center)
    };
    ui.allocate_ui_with_layout(vec2(width, 18.0), layout, |ui| {
        ui.set_width(width);
        ui.add(egui::Label::new(text).truncate());
    });
}
