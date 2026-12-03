//! The command bar, the filter chips and the status bar of the main view.

use super::widgets::*;
use super::*;

/// Which devices the list shows.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Show {
    All,
    Online,
    Unstable,
    Offline,
    Watched,
    New,
}

impl Show {
    pub const EVERY: [(Show, &str); 6] = [
        (Show::All, "All"),
        (Show::Online, "Online"),
        (Show::Unstable, "Unstable"),
        (Show::Offline, "Offline"),
        (Show::Watched, "Watched"),
        (Show::New, "New"),
    ];

    pub fn takes(self, d: &Device, watch: &[String]) -> bool {
        match self {
            Show::All => true,
            Show::Online => d.active,
            Show::Unstable => d.unstable(),
            Show::Offline => !d.active,
            Show::Watched => store::watches(watch, d),
            Show::New => d.fresh,
        }
    }
}

impl App {
    pub(super) fn command_bar(&mut self, ui: &mut Ui, cmds: &mut Vec<Cmd>, snap: &Snap) {
        let any = !self.selected.is_empty();
        let rows = !self.rows.is_empty();
        ui.horizontal(|ui| {
            ui.set_height(34.0);
            if scan_button(ui, snap) {
                cmds.push(if snap.scanning { Cmd::Stop } else { Cmd::Start });
            }
            ui.add_space(4.0);
            self.search(ui);
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let more = icon_button(ui, true, Icon::More, "More");
                egui::Popup::menu(&more).show(|ui| self.more_menu(ui, cmds, snap.scanning));
                let mut tool = |ui: &mut Ui, on: bool, icon: Icon, tip: &str, c: Cmd| {
                    if icon_button(ui, on, icon, tip).clicked() {
                        cmds.push(c);
                    }
                };
                tool(ui, true, Icon::Gear, "Settings (F9)", Cmd::Options);
                ui.add_space(6.0);
                tool(ui, rows, Icon::Report, "Report of the list", Cmd::Report);
                tool(ui, any, Icon::Save, "Save selected (Ctrl+S)", Cmd::Save);
                tool(ui, any, Icon::Copy, "Copy selected (Ctrl+C)", Cmd::Copy);
            });
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            for (i, (show, name)) in Show::EVERY.into_iter().enumerate() {
                let dot = [None, Some(GREEN), Some(AMBER), Some(RED), Some(BLUE), Some(BLUE)][i];
                if chip(ui, name, self.counts[i], dot, show == Show::Watched, self.show == show) {
                    self.show = show;
                    self.built = None;
                }
            }
            if self.show == Show::New && self.counts[Show::New as usize] > 0 && ui.button("Mark all as seen").clicked() {
                cmds.push(Cmd::AllSeen);
            }
        });
    }

    fn search(&mut self, ui: &mut Ui) {
        let width = (ui.available_width() - 210.0).clamp(80.0, 340.0);
        let edit = TextEdit::singleline(&mut self.find)
            .desired_width(width - 40.0)
            .hint_text("Search name, address, maker...")
            .margin(egui::Margin { left: 30, right: 8, top: 7, bottom: 7 });
        let r = ui.add(edit);
        if std::mem::take(&mut self.find_focus) {
            r.request_focus();
        }
        if r.changed() {
            self.built = None;
        }
        let c = pos2(r.rect.min.x + 16.0, r.rect.center().y);
        ui.painter().circle_stroke(c + vec2(-1.0, -1.0), 4.2, Stroke::new(1.4, MUTED));
        ui.painter().line_segment([c + vec2(2.2, 2.2), c + vec2(5.2, 5.2)], Stroke::new(1.4, MUTED));
    }

    fn more_menu(&mut self, ui: &mut Ui, cmds: &mut Vec<Cmd>, scanning: bool) {
        let any = !self.selected.is_empty();
        let rows = !self.rows.is_empty();
        ui.set_min_width(250.0);
        let mut item = |ui: &mut Ui, on: bool, text: &str, key: &str, c: Cmd| {
            if ui.add_enabled(on, Button::new(text).shortcut_text(key)).clicked() {
                cmds.push(c);
                ui.close();
            }
        };
        item(ui, !scanning, "Start scanning", "F5", Cmd::Start);
        item(ui, scanning, "Stop scanning", "F8", Cmd::Stop);
        ui.separator();
        item(ui, any, "Device details", "Enter", Cmd::Properties);
        item(ui, any, "Copy selected", "Ctrl+C", Cmd::Copy);
        item(ui, rows, "Select all", "Ctrl+A", Cmd::SelectAll);
        item(ui, any, "Deselect all", "Ctrl+D", Cmd::SelectNone);
        item(ui, any, "Forget disconnected", "", Cmd::Forget);
        item(ui, self.counts[Show::New as usize] > 0, "Mark new devices as seen", "", Cmd::AllSeen);
        ui.separator();
        item(ui, any, "Save selected...", "Ctrl+S", Cmd::Save);
        item(ui, rows, "Save list...", "", Cmd::SaveAll);
        item(ui, rows, "Report of the list", "", Cmd::Report);
        item(ui, any, "Report of selected", "", Cmd::ReportSelected);
        ui.separator();
        item(ui, true, "Choose columns...", "", Cmd::Columns);
        item(ui, rows, "Fit columns", "Ctrl+Plus", Cmd::AutoSize);
        ui.separator();
        item(ui, true, "Watch list", "", Cmd::Watch);
        item(ui, true, "Settings", "F9", Cmd::Options);
        item(ui, true, "Check for updates", "", Cmd::CheckUpdate);
        item(ui, true, "About", "", Cmd::About);
        ui.separator();
        item(ui, true, "Exit", "", Cmd::Exit);
    }

    pub(super) fn status(&self, ui: &mut Ui, snap: &Snap, cmds: &mut Vec<Cmd>) {
        ui.horizontal_centered(|ui| {
            ui.style_mut().visuals.override_text_color = Some(MUTED);
            let mut t = format!("{} shown", self.rows.len());
            if !self.selected.is_empty() {
                t += &format!(", {} selected", self.selected.len());
            }
            ui.label(t);
            if !self.note.is_empty() {
                ui.separator();
                ui.label(&self.note);
            }
            update_note(ui, cmds);
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                ui.label(&snap.network);
                ui.separator();
                if !snap.error.is_empty() {
                    ui.colored_label(RED, &snap.error);
                    return;
                }
                let mut t = match (snap.scanning, snap.last_ms) {
                    (true, _) => format!("Scanning {} of {}", snap.done, snap.total),
                    (_, Some(ms)) => format!("{} addresses in {:.1} s", snap.total, ms as f32 / 1000.0),
                    _ => "Ready".to_owned(),
                };
                if let (false, Some(s)) = (snap.scanning, snap.next_in) {
                    t += &format!("  \u{00b7}  next scan in {s} s");
                }
                ui.label(t);
            });
        });
    }
}

