//! The Map Builder window: the network drawn as cards, from `map` and its layout.

use super::widgets::*;
use super::*;
use crate::map::layout::{self, Layout};
use crate::map::{self, Entry, Kind, Loaded, Merged, NodeId, Seen, Site, SiteFile};
use std::collections::HashMap;

/// Room kept around everything when the map is fitted to the window.
const FIT_MARGIN: f32 = 40.0;
const ZOOM: std::ops::RangeInclusive<f32> = 0.2..=2.0;
/// Below this the cards show their name only; below `LABELS`, nothing.
const SMALL: f32 = 0.55;
const LABELS: f32 = 0.3;
const TRAY_WIDTH: f32 = 190.0;

pub struct MapWindow {
    site: Site,
    /// Why the map shown is not the saved one, if it is not.
    notice: String,
    pan: Vec2,
    zoom: f32,
    /// Fit to the window with the next frame.
    fit: bool,
    selected: Option<NodeId>,
}

/// What a line of a card is, for its look.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tone {
    Title,
    /// The name is only a stand-in: faint and slanted.
    StandIn,
    Normal,
    Mono,
    Faint,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Line {
    pub text: String,
    pub tone: Tone,
}

fn line(text: impl Into<String>, tone: Tone) -> Line {
    Line {
        text: text.into(),
        tone,
    }
}

/// What the scan knows about a device, as the list shows it.
#[derive(Clone, Default)]
pub struct Facts {
    pub ip: String,
    pub mac: String,
    pub vendor: String,
    pub ping: String,
    pub seen: String,
}

impl Facts {
    fn of(d: &Device) -> Self {
        Self {
            ip: d.cell(Col::Ip),
            mac: d.cell(Col::Mac),
            vendor: d.cell(Col::Company),
            ping: d.cell(Col::Ping),
            seen: if d.active {
                "now".to_owned()
            } else {
                d.cell(Col::Last)
            },
        }
    }
}

/// The lines of a card: the first row always, then what is switched on.
/// `below` is how many devices hang directly from a switch.
pub fn card_lines(e: &Entry, facts: Option<&Facts>, fields: &[String], below: usize) -> Vec<Line> {
    let on = |key: &str| fields.iter().any(|f| f == key);
    let title = if e.placeholder {
        Tone::StandIn
    } else {
        Tone::Title
    };
    let mut lines = vec![line(e.name.clone(), title)];
    if e.kind != Kind::Device {
        if on("ip") {
            match e.ip {
                Some(ip) => lines.push(line(net::ip_str(ip), Tone::Normal)),
                None if e.kind.is_hub() => lines.push(line("no IP \u{b7} unmanaged", Tone::Faint)),
                None => {}
            }
        }
        lines.push(line(
            match below {
                1 => "1 device".to_owned(),
                n => format!("{n} devices"),
            },
            Tone::Normal,
        ));
        if on("vlan") {
            lines.extend(e.vlan.map(|v| line(format!("VLAN {v}"), Tone::Normal)));
        }
        return lines;
    }
    let text = |s: &str| (!s.is_empty()).then(|| s.to_owned());
    let ip = facts
        .and_then(|f| text(&f.ip))
        .or_else(|| e.ip.map(net::ip_str));
    let mac = facts
        .and_then(|f| text(&f.mac))
        .or_else(|| e.id.mac_text().map(str::to_uppercase));
    if on("ip") {
        lines.extend(ip.map(|t| line(t, Tone::Normal)));
    }
    if on("mac") {
        lines.extend(mac.map(|t| line(t, Tone::Mono)));
    }
    if on("host") && !e.hostname.is_empty() && e.hostname != e.name {
        lines.push(line(format!("host: {}", e.hostname), Tone::Normal));
    }
    if on("vendor") {
        lines.extend(
            facts
                .and_then(|f| text(&f.vendor))
                .map(|t| line(t, Tone::Normal)),
        );
    }
    if on("ping") {
        lines.extend(
            facts
                .and_then(|f| text(&f.ping))
                .map(|t| line(t, Tone::Normal)),
        );
    }
    if on("seen") {
        lines.extend(
            facts
                .and_then(|f| text(&f.seen))
                .map(|t| line(format!("seen {t}"), Tone::Normal)),
        );
    }
    if on("vlan") {
        lines.push(match e.vlan {
            Some(v) => line(format!("VLAN {v}"), Tone::Normal),
            None => line("VLAN not stated", Tone::Faint),
        });
    }
    if on("port") {
        lines.extend(e.link.clone().map(|t| line(t, Tone::Normal)));
    }
    lines
}

