//! The backdrop, the window's own frame, and the controls every screen uses.

use super::*;
use eframe::egui::{Margin, Mesh, Shape, UiBuilder, WidgetInfo};

/// Glyphs of the icon font that comes with Windows.
pub mod ic {
    pub const SEARCH: char = '\u{E721}';
    pub const DOWN: char = '\u{E70D}';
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
    pub const PROBLEM: char = '\u{E783}';
    pub const ROUTE: char = '\u{E8F0}';
    pub const MINI: char = '\u{E7C4}';
    pub const NETWORK: char = '\u{E701}';
    pub const BELL: char = '\u{EA8F}';
    pub const COMMAND: char = '\u{E756}';
    pub const BRUSH: char = '\u{E771}';
    pub const INFO: char = '\u{E946}';
    pub const MINUS: char = '\u{E738}';
    pub const SYNC: char = '\u{E895}';
    pub const DOWNLOAD: char = '\u{E896}';
    pub const OPEN: char = '\u{E8A7}';
    pub const KEYBOARD: char = '\u{E765}';
    pub const FOLDER: char = '\u{E8B7}';
    pub const LOG: char = '\u{E81C}';
    pub const EDIT: char = '\u{E70F}';
    pub const DELETE: char = '\u{E74D}';
    pub const SEEN: char = '\u{E7B3}';
    pub const GRIP: char = '\u{E76F}';
    pub const UNDO: char = '\u{E7A7}';
    pub const REDO: char = '\u{E7A6}';
    pub const FIT: char = '\u{E9A6}';
    pub const ARRANGE: char = '\u{E8A9}';
    // Kinds of devices.
    pub const ROUTER: char = '\u{E968}';
    pub const PC: char = '\u{E977}';
    pub const LAPTOP: char = '\u{E7F8}';
    pub const PHONE: char = '\u{E8EA}';
    pub const PRINTER: char = '\u{E749}';
    pub const SWITCH: char = '\u{E8CE}';
    pub const TABLET: char = '\u{E70A}';
    pub const VIDEO_CAMERA: char = '\u{E714}';
    pub const IOT: char = '\u{F22C}';
    pub const ACCESS_POINT: char = '\u{E704}';
    pub const SMART_HOME: char = '\u{E80F}';
    pub const THERMOSTAT: char = '\u{E9CA}';
    pub const LIGHT: char = '\u{EA80}';
    pub const PLUG: char = '\u{E95F}';
    pub const SPEAKER: char = '\u{E7F5}';
    pub const CONSOLE: char = '\u{E7FC}';
    pub const METER: char = '\u{E945}';
    pub const TV: char = '\u{E7F4}';
    pub const CHIP: char = '\u{E950}';
    pub const DEVICE: char = '\u{E839}';
    pub const TAG: char = '\u{E8EC}';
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
        let places = [
            (vec2(0.12, 0.2), 0.5),
            (vec2(0.85, 0.85), 0.55),
            (vec2(0.68, 0.0), 0.3),
        ];
        for ((at, size), colour) in places.into_iter().zip(spots) {
            p.add(blob(
                rect.min + vec2(w * at.x, rect.height() * at.y),
                w * size,
                colour,
            ));
        }
    }
    painter.rect_filled(rect, round, pal::tint());
    p.add(blob(
        rect.left_top() + vec2(60.0, 0.0),
        w * 0.45,
        pal::alpha(pal::accent(), if dark { 24 } else { 18 }),
    ));
    painter.rect_stroke(
        rect.shrink(0.5),
        round,
        Stroke::new(1.0, pal::rim()),
        StrokeKind::Inside,
    );
}

/// The rounded area the list and the settings lie in.
pub fn panel(p: &Painter, r: Rect) {
    p.rect(
        r,
        R_WINDOW,
        pal::panel(),
        Stroke::new(1.0, pal::line()),
        StrokeKind::Inside,
    );
}

// ---------------------------------------------------------------- the window's own frame

/// The program's mark: the colour icon's picture, made into a texture the first time.
pub fn logo(p: &Painter, r: Rect) {
    let id = egui::Id::unique("netscan-logo");
    let ctx = p.ctx();
    let texture = ctx.data_mut(|d| d.get_temp::<Option<egui::TextureHandle>>(id));
    let texture = texture.unwrap_or_else(|| {
        let made = logo_image().map(|image| ctx.load_texture("logo", image, logo_filter()));
        ctx.data_mut(|d| d.insert_temp(id, made.clone()));
        made
    });
    let Some(texture) = texture else {
        return;
    };
    let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    p.image(texture.id(), r, whole, Color32::WHITE);
}

/// The picture in the largest size the program draws it, so small ones are scaled down.
fn logo_image() -> Option<egui::ColorImage> {
    let icon = crate::win::rgba_png(include_bytes!("../../assets/icon/colour/png/icon-256.png"))?;
    let size = [icon.width as usize, icon.height as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(size, &icon.rgba))
}

/// Mipmaps keep the 256 px picture crisp in the 16 px mini window as well as the About page.
fn logo_filter() -> egui::TextureOptions {
    egui::TextureOptions {
        mipmap_mode: Some(egui::TextureFilter::Linear),
        ..egui::TextureOptions::LINEAR
    }
}

/// The width of one title button; its height is that of the bar.
const CAPTION_WIDTH: f32 = 46.0;