/// The main button; while scanning it stops, and fills up.
fn scan_button(ui: &mut Ui, snap: &Snap) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(104.0, 32.0), Sense::click());
    let text = if snap.scanning { "Stop" } else { "Scan" };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    let p = ui.painter();
    let dark = Color32::from_rgb(0x17, 0x58, 0x9e);
    p.rect_filled(r, 6.0, if resp.is_pointer_button_down_on() || snap.scanning { dark } else { BLUE });
    if snap.scanning {
        let f = snap.done as f32 / snap.total.max(1) as f32;
        let clip = Rect::from_min_size(r.min, vec2(r.width() * f, r.height()));
        p.with_clip_rect(clip.intersect(p.clip_rect())).rect_filled(r, 6.0, BLUE);
    } else if resp.hovered() {
        p.rect_filled(r, 6.0, Color32::from_white_alpha(22));
    }
    if resp.has_focus() {
        p.rect_stroke(r.expand(2.0), 8.0, Stroke::new(1.5, BLUE), StrokeKind::Inside);
    }
    let c = pos2(r.min.x + 28.0, r.center().y);
    if snap.scanning {
        p.rect_filled(Rect::from_center_size(c, Vec2::splat(10.0)), 1.5, Color32::WHITE);
    } else {
        let pts = vec![c + vec2(-4.0, -6.0), c + vec2(6.0, 0.0), c + vec2(-4.0, 6.0)];
        p.add(egui::Shape::convex_polygon(pts, Color32::WHITE, Stroke::NONE));
    }
    p.text(pos2(r.min.x + 44.0, r.center().y), Align2::LEFT_CENTER, text, semibold(13.0), Color32::WHITE);
    resp.on_hover_text(if snap.scanning { "Stop scanning (F8)" } else { "Scan now (F5)" }).clicked()
}

fn chip(ui: &mut Ui, name: &str, count: usize, dot: Option<Color32>, starred: bool, on: bool) -> bool {
    let font = FontId::proportional(12.5);
    let text = ui.painter().layout_no_wrap(format!("{name}  {count}"), font, if on { BLUE } else { TEXT });
    let lead = if dot.is_some() { 26.0 } else { 14.0 };
    let (r, resp) = ui.allocate_exact_size(vec2(lead + text.size().x + 14.0, 28.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
    let (fill, edge) = match (on, resp.hovered()) {
        (true, _) => (Color32::from_rgb(0xe3, 0xef, 0xfb), BLUE),
        (_, true) => (Color32::WHITE, FAINT),
        _ => (card_fill(), CARD_EDGE),
    };
    let p = ui.painter();
    p.rect_filled(r, 14.0, fill);
    p.rect_stroke(r, 14.0, Stroke::new(1.0, edge), StrokeKind::Inside);
    if resp.has_focus() {
        p.rect_stroke(r.expand(2.0), 16.0, Stroke::new(1.5, BLUE), StrokeKind::Inside);
    }
    if let Some(c) = dot {
        let at = pos2(r.min.x + 16.0, r.center().y);
        if starred {
            star(p, at, 5.5, true, false);
        } else {
            p.circle_filled(at, 4.0, c);
        }
    }
    p.galley(pos2(r.min.x + lead, r.center().y - text.size().y / 2.0), text, TEXT);
    resp.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_count_the_right_devices() {
        let s = crate::engine::start_demo();
        let cfg = s.config().clone();
        let list = visible(&s.state(), &cfg);
        let count = |show: Show| list.iter().filter(|d| show.takes(d, &cfg.watch)).count();
        assert_eq!(Show::EVERY.map(|(show, _)| count(show)), [11, 10, 2, 1, 2, 1]);
    }
}
