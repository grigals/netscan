//! The backdrop, the window's own frame, and the controls every screen uses.

use super::*;
use eframe::egui::{Margin, Mesh, Shape, UiBuilder, WidgetInfo};

/// Glyphs of the icon font that comes with Windows.
pub mod ic {
    pub const SEARCH: char = '\u{E721}';
    pub const SETTINGS: char = '\u{E713}';
    pub const COPY: char = '\u{E8C8}';
    pub const SAVE: char = '\u{E74E}';
    pub const REPORT: char = '\u{E8A5}';
    pub const MORE: char = '\u{E712}';
    pub const MENU: char = '\u{E700}';
    pub const COMPACT: char = '\u{E73F}';
    pub const ROOMY: char = '\u{E740}';
    pub const BACK: char = '\u{E72B}';
    pub const CLOSE: char = '\u{E8BB}';
    pub const MIN: char = '\u{E921}';
    pub const MAX: char = '\u{E922}';
    pub const RESTORE: char = '\u{E923}';
    pub const PLAY: char = '\u{E768}';
    pub const STOP: char = '\u{E71A}';
    pub const ALL: char = '\u{E71D}';
    pub const ONLINE: char = '\u{E73E}';
    pub const WARN: char = '\u{E7BA}';
    pub const OFFLINE: char = '\u{E711}';
    pub const STAR: char = '\u{E734}';
    pub const STAR_ON: char = '\u{E735}';
    pub const NEW: char = '\u{E710}';
    pub const MINI: char = '\u{E7C4}';
    pub const NETWORK: char = '\u{E701}';
    pub const BELL: char = '\u{EA8F}';
    pub const COMMAND: char = '\u{E756}';
    pub const BRUSH: char = '\u{E771}';
    pub const INFO: char = '\u{E946}';
    pub const SEEN: char = '\u{E7B3}';
    // Kinds of devices.
    pub const ROUTER: char = '\u{E968}';
    pub const PC: char = '\u{E977}';
    pub const LAPTOP: char = '\u{E7F8}';
    pub const PHONE: char = '\u{E8EA}';
    pub const PRINTER: char = '\u{E749}';
    pub const CAMERA: char = '\u{E722}';
    pub const METER: char = '\u{E945}';
    pub const TV: char = '\u{E7F4}';
    pub const CHIP: char = '\u{E950}';
    pub const DEVICE: char = '\u{E839}';
}

// ---------------------------------------------------------------- backdrop

/// A soft round spot of colour.
fn blob(center: Pos2, radius: f32, c: Color32) -> Shape {
    const AROUND: u32 = 48;
    const RINGS: u32 = 6;
    let mut m = Mesh::default();
    m.colored_vertex(center, c);
    for ring in 1..=RINGS {
        let t = ring as f32 / RINGS as f32;
        let fade = (1.0 - t) * (1.0 - t) * (1.0 + 2.0 * t);
        let colour = pal::alpha(c, (c.a() as f32 * fade) as u8);
        for i in 0..AROUND {
            let a = i as f32 / AROUND as f32 * std::f32::consts::TAU;
            m.colored_vertex(center + vec2(a.cos(), a.sin()) * radius * t, colour);
        }
    }
    for i in 0..AROUND {
        m.add_triangle(0, 1 + i, 1 + (i + 1) % AROUND);
    }
    for ring in 0..RINGS - 1 {
        for i in 0..AROUND {
            let (a, b) = (1 + ring * AROUND + i, 1 + ring * AROUND + (i + 1) % AROUND);
            m.add_triangle(a, b, a + AROUND);
            m.add_triangle(b, b + AROUND, a + AROUND);
        }
    }
    Shape::mesh(m)
}

/// Paints the window itself: a tint and a soft glow over the blurred desktop. Without glass,
/// a few calm spots of colour take the place of the desktop.
pub fn backdrop(painter: &Painter, rect: Rect, round: f32) {
    let p = painter.with_clip_rect(rect);
    let (w, dark) = (rect.width(), pal::is_dark());
    if !pal::is_glass() {
        let [base, spots @ ..] = pal::wallpaper();
        painter.rect_filled(rect, round, base);
        let places = [(vec2(0.12, 0.2), 0.5), (vec2(0.85, 0.85), 0.55), (vec2(0.68, 0.0), 0.3)];
        for ((at, size), colour) in places.into_iter().zip(spots) {
            p.add(blob(rect.min + vec2(w * at.x, rect.height() * at.y), w * size, colour));
        }
    }
    painter.rect_filled(rect, round, pal::tint());
    p.add(blob(rect.left_top() + vec2(60.0, 0.0), w * 0.45, pal::alpha(pal::accent(), if dark { 24 } else { 18 })));
    painter.rect_stroke(rect.shrink(0.5), round, Stroke::new(1.0, pal::rim()), StrokeKind::Inside);
}

