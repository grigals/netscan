//! Building blocks of the settings page and the device window.

use super::*;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

pub const CARD: Color32 = Color32::from_rgb(0xfc, 0xfc, 0xfc);
pub const CARD_EDGE: Color32 = Color32::from_rgb(0xe4, 0xe5, 0xe8);
pub const PAGE: Color32 = Color32::from_rgb(0xf3, 0xf4, 0xf6);
pub const MUTED: Color32 = Color32::from_rgb(0x66, 0x6c, 0x75);

/// How much of the desktop shows through, in percent; 0 is a solid window.
static SEE_THROUGH: AtomicU8 = AtomicU8::new(0);

pub fn set_glass(cfg: &Config) {
    let rgb = |c: Color32| [c.r(), c.g(), c.b()];
    let on = win::glass(cfg.glass, rgb(PAGE), rgb(TEXT));
    SEE_THROUGH.store(if on { cfg.see_through } else { 0 }, Relaxed);
}

pub fn is_glass() -> bool {
    SEE_THROUGH.load(Relaxed) > 0
}

pub fn page_fill() -> Color32 {
    PAGE.gamma_multiply(1.0 - f32::from(SEE_THROUGH.load(Relaxed)) / 100.0)
}

/// Lies on the page, and stays a little easier to read on.
pub fn card_fill() -> Color32 {
    CARD.gamma_multiply(1.0 - f32::from(SEE_THROUGH.load(Relaxed)) / 125.0)
}

/// The mark of a watched device; an outline while it is not.
pub fn star(p: &Painter, c: Pos2, size: f32, on: bool, hover: bool) {
    let gold = Color32::from_rgb(0xe3, 0xa0, 0x08);
    let pts: Vec<Pos2> = (0..10)
        .map(|k| {
            let a = (k as f32 / 10.0 - 0.25) * std::f32::consts::TAU;
            c + vec2(a.cos(), a.sin()) * if k % 2 == 0 { size } else { size * 0.45 }
        })
        .collect();
    if on {
        let mut m = egui::Mesh::default();
        m.colored_vertex(c, gold);
        pts.iter().for_each(|q| m.colored_vertex(*q, gold));
        (0..10).for_each(|k| m.add_triangle(0, k + 1, (k + 1) % 10 + 1));
        p.add(m);
    }
    let edge = if on || hover { gold } else { Color32::from_rgb(0xc2, 0xc7, 0xce) };
    p.add(egui::Shape::closed_line(pts, Stroke::new(1.2, edge)));
}

fn round_button(ui: &mut Ui, tip: &str, role: egui::WidgetInfo) -> Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
    resp.widget_info(|| role.clone());
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(r, 6.0, Color32::from_rgb(0xe3, 0xe5, 0xe8));
    }
    resp.on_hover_text(tip)
}

pub fn close_button(ui: &mut Ui) -> bool {
    let resp = round_button(ui, "Close (Esc)", egui::WidgetInfo::labeled(egui::Role::Button, true, "Close"));
    let (p, c) = (ui.painter(), resp.rect.center());
    for d in [vec2(5.0, 5.0), vec2(5.0, -5.0)] {
        p.line_segment([c - d, c + d], Stroke::new(1.5, TEXT));
    }
    resp.clicked()
}

pub fn star_button(ui: &mut Ui, on: bool) -> bool {
    let tip = if on { "Watched; click to stop" } else { "Watch this device" };
    let resp = round_button(ui, tip, egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, "Watch"));
    star(ui.painter(), resp.rect.center(), 8.0, on, resp.hovered());
    resp.clicked()
}

/// Marks what has not been tried much yet. Draws left of `right`, the middle of its right end.
pub fn beta(p: &Painter, right: Pos2) {
    let text = p.layout_no_wrap("BETA".to_owned(), semibold(9.5), DARK_AMBER);
    let size = text.size() + vec2(12.0, 4.0);
    let r = Rect::from_min_size(right - vec2(size.x, size.y / 2.0), size);
    p.rect_filled(r, 7.0, Color32::from_rgb(0xff, 0xf0, 0xd1));
    p.galley(r.center() - text.size() / 2.0, text, DARK_AMBER);
}

pub fn heading_beta(ui: &mut Ui, text: &str, size: f32) {
    ui.horizontal(|ui| {
        heading(ui, text, size);
        let (r, _) = ui.allocate_exact_size(vec2(38.0, 16.0), Sense::hover());
        beta(ui.painter(), r.right_center());
    });
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

pub fn heading(ui: &mut Ui, text: &str, size: f32) {
    ui.label(RichText::new(text).font(semibold(size)));
}

pub fn muted(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).color(MUTED).size(11.5));
}

/// An on/off switch; true when it was clicked.
pub fn switch(ui: &mut Ui, on: &mut bool, name: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(38.0, 20.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, *on, name));
    let p = ui.painter();
    let track = r.shrink(0.5);
    if *on {
        p.rect_filled(track, 10.0, if resp.hovered() { Color32::from_rgb(0x2b, 0x7c, 0xd3) } else { BLUE });
        p.circle_filled(pos2(track.max.x - 10.0, track.center().y), 6.0, Color32::WHITE);
    } else {
        p.rect_filled(track, 10.0, if resp.hovered() { Color32::from_rgb(0xec, 0xed, 0xef) } else { Color32::WHITE });
        p.rect_stroke(track, 10.0, Stroke::new(1.0, FAINT), StrokeKind::Inside);
        p.circle_filled(pos2(track.min.x + 10.0, track.center().y), 5.0, MUTED);
    }
    if resp.has_focus() {
        p.rect_stroke(r.expand(2.0), 12.0, Stroke::new(1.5, BLUE), StrokeKind::Inside);
    }
    resp.clicked()
}

/// A rounded box across the whole width.
pub fn card(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(card_fill())
        .stroke(Stroke::new(1.0, CARD_EDGE))
        .corner_radius(8.0)
        .inner_margin(egui::Margin::symmetric(16, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
}

pub fn section(ui: &mut Ui, title: &str) {
    ui.add_space(14.0);
    heading(ui, title, 13.0);
    ui.add_space(4.0);
}

pub fn section_beta(ui: &mut Ui, title: &str) {
    ui.add_space(14.0);
    heading_beta(ui, title, 13.0);
    ui.add_space(4.0);
}

pub fn divider(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, CARD_EDGE));
}

/// One setting: what it is on the left, its control on the right.
pub fn row(ui: &mut Ui, title: &str, hint: &str, control: impl FnOnce(&mut Ui)) {
    let height = if hint.is_empty() { 38.0 } else { 50.0 };
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let y = if hint.is_empty() { r.center().y } else { r.center().y - 9.0 };
    ui.painter().text(pos2(r.min.x, y), Align2::LEFT_CENTER, title, FontId::proportional(13.0), TEXT);
    if !hint.is_empty() {
        ui.painter().text(pos2(r.min.x, r.center().y + 9.0), Align2::LEFT_CENTER, hint, FontId::proportional(11.5), MUTED);
    }
    let mut right = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::right_to_left(Align::Center)));
    control(&mut right);
}

pub fn switch_row(ui: &mut Ui, title: &str, hint: &str, on: &mut bool) -> bool {
    let mut hit = false;
    row(ui, title, hint, |ui| {
        hit = switch(ui, on, title);
        ui.label(RichText::new(if *on { "On" } else { "Off" }).color(MUTED));
    });
    hit
}