impl MapWindow {
    /// The map that was open last, else the first there is, else a new one.
    fn open(cfg: &Config) -> Self {
        let mut notice = String::new();
        let mut site = None;
        let stems: Vec<String> = std::iter::once(cfg.map_last_site.clone())
            .chain(map::sites().into_iter().map(|(stem, _)| stem))
            .filter(|s| !s.is_empty())
            .collect();
        for stem in stems {
            match SiteFile::named(&stem).map(|f| f.load()) {
                Some(Loaded::Site(s)) => {
                    site = Some(s);
                    break;
                }
                Some(Loaded::Damaged) => {
                    notice = "A saved map could not be read. A copy was kept beside it.".to_owned();
                }
                _ => {}
            }
        }
        let site = site.unwrap_or_else(|| Site {
            name: "Home".to_owned(),
            ..Site::default()
        });
        Self::with(site, notice)
    }

    fn with(site: Site, notice: String) -> Self {
        Self {
            site,
            notice,
            pan: Vec2::ZERO,
            zoom: 1.0,
            fit: true,
            selected: None,
        }
    }

    /// A made-up map for the pictures: two switches with some of the devices.
    fn demo(devices: &[Device]) -> Self {
        use map::{Edit, Kind};
        let mut site = Site {
            name: "Demo".to_owned(),
            ..Site::default()
        };
        let mut add = |name: &str, kind: Kind| {
            let edit = Edit::AddHub {
                name: name.to_owned(),
                kind,
                parent: Some(NodeId::router()),
            };
            site.apply(edit).ok().flatten()
        };
        let hubs = [add("Office", Kind::Switch), add("Lounge", Kind::Ap)];
        for (i, d) in devices.iter().filter(|d| d.active).take(6).enumerate() {
            if let Some(hub) = &hubs[i % 2] {
                let edit = Edit::Place {
                    id: NodeId::from_mac(&d.mac),
                    parent: Some(hub.clone()),
                    label: None,
                };
                let _ = site.apply(edit);
            }
        }
        Self::with(site, String::new())
    }
}

fn seen_from(devices: &[Device]) -> Vec<Seen> {
    devices
        .iter()
        .filter(|d| d.active)
        .map(|d| Seen {
            id: NodeId::from_mac(&d.mac),
            ip: Some(d.ip),
            name: d.name.clone(),
            friendly: d.user.clone(),
            fresh: d.fresh,
        })
        .collect()
}

impl App {
    pub(super) fn open_map(&mut self) {
        let demo = self
            .s
            .demo
            .then(|| MapWindow::demo(&self.s.state().devices));
        self.map = Some(demo.unwrap_or_else(|| MapWindow::open(&self.cfg)));
    }

    pub(super) fn map_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.map.take() else {
            return;
        };
        let (devices, merged) = {
            let state = self.s.state();
            let merged = map::merge(&w.site, &seen_from(&state.devices));
            (state.devices.clone(), merged)
        };
        let facts: HashMap<NodeId, Facts> = devices
            .iter()
            .map(|d| (NodeId::from_mac(&d.mac), Facts::of(d)))
            .collect();
        let lines: HashMap<NodeId, Vec<Line>> = merged
            .entries
            .iter()
            .map(|e| {
                let below = merged.children(&e.id).len();
                (
                    e.id.clone(),
                    card_lines(e, facts.get(&e.id), &self.cfg.map_card_fields, below),
                )
            })
            .collect();
        let placed = layout::layout(
            &merged,
            &layout::Options {
                root: NodeId::router(),
                show_unseen: self.cfg.map_show_unseen,
                show_unsorted: true,
            },
            |e| layout::card_size(lines.get(&e.id).map_or(1, Vec::len)),
        );