/// The rounded area the list and the settings lie in.
pub fn panel(p: &Painter, r: Rect) {
    p.rect(r, 14.0, pal::panel(), Stroke::new(1.0, pal::line()), StrokeKind::Inside);
}

// ---------------------------------------------------------------- the window's own frame

/// The program's mark: waves, as in its icon.
pub fn logo(p: &Painter, r: Rect) {
    p.rect_filled(r, r.width() * 0.28, pal::accent());
    let base = pos2(r.center().x, r.min.y + r.height() * 0.74);
    let ink = pal::on_accent();
    p.circle_filled(base, r.width() * 0.085, ink);
    for size in [0.25, 0.43] {
        let arc = (0..=12).map(|k| {
            let a = (-135.0 + 90.0 * k as f32 / 12.0).to_radians();
            base + vec2(a.cos(), a.sin()) * r.width() * size
        });
        p.add(Shape::line(arc.collect(), Stroke::new(r.width() * 0.085, ink)));
    }
}

/// The title buttons at the right end of `bar`; the rest of it moves the window.
pub fn caption_buttons(ui: &mut Ui, bar: Rect) {
    let ctx = ui.ctx().clone();
    let maxed = ctx.input(|i| i.viewport().maximized == Some(true));
    let drag = ui.interact(bar, ui.scope_id().with("titlebar"), Sense::DRAG | Sense::CLICK);
    if drag.drag_started_by(egui::PointerButton::Primary) {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }
    if drag.double_clicked() {
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!maxed));
    }
    let (grow, grow_name) = if maxed { (ic::RESTORE, "Restore") } else { (ic::MAX, "Maximise") };
    let buttons = [
        (ic::CLOSE, "Close", ViewportCommand::Close),
        (grow, grow_name, ViewportCommand::Maximized(!maxed)),
        (ic::MIN, "Minimise", ViewportCommand::Minimized(true)),
    ];
    let mut x = bar.max.x;
    for (glyph, name, command) in buttons {
        x -= 46.0;
        let r = Rect::from_min_size(pos2(x, bar.min.y), vec2(46.0, 34.0)).shrink(2.0);
        let resp = ui.interact(r, ui.scope_id().with(name), Sense::click());
        resp.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, name));
        let hot = resp.hovered() || resp.has_focus();
        let red = hot && glyph == ic::CLOSE;
        if hot {
            ui.painter().rect_filled(r, 7.0, if red { Color32::from_rgb(214, 50, 62) } else { pal::hover() });
        }
        icon_at(ui.painter(), r.center(), glyph, 10.0, if red { Color32::WHITE } else { pal::muted() });
        if resp.on_hover_text(name).clicked() {
            ctx.send_viewport_cmd(command);
        }
    }
}

/// Lets the edges of the frameless window be dragged to resize it.
pub fn resize_edges(ctx: &egui::Context, rect: Rect) {
    use egui::viewport::ResizeDirection as D;
    const EDGE: f32 = 5.0;
    if ctx.input(|i| i.viewport().maximized == Some(true)) {
        return;
    }
    let Some(m) = ctx.input(|i| i.pointer.hover_pos()) else { return };
    let (left, right) = (m.x < rect.min.x + EDGE, m.x > rect.max.x - EDGE);
    let (top, bottom) = (m.y < rect.min.y + EDGE, m.y > rect.max.y - EDGE);
    let (direction, cursor) = match (left, right, top, bottom) {
        (true, _, true, _) => (D::NorthWest, CursorIcon::ResizeNwSe),
        (_, true, _, true) => (D::SouthEast, CursorIcon::ResizeNwSe),
        (_, true, true, _) => (D::NorthEast, CursorIcon::ResizeNeSw),
        (true, _, _, true) => (D::SouthWest, CursorIcon::ResizeNeSw),
        (true, ..) => (D::West, CursorIcon::ResizeHorizontal),
        (_, true, ..) => (D::East, CursorIcon::ResizeHorizontal),
        (_, _, true, _) => (D::North, CursorIcon::ResizeVertical),
        (_, _, _, true) => (D::South, CursorIcon::ResizeVertical),
        _ => return,
    };
    ctx.set_cursor_icon(cursor);
    if ctx.input(|i| i.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
    }
}