/// The title buttons at the right end of `bar`; the rest of it moves the window.
/// `corner` rounds the top right of the close button to follow the window.
pub fn caption_buttons(ui: &mut Ui, bar: Rect, corner: f32) {
    let ctx = ui.ctx().clone();
    let maxed = ctx.input(|i| i.viewport().maximized == Some(true));
    let drag = ui.interact(
        bar,
        ui.scope_id().with("titlebar"),
        Sense::DRAG | Sense::CLICK,
    );
    if drag.drag_started_by(egui::PointerButton::Primary) {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }
    if drag.double_clicked() {
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!maxed));
    }
    let (grow, grow_name) = if maxed {
        (ic::RESTORE, "Restore")
    } else {
        (ic::MAX, "Maximise")
    };
    let buttons = [
        (ic::CLOSE, "Close", ViewportCommand::Close),
        (grow, grow_name, ViewportCommand::Maximized(!maxed)),
        (ic::MIN, "Minimise", ViewportCommand::Minimized(true)),
    ];
    let mut x = bar.max.x;
    for (glyph, name, command) in buttons {
        x -= CAPTION_WIDTH;
        let r = Rect::from_min_size(pos2(x, bar.min.y), vec2(CAPTION_WIDTH, bar.height()));
        let resp = ui.interact(r, ui.scope_id().with(name), Sense::click());
        resp.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, name));
        let hot = resp.hovered() || resp.has_focus();
        let red = hot && glyph == ic::CLOSE;
        if hot {
            let round = if glyph == ic::CLOSE && !maxed {
                egui::CornerRadius {
                    ne: corner as u8,
                    ..egui::CornerRadius::ZERO
                }
            } else {
                egui::CornerRadius::ZERO
            };
            ui.painter().rect_filled(
                r,
                round,
                if red {
                    Color32::from_rgb(214, 50, 62)
                } else {
                    pal::hover()
                },
            );
        }
        icon_at(
            ui.painter(),
            r.center(),
            glyph,
            10.0,
            if red { Color32::WHITE } else { pal::muted() },
        );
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
    let Some(m) = ctx.input(|i| i.pointer.hover_pos()) else {
        return;
    };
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

// ---------------------------------------------------------------- shapes

/// The only corner radii: windows, menus, widgets, cards and pills.
pub const R_WINDOW: f32 = 14.0;
pub const R_MENU: f32 = 10.0;
pub const R_WIDGET: f32 = 8.0;
pub const R_CARD: f32 = 12.0;
pub const R_PILL: f32 = 8.0;

// ---------------------------------------------------------------- text and marks

/// Text of the base size, `delta` points larger or smaller. Only -2, -1, 0, 2, 4 and 8 are used.
pub fn body(delta: f32) -> FontId {
    FontId::proportional(pal::size() + delta)
}

/// The same in semibold.
pub fn bold(delta: f32) -> FontId {
    FontId::new(pal::size() + delta, FontFamily::Name("semibold".into()))
}

/// The page titles; also the `Heading` text style.
pub const HEADING: f32 = 8.0;
/// Titles inside a page or a window.
pub const SUBHEAD: f32 = 4.0;

pub fn icon_at(p: &Painter, at: Pos2, glyph: char, size: f32, c: Color32) {
    p.text(
        at,
        Align2::CENTER_CENTER,
        glyph,
        FontId::new(size, FontFamily::Name("icons".into())),
        c,
    );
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
    let size = pill_size(p, "BETA");
    pill(
        p,
        right - vec2(size.x, 0.0),
        "BETA",
        pal::dark_amber(),
        pal::badge(),
    );
}

const PILL_PAD: Vec2 = vec2(12.0, 4.0);

/// Room a `pill` with this text takes.
pub fn pill_size(p: &Painter, text: &str) -> Vec2 {
    p.layout_no_wrap(text.to_owned(), bold(-2.0), Color32::WHITE)
        .size()
        + PILL_PAD
}

/// A small rounded label; `left` is the middle of its left end. Returns where it went.
pub fn pill(p: &Painter, left: Pos2, text: &str, fg: Color32, bg: Color32) -> Rect {
    let galley = p.layout_no_wrap(text.to_owned(), bold(-2.0), fg);
    let size = galley.size() + PILL_PAD;
    let r = Rect::from_min_size(left - vec2(0.0, size.y / 2.0), size);
    p.rect_filled(r, R_PILL, bg);
    p.galley(r.center() - galley.size() / 2.0, galley, fg);
    r
}

pub fn heading(ui: &mut Ui, text: &str, delta: f32) {
    ui.label(RichText::new(text).font(bold(delta)));
}

pub fn heading_beta(ui: &mut Ui, text: &str, delta: f32) {
    ui.horizontal(|ui| {
        heading(ui, text, delta);
        let (r, _) = ui.allocate_exact_size(vec2(40.0, 16.0), Sense::hover());
        beta(ui.painter(), r.right_center());
    });
}

pub fn muted(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).color(pal::faint()).font(body(-2.0)));
}

// ---------------------------------------------------------------- controls

fn focus_ring(p: &Painter, r: Rect, round: f32) {
    p.rect_stroke(
        r.expand(2.0),
        round + 2.0,
        Stroke::new(1.5, pal::accent()),
        StrokeKind::Inside,
    );
}

pub fn icon_button(ui: &mut Ui, on: bool, glyph: char, tip: &str) -> Response {
    let size = if glyph == ic::CLOSE { 10.0 } else { 15.0 };
    drawn_button(ui, on, tip, |p, c, ink| icon_at(p, c, glyph, size, ink))
}

/// An icon button with two chevrons pointing apart; the icon font has no such sign.
pub fn expand_button(ui: &mut Ui, on: bool, tip: &str) -> Response {
    drawn_button(ui, on, tip, |p, c, ink| {
        let stroke = Stroke::new(1.3, ink);
        for way in [-1.0, 1.0] {
            let tip = c + vec2(0.0, way * 7.0);
            let ends = vec2(5.0, -way * 4.5);
            p.line_segment([tip, tip + ends], stroke);
            p.line_segment([tip, tip + vec2(-ends.x, ends.y)], stroke);
        }
    })
}