        let room = ctx.content_rect().size();
        let size = vec2(
            (room.x - 60.0).clamp(560.0, 1180.0),
            (room.y - 60.0).clamp(380.0, 780.0),
        );
        let frame = egui::Frame::window(&ctx.global_style())
            .fill(pal::solid())
            .inner_margin(egui::Margin::same(14));
        let mut done = false;
        let mut fields = self.cfg.map_card_fields.clone();
        egui::Window::new(map::NAME)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .frame(frame)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .fixed_size(size)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    heading_beta(ui, map::NAME, SUBHEAD);
                    muted(ui, &w.site.name);
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        done = close_button(ui);
                        if ui.button("Fit").clicked() {
                            w.fit = true;
                        }
                    });
                });
                ui.horizontal_wrapped(|ui| {
                    muted(ui, "Card shows");
                    for (key, label) in map::CARD_FIELDS {
                        let mut on = fields.iter().any(|f| f == key);
                        if ui.selectable_label(on, label).clicked() {
                            on = !on;
                            fields.retain(|f| f != key);
                            if on {
                                fields.push(key.to_owned());
                            }
                        }
                    }
                });
                if !w.notice.is_empty() {
                    ui.colored_label(pal::red(), &w.notice);
                }
                ui.add_space(6.0);
                ui.horizontal_top(|ui| {
                    tray(ui, &merged, &mut w);
                    canvas(ui, &placed, &merged, &lines, &mut w);
                });
                ui.add_space(4.0);
                muted(
                    ui,
                    "Preview: this shows the map. Moving devices onto switches comes next.",
                );
            });
        if fields != self.cfg.map_card_fields {
            self.cfg.map_card_fields = fields;
            self.push();
        }
        if !done {
            self.map = Some(w);
        }
    }
}

/// The devices with no place yet.
fn tray(ui: &mut Ui, merged: &Merged, w: &mut MapWindow) {
    let loose = merged.unsorted();
    ui.allocate_ui_with_layout(
        vec2(TRAY_WIDTH, ui.available_height()),
        egui::Layout::top_down(Align::Min),
        |ui| {
            ui.set_width(TRAY_WIDTH);
            heading(ui, &format!("Uncategorised {}", loose.len()), -1.0);
            ui.add_space(4.0);
            egui::ScrollArea::vertical().show(ui, |ui| {
                for e in loose {
                    let fill = if e.fresh {
                        pal::amber().gamma_multiply(0.18)
                    } else {
                        pal::card()
                    };
                    let inner = egui::Frame::new()
                        .fill(fill)
                        .stroke(Stroke::new(1.0, pal::line()))
                        .corner_radius(R_WIDGET)
                        .inner_margin(egui::Margin::symmetric(8, 5))
                        .show(ui, |ui| {
                            ui.set_width(TRAY_WIDTH - 24.0);
                            let name = RichText::new(&e.name).font(bold(-1.0));
                            ui.add(egui::Label::new(name).truncate());
                            let ip = e.ip.map(net::ip_str).unwrap_or_default();
                            muted(ui, &ip);
                        });
                    if inner.response.interact(Sense::click()).clicked() {
                        w.selected = Some(e.id.clone());
                    }
                    ui.add_space(4.0);
                }
            });
        },
    );
}

fn canvas(
    ui: &mut Ui,
    placed: &Layout,
    merged: &Merged,
    lines: &HashMap<NodeId, Vec<Line>>,
    w: &mut MapWindow,
) {
    let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, R_CARD, pal::panel());
    p.rect_stroke(
        rect,
        R_CARD,
        Stroke::new(1.0, pal::line()),
        StrokeKind::Inside,
    );

    if w.fit && !placed.cards.is_empty() {
        let b = placed.bounds;
        let (bw, bh) = (
            b[2] - b[0] + FIT_MARGIN * 2.0,
            b[3] - b[1] + FIT_MARGIN * 2.0,
        );
        w.zoom = (rect.width() / bw)
            .min(rect.height() / bh)
            .clamp(*ZOOM.start(), 1.2);
        w.pan = -vec2((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0) * w.zoom;
        w.fit = false;
    }
    if resp.dragged() {
        w.pan += resp.drag_delta();
    }
    if let Some(at) = resp.hover_pos().filter(|_| resp.hovered()) {
        let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
        let factor = (scroll * 0.0025).exp() * pinch;
        if (factor - 1.0).abs() > f32::EPSILON {
            let before = (at - (rect.center() + w.pan)) / w.zoom;
            w.zoom = (w.zoom * factor).clamp(*ZOOM.start(), *ZOOM.end());
            w.pan = at - before * w.zoom - rect.center();
        }
    }
    let origin = rect.center() + w.pan;
    let at = |pos: [f32; 2]| origin + vec2(pos[0], pos[1]) * w.zoom;
    let z = w.zoom;
    let place: HashMap<&NodeId, &layout::Placed> =
        placed.cards.iter().map(|c| (&c.id, c)).collect();
    let entries: HashMap<&NodeId, &Entry> = merged.entries.iter().map(|e| (&e.id, e)).collect();

    for l in &placed.links {
        let (Some(a), Some(b)) = (place.get(&l.from), place.get(&l.to)) else {
            continue;
        };
        let pts = [at(a.pos), at(b.pos)];
        let mobile = entries.get(&l.to).is_some_and(|e| e.mobile);
        let stroke = Stroke::new(1.0, if l.faint { pal::line() } else { pal::faint() });
        if mobile || l.faint {
            p.extend(egui::Shape::dashed_line(
                &pts,
                stroke,
                4.0 * z.max(0.5),
                4.0 * z.max(0.5),
            ));
        } else {
            p.line_segment(pts, stroke);
        }
    }
    let mut clicked = None;
    for c in &placed.cards {
        let Some(e) = entries.get(&c.id) else {
            continue;
        };
        let r = Rect::from_center_size(at(c.pos), vec2(c.size[0], c.size[1]) * z);
        if !r.intersects(rect) {
            continue;
        }
        if resp.clicked() && resp.interact_pointer_pos().is_some_and(|q| r.contains(q)) {
            clicked = Some(c.id.clone());
        }
        paint_card(
            &p,
            r,
            z,
            e,
            c,
            lines.get(&c.id),
            w.selected.as_ref() == Some(&c.id),
        );
    }
    if resp.clicked() {
        w.selected = clicked;
    }
}