// ---------------------------------------------------------------- text and marks

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

pub fn icon_at(p: &Painter, at: Pos2, glyph: char, size: f32, c: Color32) {
    p.text(at, Align2::CENTER_CENTER, glyph, FontId::new(size, FontFamily::Name("icons".into())), c);
}

/// One line, cut with "..." when it is too long; `at` is the left middle.
pub fn one_line(p: &Painter, at: Pos2, text: &str, font: FontId, c: Color32, width: f32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, c);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(10.0));
    let g = p.layout_job(job);
    p.galley(pos2(at.x, (at.y - g.size().y / 2.0).round()), g, c);
}

/// The mark of a watched device; an outline while it is not.
pub fn star(p: &Painter, c: Pos2, size: f32, on: bool, hover: bool) {
    let (glyph, colour) = match (on, hover) {
        (true, _) => (ic::STAR_ON, pal::gold()),
        (_, true) => (ic::STAR, pal::gold()),
        _ => (ic::STAR, pal::faint().gamma_multiply(0.6)),
    };
    icon_at(p, c, glyph, size, colour);
}

/// Marks what has not been tried much yet. Draws left of `right`, the middle of its right end.
pub fn beta(p: &Painter, right: Pos2) {
    let text = p.layout_no_wrap("BETA".to_owned(), semibold(9.5), pal::dark_amber());
    let size = text.size() + vec2(12.0, 4.0);
    let r = Rect::from_min_size(right - vec2(size.x, size.y / 2.0), size);
    p.rect_filled(r, 7.0, pal::badge());
    p.galley(r.center() - text.size() / 2.0, text, pal::dark_amber());
}

pub fn heading(ui: &mut Ui, text: &str, size: f32) {
    ui.label(RichText::new(text).font(semibold(size)));
}

pub fn heading_beta(ui: &mut Ui, text: &str, size: f32) {
    ui.horizontal(|ui| {
        heading(ui, text, size);
        let (r, _) = ui.allocate_exact_size(vec2(40.0, 16.0), Sense::hover());
        beta(ui.painter(), r.right_center());
    });
}

pub fn muted(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).color(pal::faint()).size(12.0));
}

// ---------------------------------------------------------------- controls

fn focus_ring(p: &Painter, r: Rect, round: f32) {
    p.rect_stroke(r.expand(2.0), round + 2.0, Stroke::new(1.5, pal::accent()), StrokeKind::Inside);
}

pub fn icon_button(ui: &mut Ui, on: bool, glyph: char, tip: &str) -> Response {
    let size = if glyph == ic::CLOSE { 10.0 } else { 15.0 };
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(34.0), if on { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| WidgetInfo::labeled(egui::Role::Button, on, tip));
    let hot = on && (resp.hovered() || resp.has_focus());
    if hot {
        ui.painter().rect_filled(r, 8.0, pal::hover());
    }
    let ink = match (on, hot) {
        (false, _) => pal::faint().gamma_multiply(0.5),
        (_, true) => pal::text(),
        _ => pal::muted(),
    };
    icon_at(ui.painter(), r.center(), glyph, size, ink);
    resp.on_hover_text(tip)
}

pub fn close_button(ui: &mut Ui) -> bool {
    icon_button(ui, true, ic::CLOSE, "Close (Esc)").clicked()
}

pub fn star_button(ui: &mut Ui, on: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(egui::Role::CheckBox, true, on, "Watch"));
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(r, 8.0, pal::hover());
    }
    star(ui.painter(), r.center(), 16.0, on, resp.hovered());
    resp.on_hover_text(if on { "Watched; click to stop" } else { "Watch this device" }).clicked()
}