/// The square, hover and tooltip of an icon button; `draw` paints its sign.
fn drawn_button(
    ui: &mut Ui,
    on: bool,
    tip: &str,
    draw: impl FnOnce(&Painter, Pos2, Color32),
) -> Response {
    let (r, resp) = ui.allocate_exact_size(
        Vec2::splat(34.0),
        if on { Sense::click() } else { Sense::hover() },
    );
    resp.widget_info(|| WidgetInfo::labeled(egui::Role::Button, on, tip));
    let hot = on && (resp.hovered() || resp.has_focus());
    if hot {
        ui.painter().rect_filled(r, R_WIDGET, pal::hover());
    }
    let ink = match (on, hot) {
        (false, _) => pal::faint().gamma_multiply(0.5),
        (_, true) => pal::text(),
        _ => pal::muted(),
    };
    draw(ui.painter(), r.center(), ink);
    resp.on_hover_text(tip)
}

pub fn close_button(ui: &mut Ui) -> bool {
    icon_button(ui, true, ic::CLOSE, "Close (Esc)").clicked()
}

pub fn star_button(ui: &mut Ui, on: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(egui::Role::CheckBox, true, on, "Monitor"));
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(r, R_WIDGET, pal::hover());
    }
    star(ui.painter(), r.center(), 16.0, on, resp.hovered());
    resp.on_hover_text(if on {
        "Monitored; click to stop"
    } else {
        "Monitor this device"
    })
    .clicked()
}

/// Which of the two buttons: the one that matters most, or any other.
#[derive(Clone, Copy, PartialEq)]
pub enum Look {
    Primary,
    Secondary,
}

/// A button with an optional icon before its words.
pub fn button(ui: &mut Ui, glyph: Option<char>, label: &str, look: Look) -> Response {
    paint_button(ui, glyph, label, look, None)
}

/// The primary button of a job that runs; `filled` is how far it has come.
pub fn working_button(ui: &mut Ui, glyph: char, label: &str, filled: Option<f32>) -> Response {
    paint_button(ui, Some(glyph), label, Look::Primary, filled)
}

fn paint_button(
    ui: &mut Ui,
    glyph: Option<char>,
    text: &str,
    look: Look,
    filled: Option<f32>,
) -> Response {
    let primary = look == Look::Primary;
    let ink = if primary {
        pal::on_accent()
    } else {
        pal::text()
    };
    let font = if primary { bold(-1.0) } else { body(-1.0) };
    let words = ui.painter().layout_no_wrap(text.to_owned(), font, ink);
    let (height, least) = if primary { (36.0, 88.0) } else { (32.0, 0.0) };
    let (r, resp) = ui.allocate_exact_size(
        vec2(
            (words.size().x + if glyph.is_some() { 50.0 } else { 28.0 }).max(least),
            height,
        ),
        Sense::click(),
    );
    resp.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, text));
    let hot = resp.hovered() || resp.has_focus();
    let (fill, edge) = match (primary, hot) {
        (true, true) => (
            pal::mix(pal::accent(), Color32::WHITE, 0.14),
            Color32::from_white_alpha(46),
        ),
        (true, false) => (pal::accent(), Color32::from_white_alpha(46)),
        (false, true) => (pal::hover(), pal::accent_edge()),
        (false, false) => (pal::button(), pal::line()),
    };
    let p = ui.painter();
    if let Some(part) = filled {
        p.rect_filled(r, R_WIDGET, pal::mix(fill, Color32::BLACK, 0.3));
        let done = Rect::from_min_size(r.min, vec2(r.width() * part, r.height()));
        p.with_clip_rect(done.intersect(p.clip_rect()))
            .rect_filled(r, R_WIDGET, fill);
    } else {
        p.rect_filled(r, R_WIDGET, fill);
    }
    p.rect_stroke(r, R_WIDGET, Stroke::new(1.0, edge), StrokeKind::Inside);
    if resp.has_focus() {
        focus_ring(p, r, R_WIDGET);
    }
    let lead = if glyph.is_some() { 22.0 } else { 0.0 };
    let x = r.center().x - (words.size().x + lead) / 2.0;
    if let Some(glyph) = glyph {
        icon_at(
            p,
            pos2(x + 7.0, r.center().y),
            glyph,
            13.0,
            if primary { ink } else { pal::muted() },
        );
    }
    p.galley(
        pos2(x + lead, r.center().y - words.size().y / 2.0),
        words,
        ink,
    );
    resp
}

/// How far a job has come, as a thin bar the width of the place.
pub fn progress(ui: &mut Ui, k: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
    ui.painter().rect_filled(r, 3.0, pal::hover());
    let done = Rect::from_min_size(r.min, vec2(r.width() * k.clamp(0.0, 1.0), r.height()));
    ui.painter().rect_filled(done, 3.0, pal::accent());
}

/// An on/off toggle; true when it was clicked.
pub fn toggle(ui: &mut Ui, on: &mut bool, name: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(44.0, 24.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
    }
    resp.widget_info(|| WidgetInfo::selected(egui::Role::CheckBox, true, *on, name));
    let p = ui.painter();
    p.rect_filled(
        r,
        12.0,
        if *on {
            pal::accent()
        } else {
            pal::switch_off()
        },
    );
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
    let font = body(-1.0);
    let layout = |name: &str| {
        ui.painter()
            .layout_no_wrap(name.to_owned(), font.clone(), Color32::PLACEHOLDER)
    };
    let words: Vec<_> = items.iter().map(|i| layout(i.1)).collect();
    let width = words.iter().map(|g| g.size().x + 26.0).sum::<f32>() + 6.0;
    let (r, _) = ui.allocate_exact_size(vec2(width, 34.0), Sense::hover());
    ui.painter().rect_filled(r, R_WIDGET, pal::trough());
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
            p.rect_filled(cell, R_WIDGET, pal::accent());
        } else if resp.hovered() {
            p.rect_filled(cell, R_WIDGET, pal::hover());
        }
        if resp.has_focus() {
            focus_ring(p, cell, R_WIDGET);
        }
        p.galley(
            cell.center() - g.size() / 2.0,
            g,
            if on { pal::on_accent() } else { pal::muted() },
        );
    }
    changed
}

