//! The side list, the command bar and the status bar of the main view.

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
    Problems,
}

impl Show {
    pub const EVERY: [(Show, &str); 7] = [
        (Show::All, "All"),
        (Show::Online, "Online"),
        (Show::Unstable, "Unstable"),
        (Show::Offline, "Offline"),
        (Show::Watched, "Monitored"),
        (Show::New, "New"),
        (Show::Problems, "Problems"),
    ];

    pub fn takes(self, d: &Device, watch: &[String]) -> bool {
        match self {
            Show::All => true,
            Show::Online => d.active,
            Show::Unstable => d.unstable(),
            Show::Offline => !d.active,
            Show::Watched => store::watches(watch, d),
            Show::New => d.fresh,
            Show::Problems => d.problem.is_some(),
        }
    }
}

impl App {
    pub(super) fn side(&mut self, ui: &mut Ui, r: Rect, cmds: &mut Vec<Cmd>, snap: &Snap) {
        const FOOT: f32 = 128.0;
        let list = Rect::from_min_max(r.min, pos2(r.max.x, r.max.y - FOOT));
        ui.scope_builder(egui::UiBuilder::new().max_rect(list), |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            if side_head(ui, "Devices") {
                cmds.push(Cmd::Side);
            }
            self.filters(ui, cmds);
        });
        let foot = Rect::from_min_max(pos2(r.min.x, list.max.y), r.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(foot), |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            if nav(
                ui,
                ic::MINI,
                "Mini monitor",
                Tail::Nothing,
                self.cfg.mini,
                None,
            ) {
                cmds.push(Cmd::Mini);
            }
            let waiting = matches!(update::status(), Status::Available(_) | Status::Ready(..));
            if nav(
                ui,
                ic::SETTINGS,
                "Settings",
                if waiting { Tail::Dot } else { Tail::Nothing },
                false,
                None,
            ) {
                cmds.push(Cmd::Options);
            }
            ui.add_space(8.0);
            network(ui, &snap.network);
        });
    }

    fn filters(&mut self, ui: &mut Ui, cmds: &mut Vec<Cmd>) {
        for (i, (show, name)) in Show::EVERY.into_iter().enumerate() {
            let (glyph, tint) = match show {
                Show::All => (ic::ALL, None),
                Show::Online => (ic::ONLINE, Some(pal::green())),
                Show::Unstable => (ic::WARN, Some(pal::amber())),
                Show::Offline => (ic::OFFLINE, Some(pal::red())),
                Show::Watched => (ic::STAR_ON, Some(pal::gold())),
                Show::New => (ic::NEW, Some(pal::blue())),
                Show::Problems => (ic::PROBLEM, Some(pal::red())),
            };
            let tail = if show == Show::Problems {
                Tail::CountBeta(self.counts[i])
            } else {
                Tail::Count(self.counts[i])
            };
            if nav(ui, glyph, name, tail, self.show == show, tint) {
                self.show = show;
                self.built = None;
            }
        }
        if self.show == Show::New && self.counts[Show::New as usize] > 0 {
            ui.add_space(6.0);
            if nav(ui, ic::SEEN, "Mark all as seen", Tail::Nothing, false, None) {
                cmds.push(Cmd::AllSeen);
            }
        }
    }

    pub(super) fn content(&mut self, ui: &mut Ui, r: Rect, cmds: &mut Vec<Cmd>, snap: &Snap) {
        let status = match (self.cfg.status_bar, self.cfg.compact) {
            (false, _) => 8.0,
            (_, true) => 26.0,
            _ => 34.0,
        };
        panel(ui.painter(), r);
        let head = Rect::from_min_size(r.min + vec2(12.0, 12.0), vec2(r.width() - 24.0, 36.0));
        let foot = Rect::from_min_max(
            pos2(r.min.x + 16.0, r.max.y - status),
            pos2(r.max.x - 16.0, r.max.y),
        );
        let list = Rect::from_min_max(
            pos2(
                r.min.x + 8.0,
                head.max.y + if self.cfg.compact { 2.0 } else { 8.0 },
            ),
            pos2(r.max.x - 8.0, foot.min.y),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(head), |ui| {
            self.command_bar(ui, cmds, snap)
        });
        ui.scope_builder(egui::UiBuilder::new().max_rect(list), |ui| {
            self.table(ui, cmds)
        });
        if self.cfg.status_bar {
            ui.painter()
                .hline(r.x_range(), foot.min.y, Stroke::new(1.0, pal::line()));
            ui.scope_builder(egui::UiBuilder::new().max_rect(foot), |ui| {
                self.status(ui, snap, cmds)
            });
        }
    }

    fn command_bar(&mut self, ui: &mut Ui, cmds: &mut Vec<Cmd>, snap: &Snap) {
        let any = !self.selected.is_empty();
        let rows = !self.rows.is_empty();
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let (glyph, text, tip) = if snap.scanning {
                (ic::STOP, "Stop", "Stop scanning (F8)")
            } else {
                (ic::PLAY, "Scan", "Scan now (F5)")
            };
            let filled = snap
                .scanning
                .then(|| snap.done as f32 / snap.total.max(1) as f32);
            if primary(ui, glyph, text, filled)
                .on_hover_text(tip)
                .clicked()
            {
                cmds.push(if snap.scanning { Cmd::Stop } else { Cmd::Start });
            }
            ui.add_space(4.0);
            let more = icon_button(ui, true, ic::MORE, "More");
            egui::Popup::menu(&more).show(|ui| self.more_menu(ui, cmds, snap.scanning));
            let tip = if self.cfg.compact {
                "Roomy list (Ctrl+L)"
            } else {
                "Compact list (Ctrl+L)"
            };
            let rows_glyph = if self.cfg.compact {
                ic::ROOMY
            } else {
                ic::COMPACT
            };
            if icon_button(ui, true, rows_glyph, tip).clicked() {
                cmds.push(Cmd::Compact);
            }
            for (on, glyph, tip, c) in [
                (rows, ic::REPORT, "Report of the list", Cmd::Report),
                (any, ic::SAVE, "Save selected (Ctrl+S)", Cmd::Save),
                (any, ic::COPY, "Copy selected (Ctrl+C)", Cmd::Copy),
            ] {
                if icon_button(ui, on, glyph, tip).clicked() {
                    cmds.push(c);
                }
            }
            ui.add_space(4.0);
            let id = egui::Id::unique("search");
            if std::mem::take(&mut self.find_focus) {
                ui.memory_mut(|m| m.request_focus(id));
            }
            if search_field(ui, &mut self.find, "Search name, address, maker...", id).changed() {
                self.built = None;
            }
        });
    }

    fn more_menu(&mut self, ui: &mut Ui, cmds: &mut Vec<Cmd>, scanning: bool) {
        let any = !self.selected.is_empty();
        let rows = !self.rows.is_empty();
        ui.set_min_width(250.0);
        let mut item = |ui: &mut Ui, on: bool, text: &str, key: &str, c: Cmd| {
            if ui
                .add_enabled(on, Button::new(text).shortcut_text(key))
                .clicked()
            {
                cmds.push(c);
                ui.close();
            }
        };
        item(ui, !scanning, "Start scanning", "F5", Cmd::Start);
        item(ui, scanning, "Stop scanning", "F8", Cmd::Stop);
        ui.separator();
        item(ui, any, "Device details", "Enter", Cmd::Properties);
        item(ui, any, "Monitor or stop monitoring", "Ctrl+T", Cmd::Star);
        item(ui, any, "Copy selected", "Ctrl+C", Cmd::Copy);
        item(ui, rows, "Select all", "Ctrl+A", Cmd::SelectAll);
        item(ui, any, "Deselect all", "Ctrl+D", Cmd::SelectNone);
        item(ui, any, "Forget disconnected", "", Cmd::Forget);
        item(
            ui,
            self.counts[Show::New as usize] > 0,
            "Mark new devices as seen",
            "",
            Cmd::AllSeen,
        );
        ui.separator();
        item(ui, any, "Save selected...", "Ctrl+S", Cmd::Save);
        item(ui, rows, "Save list...", "", Cmd::SaveAll);
        item(ui, rows, "Report of the list", "", Cmd::Report);
        item(ui, any, "Report of selected", "", Cmd::ReportSelected);
        ui.separator();
        item(ui, true, "Choose columns...", "", Cmd::Columns);
        item(ui, rows, "Fit columns", "Ctrl+E", Cmd::AutoSize);
        item(
            ui,
            true,
            if self.cfg.compact {
                "Roomy list"
            } else {
                "Compact list"
            },
            "Ctrl+L",
            Cmd::Compact,
        );
        item(ui, true, "Larger text", "Ctrl+Plus", Cmd::Bigger);
        item(ui, true, "Smaller text", "Ctrl+Minus", Cmd::Smaller);
        item(ui, true, "Usual text size", "Ctrl+0", Cmd::UsualSize);
        ui.separator();
        item(ui, true, "Small or wide side list", "Ctrl+B", Cmd::Side);
        item(ui, true, "Mini monitor", "Ctrl+M", Cmd::Mini);
        item(ui, true, "Monitored devices", "", Cmd::Watch);
        item(ui, true, "Settings", "F9", Cmd::Options);
        item(ui, true, "Check for updates", "", Cmd::CheckUpdate);
        item(ui, true, "About", "", Cmd::About);
        ui.separator();
        item(ui, true, "Exit", "", Cmd::Exit);
    }

    pub(super) fn status(&self, ui: &mut Ui, snap: &Snap, cmds: &mut Vec<Cmd>) {
        ui.horizontal_centered(|ui| {
            ui.style_mut().visuals.override_text_color = Some(pal::faint());
            ui.style_mut().override_font_id = Some(FontId::proportional(12.5));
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
                if !snap.error.is_empty() {
                    ui.colored_label(pal::red(), &snap.error);
                    return;
                }
                let mut t = match (snap.scanning, snap.last_ms) {
                    (true, _) => format!("Scanning {} of {}", snap.done, snap.total),
                    (_, Some(ms)) => {
                        format!("{} addresses in {:.1} s", snap.total, ms as f32 / 1000.0)
                    }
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

/// Which network is scanned, below the side list.
fn network(ui: &mut Ui, name_and_address: &str) {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
    let (name, address) = name_and_address
        .split_once("  ")
        .unwrap_or(("No network", ""));
    if r.width() < ICONS_ONLY {
        icon_at(ui.painter(), r.center(), ic::NETWORK, 15.0, pal::faint());
        resp.on_hover_text(name_and_address);
        return;
    }
    let (p, x, width) = (ui.painter(), r.min.x + 40.0, r.width() - 44.0);
    icon_at(
        p,
        pos2(r.min.x + 22.0, r.center().y),
        ic::NETWORK,
        15.0,
        pal::faint(),
    );
    one_line(
        p,
        pos2(x, r.center().y - 8.0),
        name,
        semibold(12.0),
        pal::muted(),
        width,
    );
    one_line(
        p,
        pos2(x, r.center().y + 8.0),
        address,
        FontId::proportional(11.5),
        pal::faint(),
        width,
    );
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
        assert_eq!(
            Show::EVERY.map(|(show, _)| count(show)),
            [12, 11, 2, 1, 2, 1, 2]
        );
    }
}