fn paint_card(
    p: &Painter,
    r: Rect,
    z: f32,
    e: &Entry,
    c: &layout::Placed,
    lines: Option<&Vec<Line>>,
    selected: bool,
) {
    let hub = e.kind != Kind::Device;
    let fill = match (hub, e.fresh) {
        (true, _) => pal::accent_soft(),
        (_, true) => pal::amber().gamma_multiply(0.18),
        _ => pal::card(),
    };
    let edge = if selected {
        Stroke::new(2.0, pal::accent())
    } else if hub {
        Stroke::new(1.0, pal::accent_edge())
    } else {
        Stroke::new(1.0, pal::line())
    };
    // Solid underneath, so a link behind a tinted card does not show through.
    p.rect_filled(r, 7.0 * z, pal::panel());
    p.rect_filled(r, 7.0 * z, fill);
    let loose = c.unsorted || e.mobile;
    if loose && !selected {
        let o = [
            r.left_top(),
            r.right_top(),
            r.right_bottom(),
            r.left_bottom(),
            r.left_top(),
        ];
        p.extend(egui::Shape::dashed_line(&o, edge, 4.0 * z, 3.0 * z));
    } else {
        p.rect_stroke(r, 7.0 * z, edge, StrokeKind::Inside);
    }
    if z < LABELS {
        return;
    }
    let ink = |c: Color32| if e.seen { c } else { c.gamma_multiply(0.5) };
    let clip = p.with_clip_rect(r.shrink(1.0));
    let shown = lines.map_or(&[][..], Vec::as_slice);
    let count = if z < SMALL { 1 } else { shown.len() };
    for (i, l) in shown.iter().take(count).enumerate() {
        let (font, colour) = match l.tone {
            Tone::Title => (bold(-1.0), ink(pal::text())),
            Tone::StandIn => (body(-1.0), pal::faint()),
            Tone::Normal => (body(-2.0), ink(pal::muted())),
            Tone::Mono => (FontId::monospace(pal::size() - 3.0), ink(pal::muted())),
            Tone::Faint => (body(-2.0), pal::faint()),
        };
        let font = FontId::new(font.size * z, font.family);
        let y = r.top() + (6.0 + 13.0 * i as f32 + 6.5) * z;
        clip.text(
            pos2(r.left() + 8.0 * z, y),
            Align2::LEFT_CENTER,
            &l.text,
            font,
            colour,
        );
    }
    if c.hidden > 0 {
        let at = pos2(r.right() - 6.0 * z, r.bottom());
        pill(
            p,
            at - vec2(pill_size(p, "+9999").x, 0.0),
            &format!("+{}", c.hidden),
            pal::on_accent(),
            pal::accent(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::Site;

    fn fields(keys: &[&str]) -> Vec<String> {
        keys.iter().map(|k| (*k).to_owned()).collect()
    }

    fn entry(site: &Site, found: Seen) -> Entry {
        map::merge(site, &[found])
            .entries
            .into_iter()
            .find(|e| e.kind == Kind::Device)
            .unwrap()
    }

    fn seen(name: &str, friendly: &str) -> Seen {
        Seen {
            id: NodeId::mac("02:00:00:00:00:01").unwrap(),
            ip: net::parse_ip("192.168.1.20"),
            name: name.into(),
            friendly: friendly.into(),
            fresh: true,
        }
    }

    fn texts(lines: &[Line]) -> Vec<&str> {
        lines.iter().map(|l| l.text.as_str()).collect()
    }

    #[test]
    fn a_device_card_has_name_ip_and_mac_by_default() {
        let e = entry(&Site::default(), seen("tab-9f3a", ""));
        let lines = card_lines(&e, None, &map::card_fields_usual(), 0);
        assert_eq!(
            texts(&lines),
            [
                "tab-9f3a",
                "192.168.1.20",
                "02-00-00-00-00-01".to_uppercase().as_str()
            ]
        );
        assert_eq!(lines[0].tone, Tone::Title);
        assert_eq!(lines[2].tone, Tone::Mono);
    }

    #[test]
    fn your_text_is_the_first_row_and_the_hostname_can_be_shown_beside_it() {
        let e = entry(&Site::default(), seen("tab-9f3a", "Kids' tablet"));
        let lines = card_lines(&e, None, &fields(&["host"]), 0);
        assert_eq!(texts(&lines), ["Kids' tablet", "host: tab-9f3a"]);
        let lines = card_lines(&e, None, &fields(&[]), 0);
        assert_eq!(texts(&lines), ["Kids' tablet"]);
    }

    #[test]
    fn a_device_without_a_name_shows_a_stand_in_that_looks_like_one() {
        let e = entry(&Site::default(), seen("", ""));
        let lines = card_lines(&e, None, &fields(&["ip"]), 0);
        assert_eq!(texts(&lines), ["Unnamed device", "192.168.1.20"]);
        assert_eq!(lines[0].tone, Tone::StandIn);
    }

    #[test]
    fn what_is_switched_on_is_shown_and_missing_facts_leave_no_gap() {
        let e = entry(&Site::default(), seen("tv", ""));
        let facts = Facts {
            vendor: "Screenco".into(),
            ping: "6 ms".into(),
            seen: "now".into(),
            ..Facts::default()
        };
        let all = fields(&["vendor", "ping", "seen", "vlan", "port"]);
        let lines = card_lines(&e, Some(&facts), &all, 0);
        assert_eq!(
            texts(&lines),
            ["tv", "Screenco", "6 ms", "seen now", "VLAN not stated"]
        );
        assert_eq!(lines[4].tone, Tone::Faint);
        let none = card_lines(&e, None, &all, 0);
        assert_eq!(texts(&none), ["tv", "VLAN not stated"]);
    }

    #[test]
    fn a_switch_without_an_address_says_so_and_a_managed_one_shows_it() {
        use map::Edit;
        let mut site = Site::default();
        let make = |site: &mut Site, name: &str| {
            let edit = Edit::AddHub {
                name: name.into(),
                kind: Kind::Switch,
                parent: Some(NodeId::router()),
            };
            site.apply(edit).unwrap().unwrap()
        };
        let plain = make(&mut site, "Desk");
        let smart = make(&mut site, "Rack");
        site.apply(Edit::SetAddress {
            id: smart.clone(),
            address: Some("192.168.1.2".into()),
        })
        .unwrap();
        let merged = map::merge(&site, &[]);
        let get = |id: &NodeId| merged.entries.iter().find(|e| e.id == *id).unwrap();
        let f = fields(&["ip", "mac"]);
        assert_eq!(
            texts(&card_lines(get(&plain), None, &f, 3)),
            ["Desk", "no IP \u{b7} unmanaged", "3 devices"]
        );
        assert_eq!(
            texts(&card_lines(get(&smart), None, &f, 1)),
            ["Rack", "192.168.1.2", "1 device"]
        );
        assert_eq!(
            texts(&card_lines(get(&plain), None, &fields(&[]), 0)),
            ["Desk", "0 devices"]
        );
    }

    #[test]
    fn the_card_fields_setting_keeps_known_names_once_in_order() {
        let mut c = Config {
            map_card_fields: fields(&["port", "nonsense", "ip", "ip", "vlan"]),
            ..Config::default()
        };
        map::tidy_settings(&mut c);
        assert_eq!(c.map_card_fields, ["ip", "vlan", "port"]);
        assert_eq!(Config::default().map_card_fields, ["ip", "mac"]);
    }
}