/// A colour to choose.
pub fn swatch(ui: &mut Ui, colour: &str, name: &str, chosen: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(egui::Role::RadioButton, true, chosen, name));
    ui.painter()
        .circle_filled(r.center(), 10.0, pal::hex(colour));
    if chosen || resp.has_focus() {
        let ink = if chosen { pal::text() } else { pal::accent() };
        ui.painter()
            .circle_stroke(r.center(), 13.5, Stroke::new(2.0, ink));
    }
    resp.on_hover_text(name).clicked()
}

/// The search field.
pub fn search_field(ui: &mut Ui, text: &mut String, hint: &str, id: egui::Id) -> Response {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
    let focus = ui.memory(|m| m.has_focus(id));
    let (edge, ink) = if focus {
        (Stroke::new(1.5, pal::accent()), pal::accent())
    } else {
        (Stroke::new(1.0, pal::line()), pal::faint())
    };
    ui.painter()
        .rect(r, R_WIDGET, pal::field(), edge, StrokeKind::Inside);
    icon_at(
        ui.painter(),
        pos2(r.min.x + 19.0, r.center().y),
        ic::SEARCH,
        14.0,
        ink,
    );
    // The text is only as tall as its line, so it sits in the middle.
    let font = body(0.0);
    let half = ui
        .painter()
        .layout_no_wrap("Ag".to_owned(), font.clone(), ink)
        .size()
        .y
        / 2.0;
    let middle = r.center().y;
    let room = Rect::from_min_max(
        pos2(r.min.x + 36.0, middle - half),
        pos2(r.max.x - 12.0, middle + half),
    );
    let mut inner = ui.new_child(
        UiBuilder::new()
            .max_rect(room)
            .layout(egui::Layout::left_to_right(Align::Center)),
    );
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
    /// A count, and the mark of what has not been tried much yet.
    CountBeta(usize),
    Dot,
}

/// Narrower than this, a side list shows only icons.
pub const ICONS_ONLY: f32 = 100.0;
/// The height of a row in a side list, the heading row included.
const NAV_ROW: f32 = 36.0;
/// Where the icon of a side-list row is centred, and where its text begins.
const NAV_ICON_X: f32 = 22.0;
const NAV_TEXT_X: f32 = 40.0;

/// The top of a side list: its name, and the button that makes it small or wide.
pub fn side_head(ui: &mut Ui, text: &str) -> bool {
    let small = ui.available_width() < ICONS_ONLY;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), NAV_ROW), Sense::hover());
    // The button sits where the icons of the entries below sit, so the column lines up.
    let x = if small {
        r.center().x
    } else {
        r.min.x + NAV_ICON_X
    };
    let spot = Rect::from_center_size(pos2(x, r.center().y), Vec2::splat(34.0));
    let mut place = ui.new_child(UiBuilder::new().max_rect(spot));
    let tip = if small {
        "Show the names (Ctrl+B)"
    } else {
        "Show only icons (Ctrl+B)"
    };
    let clicked = icon_button(&mut place, true, ic::MENU, tip).clicked();
    if !small {
        ui.painter().text(
            pos2(r.min.x + NAV_TEXT_X, r.center().y),
            Align2::LEFT_CENTER,
            text,
            bold(-1.0),
            pal::text(),
        );
    }
    clicked
}

/// An entry in a side list.
pub fn nav(
    ui: &mut Ui,
    glyph: char,
    text: &str,
    tail: Tail,
    on: bool,
    tint: Option<Color32>,
) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), NAV_ROW), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, on, text));
    let small = r.width() < ICONS_ONLY;
    let p = ui.painter();
    if on {
        p.rect_filled(r, R_WIDGET, pal::accent_soft());
        p.rect_filled(
            Rect::from_center_size(pos2(r.min.x + 1.5, r.center().y), vec2(3.0, 16.0)),
            2.0,
            pal::accent(),
        );
    } else if resp.hovered() {
        p.rect_filled(r, R_WIDGET, pal::hover());
    }
    if resp.has_focus() {
        p.rect_stroke(
            r,
            R_WIDGET,
            Stroke::new(1.5, pal::accent()),
            StrokeKind::Inside,
        );
    }
    let usual = if on { pal::blue() } else { pal::muted() };
    let x = if small {
        r.center().x
    } else {
        r.min.x + NAV_ICON_X
    };
    icon_at(p, pos2(x, r.center().y), glyph, 15.0, tint.unwrap_or(usual));
    let clicked = resp.clicked();
    if small {
        if matches!(tail, Tail::Dot) {
            p.circle_filled(r.right_top() + vec2(-9.0, 9.0), 3.5, pal::accent());
        }
        resp.on_hover_text(match tail {
            Tail::Count(n) | Tail::CountBeta(n) => format!("{text}: {n}"),
            _ => text.to_owned(),
        });
        return clicked;
    }
    let (font, ink) = if on {
        (bold(0.0), pal::text())
    } else {
        (body(0.0), pal::muted())
    };
    one_line(
        p,
        pos2(r.min.x + NAV_TEXT_X, r.center().y),
        text,
        font,
        ink,
        r.width() - 84.0,
    );
    let end = r.right_center() - vec2(12.0, 0.0);
    match tail {
        Tail::Nothing => {}
        Tail::Count(n) => {
            p.text(end, Align2::RIGHT_CENTER, n, body(-2.0), pal::faint());
        }
        Tail::Beta => beta(p, end + vec2(4.0, 0.0)),
        Tail::CountBeta(n) => {
            let count = p.text(end, Align2::RIGHT_CENTER, n, body(-2.0), pal::faint());
            beta(p, pos2(count.min.x - 6.0, end.y));
        }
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
        .corner_radius(R_CARD)
        .inner_margin(Margin::symmetric(16, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
}

pub fn section(ui: &mut Ui, title: &str) {
    ui.add_space(8.0);
    ui.label(RichText::new(title).font(bold(-1.0)).color(pal::muted()));
}

pub fn divider(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter()
        .hline(r.x_range(), r.center().y, Stroke::new(1.0, pal::line()));
}

/// Settings that belong together, in one box.
pub fn group(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    card(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        add(ui);
    });
}

/// Settings that belong together and are short, like a list of keys: the rows stand closer.
pub fn tight_group(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    card(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        add(ui);
    });
}