/// The one button that matters most; `filled` is how far its work has come, if it runs.
pub fn primary(ui: &mut Ui, glyph: char, text: &str, filled: Option<f32>) -> Response {
    let words = ui.painter().layout_no_wrap(text.to_owned(), semibold(13.0), pal::on_accent());
    let (r, resp) = ui.allocate_exact_size(vec2((words.size().x + 50.0).max(88.0), 36.0), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, text));
    let hot = resp.hovered() || resp.has_focus();
    let fill = if hot { pal::mix(pal::accent(), Color32::WHITE, 0.14) } else { pal::accent() };
    let p = ui.painter();
    if let Some(part) = filled {
        p.rect_filled(r, 9.0, pal::mix(fill, Color32::BLACK, 0.3));
        let done = Rect::from_min_size(r.min, vec2(r.width() * part, r.height()));
        p.with_clip_rect(done.intersect(p.clip_rect())).rect_filled(r, 9.0, fill);
    } else {
        p.rect_filled(r, 9.0, fill);
    }
    p.rect_stroke(r, 9.0, Stroke::new(1.0, Color32::from_white_alpha(46)), StrokeKind::Inside);
    if resp.has_focus() {
        focus_ring(p, r, 9.0);
    }
    let x = r.center().x - (words.size().x + 22.0) / 2.0;
    icon_at(p, pos2(x + 7.0, r.center().y), glyph, 13.0, pal::on_accent());
    p.galley(pos2(x + 22.0, r.center().y - words.size().y / 2.0), words, pal::on_accent());
    resp
}

/// An on/off switch; true when it was clicked.
pub fn switch(ui: &mut Ui, on: &mut bool, name: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(44.0, 24.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
    }
    resp.widget_info(|| WidgetInfo::selected(egui::Role::CheckBox, true, *on, name));
    let p = ui.painter();
    p.rect_filled(r, 12.0, if *on { pal::accent() } else { pal::switch_off() });
    let x = if *on { r.max.x - 12.0 } else { r.min.x + 12.0 };
    let knob = match (*on, pal::is_dark()) {
        (true, _) => pal::on_accent(),
        (_, true) => pal::text(),
        _ => Color32::WHITE,
    };
    p.circle_filled(pos2(x, r.center().y), 8.0, knob);
    if resp.has_focus() {
        focus_ring(p, r, 12.0);
    }
    resp.clicked()
}

/// A row of choices where one is picked; true when another one was.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, items: &[(T, &str)]) -> bool {
    let font = FontId::proportional(13.0);
    let layout = |name: &str| ui.painter().layout_no_wrap(name.to_owned(), font.clone(), Color32::PLACEHOLDER);
    let words: Vec<_> = items.iter().map(|i| layout(i.1)).collect();
    let width = words.iter().map(|g| g.size().x + 26.0).sum::<f32>() + 6.0;
    let (r, _) = ui.allocate_exact_size(vec2(width, 34.0), Sense::hover());
    ui.painter().rect_filled(r, 9.0, pal::trough());
    let mut x = r.min.x + 3.0;
    let mut changed = false;
    for (g, (choice, name)) in words.into_iter().zip(items) {
        let cell = Rect::from_min_size(pos2(x, r.min.y + 3.0), vec2(g.size().x + 26.0, 28.0));
        x = cell.max.x;
        let resp = ui.interact(cell, ui.scope_id().with(("choice", *name)), Sense::click());
        let on = *value == *choice;
        resp.widget_info(|| WidgetInfo::selected(egui::Role::RadioButton, true, on, *name));
        if resp.clicked() && !on {
            *value = *choice;
            changed = true;
        }
        let p = ui.painter();
        if on {
            p.rect_filled(cell, 7.0, pal::accent());
        } else if resp.hovered() {
            p.rect_filled(cell, 7.0, pal::hover());
        }
        if resp.has_focus() {
            focus_ring(p, cell, 7.0);
        }
        p.galley(cell.center() - g.size() / 2.0, g, if on { pal::on_accent() } else { pal::muted() });
    }
    changed
}

/// A colour to choose.
pub fn swatch(ui: &mut Ui, colour: &str, name: &str, chosen: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(egui::Role::RadioButton, true, chosen, name));
    ui.painter().circle_filled(r.center(), 10.0, pal::hex(colour));
    if chosen || resp.has_focus() {
        let ink = if chosen { pal::text() } else { pal::accent() };
        ui.painter().circle_stroke(r.center(), 13.5, Stroke::new(2.0, ink));
    }
    resp.on_hover_text(name).clicked()
}

