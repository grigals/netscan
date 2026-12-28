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
        (Show::Problems, "Issues"),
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
        const FOOT: f32 = 166.0;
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
                ic::NETWORK,
                crate::map::NAME,
                Tail::Beta,
                self.map_open(),
                None,
            ) {
                cmds.push(Cmd::Map);
            }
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
            if self.rename_box(ui) {
                return;
            }
            let picker = network(ui, &snap.network);
            // `--dialog adapters` opens the menu for the picture of a check.
            let pictured = self
                .shot
                .as_ref()
                .is_some_and(|s| s.frames == SHOW_MENU_AT && s.open.as_deref() == Some("adapters"));
            if picker.clicked() || pictured {
                self.adapters = self.adapters_now();
            }
            let mut menu = egui::Popup::menu(&picker);
            if pictured {
                menu = menu.open_memory(egui::SetOpenCommand::Bool(true));
            }
            menu.show(|ui| self.adapter_menu(ui));
        });
    }

    /// The adapters to choose from; the demo has only its made-up one.
    fn adapters_now(&self) -> Vec<Adapter> {
        if self.s.demo {
            self.s.state().adapter.iter().cloned().collect()
        } else {
            net::adapters()
        }
    }

    /// The network's name being typed, in place of the picker; false when it is not.
    fn rename_box(&mut self, ui: &mut Ui) -> bool {
        let Some((text, focus)) = &mut self.renaming else {
            return false;
        };
        let field = ui.add(
            TextEdit::singleline(text)
                .desired_width(ui.available_width())
                .hint_text("Name of this network"),
        );
        if std::mem::take(focus) {
            field.request_focus();
        }
        if field.lost_focus() {
            // Enter keeps it; Esc or a click elsewhere leaves the name as it was.
            let enter = ui.input(|i| i.key_pressed(Key::Enter));
            let name = text.trim().to_owned();
            self.renaming = None;
            if enter && !name.is_empty() && !self.s.demo {
                if engine::rename_network(&self.s, &name) {
                    self.reload_map();
                } else {
                    self.note = "The name could not be saved.".to_owned();
                }
            }
        }
        true
    }

    /// The network's own entries in the picker: its name, and a saved map that may be its.
    fn name_menu(&mut self, ui: &mut Ui) {
        let (name, maybe) = {
            let st = self.s.state();
            (st.site_name.clone(), st.site_maybe.clone())
        };
        if name.is_empty() {
            return;
        }
        ui.separator();
        if ui.button("Rename this network...").clicked() {
            self.renaming = Some((name, true));
            ui.close();
        }
        if let Some((stem, known)) = maybe
            && ui
                .button(format!("This is \u{201c}{known}\u{201d}"))
                .on_hover_text("Use the saved map and devices of that network here")
                .clicked()
        {
            if engine::join_network(&self.s, &stem) {
                self.reload_map();
            } else {
                self.note = "The map could not be saved.".to_owned();
            }
            ui.close();
        }
    }

    /// Picks the scanned network, the same choice as in Settings.
    fn adapter_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(250.0);
        for Choice { id, text, on } in adapter_choices(&self.adapters, &self.cfg.adapter) {
            if ui.add(Button::selectable(on, text)).clicked() {
                if !on {
                    self.cfg.adapter = id;
                    self.apply();
                }
                ui.close();
            }
        }
        self.name_menu(ui);
        ui.separator();
        if ui
            .button("Change IP address...")
            .on_hover_text("Opens Windows' Network Connections")
            .clicked()
        {
            win::open_connections();
            ui.close();
        }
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
            if nav(
                ui,
                glyph,
                name,
                tail,
                self.show == show && !self.map_open(),
                tint,
            ) {
                self.map = None;
                self.show = show;
                self.built = None;
            }
        }
        let (known, mut all) = {
            let st = self.s.state();
            (st.network.is_some(), st.all_networks)
        };
        if (known || all)
            && ui
                .checkbox(&mut all, "All networks")
                .on_hover_text("List the devices of every network, not only this one")
                .changed()
        {
            self.s.state().all_networks = all;
            self.built = None;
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
            if working_button(ui, glyph, text, filled)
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
            if search_field(
                ui,
                &mut self.find,
                "Search name, address, maker; -word hides",
                id,
            )
            .changed()
            {
                self.built = None;
            }
        });
    }

    fn more_menu(&mut self, ui: &mut Ui, cmds: &mut Vec<Cmd>, scanning: bool) {
        let any = !self.selected.is_empty();
        let rows = !self.rows.is_empty();
        ui.set_min_width(250.0);
        let mut item = |ui: &mut Ui, on: bool, text: &str, key: &str, c: Cmd| {
            let r = ui.add_enabled(on, Button::new(text).shortcut_text(key));
            if r.clicked() {
                cmds.push(c);
                ui.close();
            }
            // Where it went, so a mark can follow it.
            r.rect
        };
        item(ui, !scanning, "Start scanning", "F5", Cmd::Start);
        item(ui, scanning, "Stop scanning", "F8", Cmd::Stop);
        ui.separator();
        item(ui, any, "Device details", "Enter", Cmd::Properties);
        let route = item(ui, true, "Trace route...", "", Cmd::Route);
        beta(ui.painter(), route.right_center() - vec2(6.0, 0.0));
        item(ui, any, "Monitor or stop monitoring", "Ctrl+T", Cmd::Star);
        item(ui, any, "Copy selected", "Ctrl+C", Cmd::Copy);
        item(ui, rows, "Select all", "Ctrl+A", Cmd::SelectAll);
        item(ui, any, "Deselect all", "Ctrl+D", Cmd::SelectNone);
        let ssh = self
            .rows
            .iter()
            .any(|r| r.dev.active && r.dev.ssh.is_some() && self.selected.contains(&r.dev.key()));
        item(ui, ssh, "Connect with SSH...", "", Cmd::Ssh);
        let wake = item(ui, any, "Wake up selected", "", Cmd::Wake);
        beta(ui.painter(), wake.right_center() - vec2(6.0, 0.0));
        item(ui, any, "Forget disconnected", "", Cmd::Forget);
        let picked_new = self
            .rows
            .iter()
            .any(|r| r.dev.fresh && self.selected.contains(&r.dev.key()));
        item(ui, picked_new, "Mark selected as seen", "", Cmd::Seen);
        let issues = self
            .rows
            .iter()
            .any(|r| r.dev.problem.is_some() && self.selected.contains(&r.dev.key()));
        item(ui, issues, "Accept issues of selected", "", Cmd::Accept);
        item(
            ui,
            !self.cfg.accepted.is_empty(),
            "Show accepted issues again",
            "",
            Cmd::UnacceptAll,
        );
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
            ui.style_mut().override_font_id = Some(body(-1.0));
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

/// The frame at which `--dialog adapters` opens the adapter menu.
const SHOW_MENU_AT: u32 = 100;

/// How an adapter is named in menus.
pub(super) fn adapter_label(a: &Adapter) -> String {
    format!("{}  -  {}/{}", a.name, net::ip_str(a.ip), a.prefix)
}

/// A line in the adapter menu.
struct Choice {
    /// The adapter's id, empty for automatic.
    id: String,
    text: String,
    on: bool,
}

/// Automatic first, then every adapter; only the chosen one is ticked.
fn adapter_choices(adapters: &[Adapter], chosen: &str) -> Vec<Choice> {
    let automatic = Choice {
        id: String::new(),
        text: "Automatic".to_owned(),
        on: chosen.is_empty(),
    };
    // An empty id would match automatic, so it never ticks an adapter.
    let each = adapters.iter().map(|a| Choice {
        id: a.id.clone(),
        text: adapter_label(a),
        on: !chosen.is_empty() && a.id == chosen,
    });
    std::iter::once(automatic).chain(each).collect()
}

/// Which network is scanned, below the side list; a click offers the others.
fn network(ui: &mut Ui, name_and_address: &str) -> Response {
    const TIP: &str = "Change network adapter";
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
    let (name, address) = name_and_address
        .split_once("  ")
        .unwrap_or(("No network", ""));
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{TIP}: {name}"))
    });
    let p = ui.painter();
    if resp.hovered() {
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
    if r.width() < ICONS_ONLY {
        icon_at(p, r.center(), ic::NETWORK, 15.0, pal::faint());
        return resp.on_hover_text(format!(
            "{name_and_address}
{TIP}"
        ));
    }
    let (x, width) = (r.min.x + 40.0, r.width() - 44.0);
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
        bold(-2.0),
        pal::muted(),
        width,
    );
    one_line(
        p,
        pos2(x, r.center().y + 8.0),
        address,
        body(-2.0),
        pal::faint(),
        width,
    );
    resp.on_hover_text(TIP)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_adapter_menu_starts_with_automatic_then_lists_each_adapter() {
        let wired = Adapter {
            id: "{wired}".into(),
            name: "Ethernet 5".into(),
            ip: u32::from(std::net::Ipv4Addr::new(172, 16, 0, 222)),
            prefix: 16,
            ..Default::default()
        };
        let choices = adapter_choices(&[wired], "{wired}");
        let texts: Vec<&str> = choices.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(texts, ["Automatic", "Ethernet 5  -  172.16.0.222/16"]);
        assert_eq!(choices[1].id, "{wired}");
        assert!(!choices[0].on && choices[1].on);
    }

    #[test]
    fn only_automatic_is_ticked_when_no_adapter_is_chosen() {
        let unnamed = [Adapter::default(), Adapter::default()];
        let ticked: Vec<bool> = adapter_choices(&unnamed, "").iter().map(|c| c.on).collect();
        assert_eq!(ticked, [true, false, false]);
    }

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