/// The height of a row that holds only keys.
pub const KEY_ROW: f32 = 28.0;
const KEY_HEIGHT: f32 = 22.0;
const KEY_PAD: f32 = 14.0;
const KEY_GAP: f32 = 6.0;
const R_KEY: f32 = 6.0;

/// A key combination as it is written in the settings, in the keys it holds: `Ctrl+Shift+V`
/// is three keys, and the choices (`F5 / F8`, `Enter, F2 or Alt+Enter`) are separate
/// combinations.
pub fn key_combos(text: &str) -> Vec<Vec<&str>> {
    text.split(" / ")
        .flat_map(|part| part.split(", "))
        .flat_map(|part| part.split(" or "))
        .map(|combo| combo.split('+').map(str::trim).collect())
        .filter(|keys: &Vec<&str>| keys.iter().all(|k| !k.is_empty()))
        .collect()
}

/// The keys of a shortcut as caps with a weak `+` between the caps of one combination and a
/// weak `/` between the choices. Fills from the right, as a row's control does.
pub fn keycaps(ui: &mut Ui, text: &str) {
    let combos = key_combos(text);
    let weak = |ui: &mut Ui, sign: &str| {
        ui.add_space(KEY_GAP - ui.spacing().item_spacing.x);
        ui.label(RichText::new(sign).font(body(-2.0)).color(pal::faint()));
        ui.add_space(KEY_GAP - ui.spacing().item_spacing.x);
    };
    ui.spacing_mut().item_spacing.x = 0.0;
    for (i, combo) in combos.iter().enumerate().rev() {
        for (j, key) in combo.iter().enumerate().rev() {
            let galley = ui
                .painter()
                .layout_no_wrap((*key).to_owned(), body(-2.0), pal::text());
            let (r, resp) =
                ui.allocate_exact_size(vec2(galley.size().x + KEY_PAD, KEY_HEIGHT), Sense::hover());
            resp.widget_info(|| WidgetInfo::labeled(egui::Role::Label, true, *key));
            let p = ui.painter();
            p.rect(
                r,
                R_KEY,
                pal::button(),
                Stroke::new(1.0, pal::line()),
                StrokeKind::Inside,
            );
            p.galley(r.center() - galley.size() / 2.0, galley, pal::text());
            if j > 0 {
                weak(ui, "+");
            }
        }
        if i > 0 {
            weak(ui, "/");
        }
    }
}

/// Where a setting that was looked for is noted, with the time it was found.
fn found_id() -> egui::Id {
    egui::Id::unique("found setting")
}

pub fn mark_found(ctx: &egui::Context, title: &str) {
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| d.insert_temp(found_id(), (title.to_owned(), now, true)));
}

/// Scrolls to a setting that was just found and keeps it framed for a moment.
fn show_found(ui: &Ui, r: Rect, title: &str) {
    const SHOWN: f64 = 2.5;
    let Some((found, since, fresh)) = ui.data(|d| d.get_temp::<(String, f64, bool)>(found_id()))
    else {
        return;
    };
    let left = since + SHOWN - ui.input(|i| i.time);
    if found != title || left <= 0.0 {
        return;
    }
    if fresh {
        ui.scroll_to_rect(r.expand(40.0), None);
        ui.data_mut(|d| d.insert_temp(found_id(), (found, since, false)));
    }
    ui.painter().rect_stroke(
        r.expand2(vec2(8.0, 4.0)),
        8.0,
        Stroke::new(1.5, pal::accent()),
        StrokeKind::Inside,
    );
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_secs_f64(left));
}

/// Where the parts of a setting go.
struct Places {
    words: Rect,
    control: Rect,
    height: f32,
}

const ROW_HEIGHT: f32 = 40.0;
const ROW_GAP: f32 = 16.0;

/// The words keep clear of the control; without enough room beside it they go above it.
fn words_width(width: f32, control: f32) -> (f32, bool) {
    const LEAST: f32 = 130.0;
    let beside = width - control - ROW_GAP;
    if control <= 0.0 {
        (width, false)
    } else if beside < LEAST {
        (width, true)
    } else {
        (beside, false)
    }
}

fn places(at: Pos2, width: f32, words: Vec2, above: bool, least: f32) -> Places {
    let height = if above {
        words.y + 6.0 + least
    } else {
        words.y.max(least)
    };
    let full = Rect::from_min_size(at, vec2(width, height));
    let top = if above {
        at.y
    } else {
        full.center().y - words.y / 2.0
    };
    let control = if above {
        Rect::from_min_max(pos2(at.x, full.max.y - least), full.max)
    } else {
        full
    };
    Places {
        words: Rect::from_min_size(pos2(at.x, top), words),
        control,
        height,
    }
}