/// The search field.
pub fn search_field(ui: &mut Ui, text: &mut String, hint: &str, id: egui::Id) -> Response {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
    let focus = ui.memory(|m| m.has_focus(id));
    let (edge, ink) = if focus { (Stroke::new(1.5, pal::accent()), pal::accent()) } else { (Stroke::new(1.0, pal::line()), pal::faint()) };
    ui.painter().rect(r, 10.0, pal::field(), edge, StrokeKind::Inside);
    icon_at(ui.painter(), pos2(r.min.x + 19.0, r.center().y), ic::SEARCH, 14.0, ink);
    // The text is only as tall as its line, so it sits in the middle.
    let font = FontId::proportional(FONT);
    let half = ui.painter().layout_no_wrap("Ag".to_owned(), font.clone(), ink).size().y / 2.0;
    let middle = r.center().y;
    let room = Rect::from_min_max(pos2(r.min.x + 36.0, middle - half), pos2(r.max.x - 12.0, middle + half));
    let mut inner = ui.new_child(UiBuilder::new().max_rect(room).layout(egui::Layout::left_to_right(Align::Center)));
    inner.add(
        TextEdit::singleline(text)
            .id(id)
            .frame(egui::Frame::NONE)
            .background_color(Color32::TRANSPARENT)
            .margin(Margin::ZERO)
            .font(font)
            .hint_text(RichText::new(hint).color(pal::faint()))
            .desired_width(room.width()),
    )
}

/// What stands at the right end of an entry in a side list.
pub enum Tail {
    Nothing,
    Count(usize),
    Beta,
    Dot,
}

/// Narrower than this, a side list shows only icons.
pub const ICONS_ONLY: f32 = 100.0;

/// The top of a side list: its name, and the button that makes it small or wide.
pub fn side_head(ui: &mut Ui, text: &str) -> bool {
    let small = ui.available_width() < ICONS_ONLY;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    if !small {
        ui.painter().text(pos2(r.min.x + 10.0, r.center().y), Align2::LEFT_CENTER, text, semibold(12.5), pal::faint());
    }
    let x = if small { r.center().x } else { r.max.x - 18.0 };
    let spot = Rect::from_center_size(pos2(x, r.center().y), Vec2::splat(34.0));
    let mut place = ui.new_child(UiBuilder::new().max_rect(spot));
    let tip = if small { "Show the names (Ctrl+B)" } else { "Show only icons (Ctrl+B)" };
    icon_button(&mut place, true, ic::MENU, tip).clicked()
}

/// An entry in a side list.
pub fn nav(ui: &mut Ui, glyph: char, text: &str, tail: Tail, on: bool, tint: Option<Color32>) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, on, text));
    let small = r.width() < ICONS_ONLY;
    let p = ui.painter();
    if on {
        p.rect_filled(r, 9.0, pal::accent_soft());
        p.rect_filled(Rect::from_center_size(pos2(r.min.x + 1.5, r.center().y), vec2(3.0, 16.0)), 2.0, pal::accent());
    } else if resp.hovered() {
        p.rect_filled(r, 9.0, pal::hover());
    }
    if resp.has_focus() {
        p.rect_stroke(r, 9.0, Stroke::new(1.5, pal::accent()), StrokeKind::Inside);
    }
    let usual = if on { pal::blue() } else { pal::muted() };
    let x = if small { r.center().x } else { r.min.x + 22.0 };
    icon_at(p, pos2(x, r.center().y), glyph, 15.0, tint.unwrap_or(usual));
    let clicked = resp.clicked();
    if small {
        if matches!(tail, Tail::Dot) {
            p.circle_filled(r.right_top() + vec2(-9.0, 9.0), 3.5, pal::accent());
        }
        resp.on_hover_text(match tail {
            Tail::Count(n) => format!("{text}: {n}"),
            _ => text.to_owned(),
        });
        return clicked;
    }
    let (font, ink) = if on { (semibold(14.0), pal::text()) } else { (FontId::proportional(14.0), pal::muted()) };
    one_line(p, pos2(r.min.x + 40.0, r.center().y), text, font, ink, r.width() - 84.0);
    let end = r.right_center() - vec2(12.0, 0.0);
    match tail {
        Tail::Nothing => {}
        Tail::Count(n) => {
            p.text(end, Align2::RIGHT_CENTER, n, FontId::proportional(12.0), pal::faint());
        }
        Tail::Beta => beta(p, end + vec2(4.0, 0.0)),
        Tail::Dot => {
            p.circle_filled(end, 4.0, pal::accent());
        }
    }
    clicked
}

// ---------------------------------------------------------------- cards

/// A rounded box across the whole width.
pub fn card(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(pal::card())
        .stroke(Stroke::new(1.0, pal::line()))
        .corner_radius(12.0)
        .inner_margin(Margin::symmetric(16, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
}

pub fn section(ui: &mut Ui, title: &str) {
    ui.add_space(8.0);
    ui.label(RichText::new(title).font(semibold(13.0)).color(pal::muted()));
}

pub fn section_beta(ui: &mut Ui, title: &str) {
    ui.add_space(8.0);
    heading_beta(ui, title, 13.0);
}

pub fn divider(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, pal::line()));
}