/// One setting of a group: what it is on the left, its control on the right.
pub fn row(ui: &mut Ui, title: &str, hint: &str, control: impl FnOnce(&mut Ui)) {
    row_least(ui, title, hint, ROW_HEIGHT, control);
}

/// A row that may be lower than the usual, for controls that are small, like keys.
pub fn row_least(ui: &mut Ui, title: &str, hint: &str, least: f32, control: impl FnOnce(&mut Ui)) {
    if ui.min_rect().height() > 0.5 {
        divider(ui);
    }
    // How wide the control is shows when it is drawn, so its width is remembered.
    let id = ui.scope_id().with(("width of the control", title));
    let known: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(200.0);
    let width = ui.available_width();
    let (room, above) = words_width(width, known);
    let text = |t: &str, size: f32, c| {
        ui.painter()
            .layout(t.to_owned(), FontId::proportional(size), c, room)
    };
    let head = text(title, 14.0, pal::text());
    let more = (!hint.is_empty()).then(|| text(hint, 12.0, pal::faint()));
    let words = vec2(
        room,
        head.size().y + more.as_ref().map_or(0.0, |g| g.size().y),
    );
    let place = places(
        ui.available_rect_before_wrap().min,
        width,
        words,
        above,
        least,
    );
    let (r, _) = ui.allocate_exact_size(vec2(width, place.height), Sense::hover());
    let below = place.words.min + vec2(0.0, head.size().y);
    ui.painter().galley(place.words.min, head, pal::text());
    if let Some(more) = more {
        ui.painter().galley(below, more, pal::faint());
    }
    let mut right = ui.new_child(
        UiBuilder::new()
            .max_rect(place.control)
            .layout(egui::Layout::right_to_left(Align::Center)),
    );
    control(&mut right);
    let wide = right.min_rect().width();
    if (wide - known).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(id, wide));
        ui.ctx().request_discard("the width of a control");
    }
    show_found(ui, r, title);
}

/// Minus, the value, plus; true when it was changed. For a place that fills from the right.
pub fn stepper(
    ui: &mut Ui,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    step: f32,
    names: [&str; 2],
) -> bool {
    let was = *value;
    if icon_button(ui, *value < *range.end(), ic::NEW, names[1]).clicked() {
        *value += step;
    }
    let (r, _) = ui.allocate_exact_size(vec2(44.0, 30.0), Sense::hover());
    ui.painter().rect(
        r,
        8.0,
        pal::button(),
        Stroke::new(1.0, pal::line()),
        StrokeKind::Inside,
    );
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        *value,
        body(-1.0),
        pal::text(),
    );
    if icon_button(ui, *value > *range.start(), ic::MINUS, names[0]).clicked() {
        *value -= step;
    }
    *value = value.clamp(*range.start(), *range.end());
    *value != was
}

/// A mark in a soft circle of its colour.
pub fn medal(ui: &mut Ui, glyph: char, c: Color32, size: f32) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    ui.painter()
        .circle_filled(r.center(), size / 2.0, pal::alpha(c, 38));
    icon_at(ui.painter(), r.center(), glyph, size * 0.42, c);
}

/// Makes the track of a slider visible.
pub fn slider_look(ui: &mut Ui) {
    ui.visuals_mut().widgets.inactive.bg_fill = pal::mix(pal::page(), pal::text(), 0.22);
    ui.visuals_mut().selection.bg_fill = pal::accent();
}

/// A setting with a toggle; true when it was clicked.
pub fn toggle_row(ui: &mut Ui, title: &str, hint: &str, on: &mut bool) -> bool {
    let mut hit = false;
    row(ui, title, hint, |ui| hit = toggle(ui, on, title));
    hit
}

// ---------------------------------------------------------------- devices

/// Words that tell what a device is; short ones must stand alone. They are looked for in
/// everything known about it, count for more than its maker, and the first that fits wins.
const SIGNS: [(char, &[&str]); 16] = [
    (ic::PRINTER, &["print", "brother", "epson", "canon"]),
    (
        ic::VIDEO_CAMERA,
        &[
            "camera",
            "ipcam",
            "nvr",
            "uniview",
            "hikvision",
            "dahua",
            "reolink",
        ],
    ),
    (
        ic::SMART_HOME,
        &["homeassistant", "home-assistant", "hassio", "openhab"],
    ),
    (ic::METER, &["meter", "homewizard", "inverter"]),
    (ic::THERMOSTAT, &["thermostat"]),
    (
        ic::ACCESS_POINT,
        &["access point", "archer", "ec230", "eap"],
    ),
    (ic::TV, &["tv", "chromecast", "roku"]),
    (ic::SPEAKER, &["sonos", "homepod", "speaker"]),
    (ic::CONSOLE, &["playstation", "xbox", "nintendo"]),
    (ic::TABLET, &["ipad"]),
    (ic::PHONE, &["phone", "pixel", "galaxy", "android"]),
    (ic::LAPTOP, &["macbook", "laptop"]),
    (
        ic::PC,
        &[
            "desktop", "server", "nas", "synology", "imac", "mac-mini", "macmini", "computer",
        ],
    ),
    (ic::CHIP, &["sensor", "raspberry", "arduino"]),
    (
        ic::PLUG,
        &["plug", "socket", "kp105", "kp115", "hs100", "hs110"],
    ),
    (
        ic::IOT,
        &[
            "shelly",
            "sonoff",
            "tasmota",
            "tuya",
            "esp",
            "espressif",
            "vacuum",
            "roborock",
            "washmachine",
            "slzb",
            "eport",
        ],
    ),
];

/// What the devices of a maker most likely are, when nothing else tells. Each entry is
/// whole words of the maker's name, and the first that fits wins: the phone or network
/// side of a company stands before its computers or TVs.
const MAKERS: [(char, &[&str]); 10] = [
    (
        ic::SWITCH,
        &[
            "tp link",
            "ubiquiti",
            "routerboard com",
            "mikrotik",
            "netgear",
            "d link",
            "zyxel",
            "cisco",
            "aruba",
            "ruckus",
            "juniper",
            "tenda",
            "mercusys",
            "linksys",
            "teltonika",
            "draytek",
            "fortinet",
            "asus network",
            "huawei technologies",
        ],
    ),
    (
        ic::VIDEO_CAMERA,
        &[
            "hikvision",
            "ezviz",
            "dahua",
            "uniview",
            "reolink",
            "axis communications",
            "hanwha vision",
            "vivotek",
            "tiandy",
            "amcrest",
        ],
    ),
    (
        ic::PHONE,
        &[
            "apple",
            "samsung electronics",
            "xiaomi",
            "oppo",
            "vivo mobile",
            "oneplus",
            "motorola mobility",
            "huawei device",
            "honor device",
            "realme",
            "hmd global",
            "nothing technology",
            "fairphone",
            "lenovo mobile",
            "microsoft mobile",
            "lg electronics mobile",
        ],
    ),
    (
        ic::PC,
        &[
            "dell",
            "lenovo",
            "lcfc",
            "hewlett packard",
            "hp inc",
            "acer",
            "asustek",
            "micro star",
            "giga byte",
            "intel corporate",
            "microsoft",
            "fujitsu",
        ],
    ),
    (
        ic::PRINTER,
        &[
            "kyocera",
            "ricoh",
            "xerox",
            "lexmark",
            "pantum",
            "konica minolta",
            "zebra technologies",
        ],
    ),
    (ic::TV, &["lg electronics", "vizio", "hisense", "vestel"]),
    (ic::CONSOLE, &["nintendo", "sony interactive"]),
    (ic::THERMOSTAT, &["danfoss", "netatmo", "tado"]),
    (ic::LIGHT, &["signify", "philips lighting", "yeelink"]),
    (ic::IOT, &["aqara", "lumi united", "itead", "high flying"]),
];

fn maker_icon(vendor: &str) -> Option<char> {
    let lower = vendor.to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let spaced = format!(" {} ", words.join(" "));
    MAKERS
        .iter()
        .find(|(_, makers)| makers.iter().any(|m| spaced.contains(&format!(" {m} "))))
        .map(|(glyph, _)| *glyph)
}

/// What a device seems to be, by what is known about it.
pub fn device_icon(d: &Device) -> char {
    const SHORT: usize = 4;
    if let Some(glyph) = d.icon {
        return glyph;
    }
    if d.is_router {
        return ic::ROUTER;
    }
    let vendor = net::vendor(&d.mac);
    let known = format!("{} {} {} {vendor}", d.user, d.name, d.info).to_lowercase();
    let words = known.split(|c: char| !c.is_alphanumeric());
    let says = |sign: &&str| {
        if sign.len() < SHORT {
            words.clone().any(|w| w == *sign)
        } else {
            known.contains(*sign)
        }
    };
    if let Some((glyph, _)) = SIGNS.iter().find(|(_, signs)| signs.iter().any(says)) {
        return *glyph;
    }
    if d.is_self {
        return ic::PC;
    }
    maker_icon(vendor).unwrap_or(ic::DEVICE)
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

/// Every icon there is as a grid of buttons, after one for the guessed icon. `current` is
/// the key in use, if the user chose one; `named` puts each icon's name under it. Gives
/// what was clicked.
pub fn icon_grid(ui: &mut Ui, current: Option<&str>, named: bool) -> Option<Option<&'static str>> {
    const PER_ROW: usize = 6;
    let cell = if named {
        vec2((ui.available_width() / PER_ROW as f32 - 2.0).floor(), 54.0)
    } else {
        Vec2::splat(32.0)
    };
    let mut picked = None;
    let automatic = ui.selectable_label(current.is_none(), "Automatic");
    if automatic.clicked() {
        picked = Some(None);
    }
    ui.add_space(4.0);
    for row in crate::icons::CHOICES.chunks(PER_ROW) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for c in row {
                let on = current == Some(c.key);
                let (r, hit) = ui.allocate_exact_size(cell, Sense::click());
                hit.widget_info(|| {
                    WidgetInfo::selected(egui::Role::RadioButton, true, on, c.title)
                });
                if on {
                    ui.painter()
                        .rect_filled(r, 8.0, pal::alpha(pal::accent(), 60));
                } else if hit.hovered() || hit.has_focus() {
                    ui.painter().rect_filled(r, 8.0, pal::button());
                }
                if on || hit.has_focus() {
                    ui.painter().rect_stroke(
                        r,
                        8.0,
                        Stroke::new(1.2, pal::accent()),
                        StrokeKind::Inside,
                    );
                }
                if named {
                    let at = pos2(r.center().x, r.top() + 19.0);
                    icon_at(ui.painter(), at, c.glyph, 18.0, pal::text());
                    ui.painter().text(
                        pos2(r.center().x, r.bottom() - 11.0),
                        Align2::CENTER_CENTER,
                        c.title,
                        body(-3.0),
                        pal::muted(),
                    );
                } else {
                    icon_at(ui.painter(), r.center(), c.glyph, 16.0, pal::text());
                }
                let hit = if named {
                    hit
                } else {
                    hit.on_hover_text(c.title)
                };
                if hit.clicked() {
                    picked = Some(Some(c.key));
                }
            }
        });
    }
    picked
}