/// One setting in its own box: what it is on the left, its control on the right.
pub fn row(ui: &mut Ui, title: &str, hint: &str, control: impl FnOnce(&mut Ui)) {
    card(ui, |ui| {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
        let up = if hint.is_empty() { 0.0 } else { 9.0 };
        let mut left = ui.painter().clone();
        left.shrink_clip_rect(r.expand2(vec2(0.0, 4.0)));
        left.text(pos2(r.min.x, r.center().y - up), Align2::LEFT_CENTER, title, FontId::proportional(14.0), pal::text());
        if !hint.is_empty() {
            let at = pos2(r.min.x, r.center().y + 9.0);
            left.text(at, Align2::LEFT_CENTER, hint, FontId::proportional(12.0), pal::faint());
        }
        let mut right = ui.new_child(UiBuilder::new().max_rect(r).layout(egui::Layout::right_to_left(Align::Center)));
        control(&mut right);
    });
}

pub fn switch_row(ui: &mut Ui, title: &str, hint: &str, on: &mut bool) -> bool {
    let mut hit = false;
    row(ui, title, hint, |ui| hit = switch(ui, on, title));
    hit
}

// ---------------------------------------------------------------- devices

/// Words that tell what a device is; short ones must stand alone.
const SIGNS: [(char, &[&str]); 8] = [
    (ic::PRINTER, &["print", "brother", "epson", "canon"]),
    (ic::CAMERA, &["camera", "uniview", "hikvision", "dahua", "reolink"]),
    (ic::METER, &["meter", "homewizard", "shelly", "inverter"]),
    (ic::TV, &["tv", "chromecast", "roku", "sonos"]),
    (ic::PHONE, &["phone", "pixel", "galaxy", "android"]),
    (ic::LAPTOP, &["macbook", "laptop"]),
    (ic::PC, &["desktop", "server", "nas", "synology", "dell", "computer"]),
    (ic::CHIP, &["sensor", "esp", "espressif", "raspberry", "tuya", "arduino"]),
];

/// What a device seems to be, by what is known about it.
pub fn device_icon(d: &Device) -> char {
    const SHORT: usize = 4;
    if d.is_router {
        return ic::ROUTER;
    }
    let known = format!("{} {} {} {}", d.user, d.name, d.info, net::vendor(&d.mac)).to_lowercase();
    let words = known.split(|c: char| !c.is_alphanumeric());
    let says = |sign: &&str| if sign.len() < SHORT { words.clone().any(|w| w == *sign) } else { known.contains(*sign) };
    if let Some((glyph, _)) = SIGNS.iter().find(|(_, signs)| signs.iter().any(says)) {
        return *glyph;
    }
    if d.is_self { ic::PC } else { ic::DEVICE }
}

pub fn state_colour(d: &Device) -> Color32 {
    if !d.active {
        pal::red()
    } else if d.unstable() {
        pal::amber()
    } else {
        pal::green()
    }
}

/// The square in front of a device: what it is, in the colour of its state.
pub fn tile(p: &Painter, r: Rect, d: &Device) {
    let c = state_colour(d);
    let round = (r.height() * 0.28).min(8.0);
    p.rect_filled(r, round, pal::alpha(c, 38));
    icon_at(p, r.center(), device_icon(d), r.height() * 0.5, c);
    if d.is_self || d.is_router {
        p.rect_stroke(r, round, Stroke::new(1.2, pal::alpha(pal::accent(), 190)), StrokeKind::Inside);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_is_shown_as_what_its_name_says() {
        let s = crate::engine::start_demo();
        let devices = s.state().devices.clone();
        let icon = |name: &str| device_icon(devices.iter().find(|d| d.name == name || d.user == name).unwrap());
        assert_eq!((icon("router"), icon("PRINTER"), icon("MacBook")), (ic::ROUTER, ic::PRINTER, ic::LAPTOP));
        assert_eq!((icon("Front door"), icon("Garage meter"), icon("sensor-attic")), (ic::CAMERA, ic::METER, ic::CHIP));
        let mut plain = devices[0].clone();
        (plain.is_router, plain.mac, plain.name) = (false, [2, 0, 0, 0, 0, 1], "atvise".into());
        assert_eq!(device_icon(&plain), ic::DEVICE);
    }
}