/// The square in front of a device: what it is, in the colour of its state.
pub fn tile(p: &Painter, r: Rect, d: &Device) {
    let c = state_colour(d);
    let round = (r.height() * 0.28).min(8.0);
    p.rect_filled(r, round, pal::alpha(c, 38));
    icon_at(p, r.center(), device_icon(d), r.height() * 0.5, c);
    if d.is_self || d.is_router {
        p.rect_stroke(
            r,
            round,
            Stroke::new(1.2, pal::alpha(pal::accent(), 190)),
            StrokeKind::Inside,
        );
    }
    if d.problem.is_some() {
        // A red dot in the corner, ringed so it stands apart from the tile.
        let at = r.right_top() + vec2(-1.0, 1.0);
        let size = (r.height() * 0.18).max(3.0);
        p.circle_filled(at, size + 1.2, pal::solid());
        p.circle_filled(at, size, pal::red());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shortcut_is_split_into_choices_and_keys() {
        assert_eq!(key_combos("Ctrl+Shift+V"), vec![vec!["Ctrl", "Shift", "V"]]);
        assert_eq!(key_combos("F5 / F8"), vec![vec!["F5"], vec!["F8"]]);
        assert_eq!(
            key_combos("Enter, F2 or Alt+Enter"),
            vec![vec!["Enter"], vec!["F2"], vec!["Alt", "Enter"]]
        );
    }

    #[test]
    fn a_device_is_shown_as_what_its_name_says() {
        let s = crate::engine::start_demo();
        let devices = s.state().devices.clone();
        let icon = |name: &str| {
            device_icon(
                devices
                    .iter()
                    .find(|d| d.name == name || d.user == name)
                    .unwrap(),
            )
        };
        assert_eq!(
            (icon("router"), icon("PRINTER"), icon("MacBook")),
            (ic::ROUTER, ic::PRINTER, ic::LAPTOP)
        );
        assert_eq!(
            (
                icon("Front door"),
                icon("Garage meter"),
                icon("sensor-attic")
            ),
            (ic::VIDEO_CAMERA, ic::METER, ic::CHIP)
        );
        let mut plain = devices[0].clone();
        (plain.is_router, plain.mac, plain.name) = (false, [2, 0, 0, 0, 0, 1], "atvise".into());
        assert_eq!(device_icon(&plain), ic::DEVICE);
        plain.icon = Some(ic::TV);
        assert_eq!(device_icon(&plain), ic::TV);
    }

    #[test]
    fn a_maker_tells_what_an_unnamed_device_likely_is() {
        for (vendor, glyph) in [
            ("TP-LINK TECHNOLOGIES CO.,LTD.", ic::SWITCH),
            ("Routerboard.com", ic::SWITCH),
            ("Dell Inc.", ic::PC),
            ("ASUSTek COMPUTER INC.", ic::PC),
            ("Apple, Inc.", ic::PHONE),
            ("Lenovo Mobile Communication Technology Ltd.", ic::PHONE),
            ("HUAWEI TECHNOLOGIES CO.,LTD", ic::SWITCH),
            ("Huawei Device Co., Ltd.", ic::PHONE),
            ("Zhejiang Uniview Technologies Co.,Ltd.", ic::VIDEO_CAMERA),
            ("LG Electronics (Mobile Communications)", ic::PHONE),
            ("LG Electronics", ic::TV),
            ("Danfoss A/S", ic::THERMOSTAT),
        ] {
            assert_eq!(maker_icon(vendor), Some(glyph), "{vendor}");
        }
        assert_eq!(maker_icon("DellKing Industrial Co., Ltd"), None);
    }

    #[test]
    fn what_a_name_says_counts_for_more_than_the_maker() {
        let s = crate::engine::start_demo();
        let mut d = s.state().devices[0].clone();
        (d.is_router, d.is_self, d.icon) = (false, false, None);
        (d.user, d.info, d.mac) = (String::new(), String::new(), [2, 0, 0, 0, 0, 1]);
        for (name, glyph) in [
            ("homeassistant", ic::SMART_HOME),
            ("Plug-001", ic::PLUG),
            ("shellyplus1", ic::IOT),
            ("Archer C50", ic::ACCESS_POINT),
            ("HW-energysocket homewizard", ic::METER),
        ] {
            d.name = name.into();
            assert_eq!(device_icon(&d), glyph, "{name}");
        }
    }

    #[test]
    fn words_of_a_setting_never_run_behind_its_control() {
        for width in [180.0, 300.0, 420.0, 800.0] {
            for control in [0.0, 44.0, 200.0, 290.0] {
                let (room, above) = words_width(width, control);
                let place = places(Pos2::ZERO, width, vec2(room, 52.0), above, ROW_HEIGHT);
                let drawn = Rect::from_min_max(
                    pos2(place.control.max.x - control, place.control.min.y),
                    place.control.max,
                );
                assert!(
                    control == 0.0 || !place.words.intersects(drawn),
                    "{width} {control}"
                );
                assert!(place.words.max.y <= place.height && room <= width);
            }
        }
    }

    #[test]
    fn a_long_hint_makes_its_row_taller() {
        let ctx = egui::Context::default();
        look(&ctx);
        let mut heights = Vec::new();
        for _ in 0..3 {
            let screen = Rect::from_min_size(Pos2::ZERO, vec2(420.0, 400.0));
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    let hint = "Acrylic blurs what is behind, Mica takes the wallpaper's colours";
                    let start = ui.min_rect().height();
                    row(ui, "Glass", hint, |ui| {
                        ui.allocate_exact_size(vec2(270.0, 34.0), Sense::hover());
                    });
                    heights.push(ui.min_rect().height() - start);
                },
            );
            out.textures_delta.clear(); // nothing is drawn
        }
        assert!(
            heights.last().is_some_and(|h| *h > ROW_HEIGHT),
            "{heights:?}"
        );
    }
}
