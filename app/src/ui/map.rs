//! The Map Builder window: the network drawn as cards, from `map` and its layout.

use super::widgets::*;
use super::*;
use crate::engine;
use crate::map::layout::LINE_H;
use crate::map::layout::{self, Layout};
use crate::map::live::{Pinger, State};
use crate::map::site::{self, Choice, Network};
use crate::map::{
    self, Edit, Editor, Entry, Kind, Loaded, Merged, NodeId, Seen, Site, SiteFile, Vlan,
};
use crate::net::Mac;
use crate::tags::Tag;
use std::collections::{HashMap, HashSet};

/// Room kept around everything when the map is fitted to the window.
const FIT_MARGIN: f32 = 40.0;
const ZOOM: std::ops::RangeInclusive<f32> = 0.2..=2.0;
/// Below this zoom a card's own text is too small to read: it becomes one large label.
const READABLE: f32 = 0.75;
const HINT: &str = "Drag a device onto a switch to sort it, or drag a card to move it.";
const TRAY_WIDTH: f32 = 190.0;

pub struct MapWindow {
    editor: Editor,
    /// Where the map is saved; none until the first edit of a new map, and none in the demo.
    file: Option<SiteFile>,
    /// The network the map was opened for; it is saved as this map's on the next edit.
    network: Option<Network>,
    /// The file name of the saved map shown.
    stem: Option<String>,
    /// Picked by hand and not this network's: saving it must not tie it to this network.
    elsewhere: bool,
    /// The saved maps, for the menu: file name and name.
    maps: Vec<(String, String)>,
    /// A saved map that may be this network's: its file name and its name, waiting for a yes.
    question: Option<(String, String)>,
    /// Why the map shown is not the saved one, or what went wrong last.
    notice: String,
    pan: Vec2,
    zoom: f32,
    /// Fit to the window with the next frame.
    fit: bool,
    selected: Option<NodeId>,
    /// What is typed in the search box over the list of devices.
    search: String,
    /// A device whose own information card was asked for (double click).
    details: Option<NodeId>,
    /// Drawn from the top down instead of in rings.
    view: layout::Mode,
    /// The list of ignored devices at the bottom is open.
    ignored_open: bool,
    /// The card that was right-clicked, for its menu.
    menu: Option<NodeId>,
    /// Devices of the list picked together (Ctrl+click, or all that are shown).
    multi: Vec<NodeId>,
    /// A reset that waits for a yes.
    confirm: Option<map::Reset>,
    /// Only this switch and what hangs below it are drawn.
    focus: Option<NodeId>,
    /// Cards carry the colour of their VLAN (the setting, read each frame).
    colour_vlans: bool,
    /// The user's tags, for the colours of the chips (read each frame).
    tags: Vec<Tag>,
    /// The icons the user chose, by MAC address.
    icons: std::collections::BTreeMap<String, String>,
    /// The icon the list shows for each device the scan found.
    guessed: HashMap<NodeId, char>,
    /// The live ping; off every time the window is opened, and off again when it closes.
    live: Option<Pinger>,
    ask: Option<Ask>,
    /// A card on the canvas that is being dragged.
    grab: Option<Grab>,
    /// A device of the list that is being dragged.
    tray_drag: Option<NodeId>,
    /// Where a device of the list was let go, to be put on what is there.
    drop: Option<(NodeId, Pos2)>,
}

struct Grab {
    id: NodeId,
    /// Where its middle is now, in map coordinates.
    at: [f32; 2],
}

enum AskKind {
    NewHub(Kind),
    NameMap,
    Rename(NodeId),
    Address(NodeId),
    /// "10 Guests": the number and the name.
    NewVlan,
    /// The name of a VLAN; it can also be deleted here.
    EditVlan(u16),
}

/// A line of text asked for under the toolbar.
struct Ask {
    kind: AskKind,
    text: String,
    focus: bool,
}

/// What the user did in this frame; applied after drawing.
enum Act {
    Edit(Edit),
    /// The "Friendly name" of a found device: one name everywhere.
    UserText(NodeId, String),
    Undo,
    Redo,
    Reset(map::Reset),
    /// A found device is really a switch or an access point: it becomes one, with its address.
    MakeHub {
        name: String,
        ip: Option<u32>,
        kind: Kind,
        parent: NodeId,
        /// The device it replaces, and what to keep of it.
        from: NodeId,
        pos: Option<[f32; 2]>,
        vlan: Option<u16>,
    },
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
    /// The names of the device's tags, with commas between.
    Tags,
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

/// A last line on the card of every tagged device. A switch or access point made from a
/// found device no longer has its MAC address in its name, so it is known by its address.
fn add_tag_lines(
    lines: &mut HashMap<NodeId, Vec<Line>>,
    entries: &[Entry],
    devices: &[Device],
    tags: &[Tag],
) {
    for e in entries {
        let device = devices
            .iter()
            .find(|d| NodeId::from_mac(&d.mac) == e.id)
            .or_else(|| {
                let hub = e.kind != Kind::Device;
                devices.iter().find(|d| hub && e.ip == Some(d.ip))
            });
        let names = device.map_or_else(Vec::new, |d| crate::tags::names_of(tags, &d.mac));
        if let Some(card) = lines.get_mut(&e.id).filter(|_| !names.is_empty()) {
            card.push(line(names.join(", "), Tone::Tags));
        }
    }
}

/// The names on a line of tags.
fn tag_names(l: &Line) -> Vec<String> {
    l.text.split(", ").map(str::to_owned).collect()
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
        if e.kind == Kind::Router && on("mac") {
            lines.extend(facts.map(|f| line(f.mac.clone(), Tone::Mono)));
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
    /// The map of this network. Without a known network, the one that was open last.
    /// Also gives the file name of the map that was opened, if it is a saved one.
    fn open(
        cfg: &Config,
        network: Option<&Network>,
        confirmed: Option<&(Network, String)>,
        new_name: String,
    ) -> (Self, Option<String>) {
        let mut sites = map::sites();
        sites.sort_by_key(|(stem, _)| *stem != cfg.map_last_site);
        let damaged = SiteFile::named(&cfg.map_last_site)
            .is_some_and(|f| matches!(f.load(), Loaded::Damaged));
        let notice = if damaged {
            "A saved map could not be read. A copy was kept beside it.".to_owned()
        } else {
            String::new()
        };
        let choice = match network {
            Some(n) => match site::choose(&sites, n) {
                // Said yes before: don't ask again until the app is closed.
                Choice::Ask(stem) if confirmed.is_some_and(|(c, s)| c == n && *s == stem) => {
                    Choice::Known(stem)
                }
                choice => choice,
            },
            None => sites
                .first()
                .map_or(Choice::New, |(stem, _)| Choice::Known(stem.clone())),
        };
        if let Choice::Known(stem) = &choice
            && let Some(file) = SiteFile::named(stem)
            && let Loaded::Site(site) = file.load()
        {
            let mut w = Self::with(site, Some(file), notice);
            w.network = network.cloned();
            w.stem = Some(stem.clone());
            w.maps = names(&sites);
            return (w, Some(stem.clone()));
        }
        let fresh = Site {
            name: new_name,
            ..Site::default()
        };
        let mut w = Self::with(fresh, None, notice);
        w.network = network.cloned();
        w.maps = names(&sites);
        if let Choice::Ask(stem) = choice {
            w.question = sites
                .into_iter()
                .find(|(s, _)| *s == stem)
                .map(|(s, site)| (s, site.name));
        }
        (w, None)
    }

    fn with(site: Site, file: Option<SiteFile>, notice: String) -> Self {
        Self {
            editor: Editor::new(site),
            file,
            network: None,
            stem: None,
            elsewhere: false,
            maps: Vec::new(),
            question: None,
            notice,
            pan: Vec2::ZERO,
            zoom: 1.0,
            fit: true,
            selected: None,
            search: String::new(),
            details: None,
            view: layout::Mode::Radial,
            ignored_open: false,
            menu: None,
            multi: Vec::new(),
            confirm: None,
            focus: None,
            colour_vlans: true,
            tags: Vec::new(),
            icons: Default::default(),
            guessed: HashMap::new(),
            live: None,
            ask: None,
            grab: None,
            tray_drag: None,
            drop: None,
        }
    }

    /// Puts away the question, the name box or the selection; false when there was none.
    fn step_back(&mut self) -> bool {
        let picked = self.selected.take().is_some() || !self.multi.is_empty();
        self.multi.clear();
        self.confirm.take().is_some() | self.ask.take().is_some() || picked
    }

    /// What Delete does: the picked cards that hang from something go to Uncategorised.
    fn unplace_picked(&self, merged: &Merged) -> Vec<Act> {
        let picked = if self.multi.len() > 1 {
            self.multi.as_slice()
        } else {
            self.selected.as_slice()
        };
        merged
            .entries
            .iter()
            .filter(|e| e.parent.is_some() && picked.contains(&e.id))
            .map(|e| Act::Edit(place_edit(e, None)))
            .collect()
    }

    /// A made-up map for the pictures: two switches with some of the devices.
    fn demo(devices: &[Device]) -> Self {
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
        for (i, d) in devices
            .iter()
            .filter(|d| d.active && !d.is_router)
            .take(6)
            .enumerate()
        {
            if let Some(hub) = &hubs[i % 2] {
                let edit = Edit::Place {
                    id: NodeId::from_mac(&d.mac),
                    parent: Some(hub.clone()),
                    label: None,
                };
                let _ = site.apply(edit);
            }
        }
        Self::with(site, None, String::new())
    }
}

fn names(sites: &[(String, Site)]) -> Vec<(String, String)> {
    let mut list: Vec<(String, String)> = sites
        .iter()
        .map(|(stem, site)| (stem.clone(), site.name.clone()))
        .collect();
    list.sort_by_key(|(_, name)| name.to_lowercase());
    list
}

/// The node an edit is about, when it changes one that may not be on the map yet.
fn edit_target(edit: &Edit) -> Option<&NodeId> {
    match edit {
        Edit::Rename { id, .. }
        | Edit::SetAddress { id, .. }
        | Edit::SetVlan { id, .. }
        | Edit::SetMobile { id, .. }
        | Edit::SetCollapsed { id, .. }
        | Edit::SetTags { id, .. }
        | Edit::SetLink { id, .. }
        | Edit::SetPos { id, .. } => Some(id),
        _ => None,
    }
}

/// Puts a node under another (or under nothing), remembering the name it has now.
fn place_edit(e: &Entry, parent: Option<NodeId>) -> Edit {
    Edit::Place {
        id: e.id.clone(),
        parent,
        label: (e.kind == Kind::Device && !e.placeholder).then(|| e.name.clone()),
    }
}

/// What each found device seems to be, by the same guess as the list and the device window.
fn guessed_icons(devices: &[Device]) -> HashMap<NodeId, char> {
    devices
        .iter()
        .map(|d| (NodeId::from_mac(&d.mac), device_icon(d)))
        .collect()
}

/// The icon of a card: the one the user chose, else what a found device seems to be. None
/// leaves the drawing for its kind.
fn card_glyph(
    e: &Entry,
    icons: &std::collections::BTreeMap<String, String>,
    guessed: &HashMap<NodeId, char>,
) -> Option<char> {
    e.id.mac_text()
        .and_then(crate::net::parse_mac)
        .and_then(|m| crate::icons::chosen(icons, &m))
        .map(|c| c.glyph)
        .or_else(|| {
            guessed
                .get(&e.id)
                .copied()
                .filter(|_| e.kind == Kind::Device)
        })
}

/// `router` is the current router's address: one remembered from another network is only a device here.
fn seen_from(devices: &[Device], router: Option<Mac>) -> Vec<Seen> {
    devices
        .iter()
        .map(|d| Seen {
            id: NodeId::from_mac(&d.mac),
            ip: Some(d.ip),
            name: d.name.clone(),
            friendly: d.user.clone(),
            fresh: d.fresh,
            online: d.active,
            router: d.is_router && router.is_none_or(|m| m == d.mac),
        })
        .collect()
}

impl App {
    /// For pictures: the map from the top down.
    pub(super) fn map_hierarchy(&mut self) {
        if let Some(w) = &mut self.map {
            w.view = layout::Mode::Tree;
        }
    }

    /// For pictures: the map with a switch picked.
    pub(super) fn map_select(&mut self) {
        if let Some(w) = &mut self.map {
            let hub = w.editor.site.nodes.iter().find(|n| n.kind.is_hub());
            w.selected = hub.map(|n| n.id.clone());
        }
    }

    /// Esc on the map: what lies on top goes first, the map itself last. False without a map.
    pub(super) fn leave_map(&mut self) -> bool {
        let Some(w) = &mut self.map else {
            return false;
        };
        if self.properties.take().is_some() {
            self.s.save(); // text that is still being typed
        } else if !w.step_back() {
            self.map = None;
        }
        true
    }

    pub(super) fn map_open(&self) -> bool {
        self.map.is_some()
    }

    pub(super) fn open_map(&mut self) {
        let mut w = if self.s.demo {
            MapWindow::demo(&self.s.state().devices)
        } else {
            self.site_window()
        };
        w.view = match self.cfg.map_view.as_str() {
            "down" => layout::Mode::Tree,
            "across" => layout::Mode::Across,
            _ => layout::Mode::Radial,
        };
        self.map = Some(w);
    }

    /// The map that is open reads the saved maps again, after they changed outside it.
    pub(super) fn reload_map(&mut self) {
        if let Some(view) = self.map.as_ref().map(|w| w.view) {
            let mut w = self.site_window();
            w.view = view;
            self.map = Some(w);
        }
    }

    /// A window on the map of the network the PC is on now.
    fn site_window(&mut self) -> MapWindow {
        let network = self.s.state().network.clone();
        // The name the rest of the app shows for this network.
        let mut new_name = self.s.state().site_name.clone();
        if new_name.is_empty() {
            new_name = "New map".to_owned();
        }
        let (w, stem) = MapWindow::open(
            &self.cfg,
            network.as_ref(),
            self.confirmed_site.as_ref(),
            new_name,
        );
        if let Some(stem) = stem
            && self.cfg.map_last_site != stem
        {
            self.cfg.map_last_site = stem;
            self.push();
        }
        w
    }

    /// Shows another saved map in place of the one that is open.
    fn switch_map(&mut self, w: &mut MapWindow, stem: &str) {
        let Some(file) = SiteFile::named(stem) else {
            return;
        };
        let Loaded::Site(site) = file.load() else {
            w.notice = "That map could not be read.".to_owned();
            return;
        };
        let network = w.network.clone();
        let own = network
            .as_ref()
            .is_some_and(|n| site::choose(&map::sites(), n) == Choice::Known(stem.to_owned()));
        let (view, maps) = (w.view, std::mem::take(&mut w.maps));
        *w = MapWindow::with(site, Some(file), String::new());
        (w.view, w.maps, w.network) = (view, maps, network);
        w.stem = Some(stem.to_owned());
        w.elsewhere = !own;
    }

    /// Makes the map on screen the one of the network the PC is on.
    fn use_for_network(&mut self, w: &mut MapWindow) {
        let (Some(stem), true) = (w.stem.clone(), w.network.is_some()) else {
            return;
        };
        let saved = engine::join_network(&self.s, &stem);
        self.switch_map(w, &stem);
        if !saved {
            w.notice = "The map could not be saved.".to_owned();
        } else {
            self.cfg.map_last_site = stem;
            self.push();
        }
    }

    /// The person says the saved map in question is this network's.
    fn confirm_site(&mut self, w: &mut MapWindow) {
        let Some((stem, _)) = w.question.take() else {
            return;
        };
        let Some(network) = w.network.clone() else {
            return;
        };
        self.confirmed_site = Some((network, stem));
        let view = w.view;
        *w = self.site_window();
        w.view = view;
        self.save_map(w);
    }

    /// Writes the map after an edit. The first edit of a new map gives it its file.
    fn save_map(&mut self, w: &mut MapWindow) {
        if self.s.demo {
            return;
        }
        if w.file.is_none() {
            let taken: Vec<String> = map::sites().into_iter().map(|(s, _)| s).collect();
            let stem = map::unique_stem(&map::file_stem(&w.editor.site.name), &taken);
            w.file = SiteFile::named(&stem);
            w.stem = Some(stem.clone());
            self.cfg.map_last_site = stem;
            self.push();
        }
        // An edit on a new map while the question is open answers it with no.
        w.question = None;
        let mut site = w.editor.site.clone();
        if let Some(network) = w.network.as_ref().filter(|_| !w.elsewhere) {
            site::claim(&mut site, network);
        }
        if let Some(file) = &w.file
            && file.save(&site).is_err()
        {
            w.notice = "The map could not be saved.".to_owned();
        }
        w.maps = names(&map::sites());
        engine::refresh_site(&self.s);
    }

    /// Changes the "Friendly name" of a found device.
    fn set_user_text(&self, id: &NodeId, text: &str) {
        let mut state = self.s.state();
        if let Some(d) = state
            .devices
            .iter_mut()
            .find(|d| NodeId::from_mac(&d.mac) == *id)
        {
            d.user = text.trim().to_owned();
        }
        drop(state);
        self.s.changed();
        self.s.save();
    }

    fn apply_acts(&mut self, w: &mut MapWindow, acts: Vec<Act>) {
        let mut changed = false;
        for act in acts {
            let result = match act {
                Act::Undo => {
                    Ok(w.editor.undo().then_some(None).flatten()).inspect(|_| changed = true)
                }
                Act::Redo => {
                    Ok(w.editor.redo().then_some(None).flatten()).inspect(|_| changed = true)
                }
                Act::Reset(level) => {
                    // The file as it was stays, in one place the next reset replaces.
                    if level != map::Reset::Layout
                        && let Some(file) = &w.file
                    {
                        file.keep_before_reset();
                    }
                    w.selected = None;
                    w.focus = None;
                    w.fit = true;
                    w.editor
                        .apply(Edit::Reset(level))
                        .inspect(|_| changed = true)
                }
                Act::MakeHub {
                    name,
                    ip,
                    kind,
                    parent,
                    from,
                    pos,
                    vlan,
                } => {
                    changed = true;
                    let made = w.editor.apply(Edit::AddHub {
                        name,
                        kind,
                        parent: Some(parent),
                    });
                    if let Ok(Some(id)) = &made {
                        if let Some(ip) = ip {
                            let address = Some(net::ip_str(ip));
                            let _ = w.editor.apply(Edit::SetAddress {
                                id: id.clone(),
                                address,
                            });
                        }
                        let id = id.clone();
                        if pos.is_some() {
                            let _ = w.editor.apply(Edit::SetPos {
                                id: id.clone(),
                                pos,
                            });
                        }
                        if vlan.is_some() {
                            let _ = w.editor.apply(Edit::SetVlan { id, vlan });
                        }
                        // The device is the new card now: it leaves its old place.
                        let _ = w.editor.apply(Edit::Place {
                            id: from,
                            parent: None,
                            label: None,
                        });
                    }
                    made
                }
                Act::UserText(id, text) => {
                    self.set_user_text(&id, &text);
                    Ok(None)
                }
                Act::Edit(edit) => {
                    // A found device is only on the map once it has a place; give it one first.
                    if let Some(id) = edit_target(&edit)
                        && id.mac_text().is_some()
                        && w.editor.site.node(id).is_none()
                    {
                        // Entered under the router, then let go: the file has it, with no place.
                        for parent in [Some(NodeId::router()), None] {
                            let _ = w.editor.apply(Edit::Place {
                                id: id.clone(),
                                parent,
                                label: None,
                            });
                        }
                    }
                    w.editor.apply(edit).inspect(|_| changed = true)
                }
            };
            match result {
                Ok(Some(id)) => w.selected = Some(id),
                Ok(None) => {}
                Err(e) => w.notice = e.message().to_owned(),
            }
        }
        if changed {
            self.save_map(w);
        }
    }

    /// The Map Builder as a page of its own, in the place of the list.
    pub(super) fn map_page(&mut self, ui: &mut Ui, main: Rect) {
        let ctx = ui.ctx().clone();
        let ctx = &ctx;
        let Some(mut w) = self.map.take() else {
            return;
        };
        // On another network the map changes with it, so nothing is saved into the wrong one.
        let network = self.s.state().network.clone();
        if !self.s.demo && network.is_some() && network != w.network {
            let view = w.view;
            w = self.site_window();
            w.view = view;
        }
        let router = w.network.as_ref().and_then(|n| n.router);
        let (devices, merged) = {
            let state = self.s.state();
            // Only the devices of the map's own site; the demo has no networks.
            let keys = if w.elsewhere {
                site::keys_of(&w.editor.site)
            } else {
                state.site.clone()
            };
            let devices: Vec<Device> = state
                .devices
                .iter()
                .filter(|d| keys.is_empty() || d.nets.iter().any(|n| keys.contains(n)))
                .cloned()
                .collect();
            let merged = map::merge(&w.editor.site, &seen_from(&devices, router));
            (devices, merged)
        };
        let facts: HashMap<NodeId, Facts> = devices
            .iter()
            .map(|d| (NodeId::from_mac(&d.mac), Facts::of(d)))
            .chain(
                devices
                    .iter()
                    .filter(|d| d.is_router && router.is_none_or(|m| m == d.mac))
                    .map(|d| (NodeId::router(), Facts::of(d))),
            )
            .collect();
        let mut lines: HashMap<NodeId, Vec<Line>> = merged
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
        if self.cfg.map_show_tags {
            add_tag_lines(&mut lines, &merged.entries, &devices, &self.cfg.tags);
        }
        if let Some(live) = &w.live {
            // "3/4 up" in place of "4 devices".
            for e in merged.entries.iter().filter(|e| e.kind.is_parent()) {
                let kids: Vec<State> = merged
                    .children(&e.id)
                    .iter()
                    .filter_map(|k| k.ip)
                    .map(|ip| live.state(ip))
                    .collect();
                let up = kids.iter().filter(|s| matches!(s, State::Up(_))).count();
                if let Some(line) = lines
                    .get_mut(&e.id)
                    .and_then(|l| {
                        l.iter_mut()
                            .find(|l| l.text.ends_with("device") || l.text.ends_with("devices"))
                    })
                    .filter(|_| !kids.is_empty())
                {
                    line.text = format!("{up}/{} up", kids.len());
                }
            }
        }
        // A switch that is gone cannot be the focus.

        if w.focus
            .as_ref()
            .is_some_and(|f| !merged.entries.iter().any(|e| e.id == *f))
        {
            w.focus = None;
        }
        w.colour_vlans = self.cfg.map_color_vlans;
        w.tags.clone_from(&self.cfg.tags);
        w.icons.clone_from(&self.cfg.icons);
        w.guessed = guessed_icons(&devices);
        let root = w.focus.clone().unwrap_or_else(NodeId::router);
        let placed = layout::layout(
            &merged,
            &layout::Options {
                mode: w.view,
                root: root.clone(),
                show_unseen: self.cfg.map_show_unseen,
                show_unsorted: false,
            },
            |e| layout::card_size(lines.get(&e.id).map_or(1, Vec::len)),
        );

        if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::Z)))
        {
            self.apply_acts(&mut w, vec![Act::Undo]);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::Y)))
        {
            self.apply_acts(&mut w, vec![Act::Redo]);
        }
        // Not while typing, where Delete belongs to the text, or while a question is open.
        if !ctx.egui_wants_keyboard_input()
            && w.ask.is_none()
            && w.confirm.is_none()
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Delete))
        {
            let acts = w.unplace_picked(&merged);
            self.apply_acts(&mut w, acts);
        }

        let mut done = false;
        let mut acts: Vec<Act> = Vec::new();
        let mut toggle_live = false;
        let mut same_site = false;
        let mut picked = None;
        let mut fields = self.cfg.map_card_fields.clone();
        let mut show_tags = self.cfg.map_show_tags;
        panel(ui.painter(), main);
        ui.scope_builder(egui::UiBuilder::new().max_rect(main.shrink(14.0)), |ui| {
            ui.horizontal(|ui| {
                heading_beta(ui, map::NAME, SUBHEAD);
                picked = site_menu(ui, &mut w);
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    done = close_button(ui);
                    ui.add_space(8.0);
                    if segmented(
                        ui,
                        &mut w.view,
                        &[
                            (layout::Mode::Radial, "Star-Hybrid"),
                            (layout::Mode::Tree, "Hierarchy \u{2193}"),
                            (layout::Mode::Across, "Hierarchy \u{2192}"),
                        ],
                    ) {
                        w.fit = true;
                    }
                });
            });
            ui.add_space(4.0);
            command_bar(
                ui,
                &mut w,
                &mut acts,
                &mut toggle_live,
                &mut fields,
                &mut show_tags,
            );
            same_site = site_question(ui, &mut w);
            breadcrumb(ui, &mut w, &merged);
            ui.add_space(6.0);
            let room = vec2(ui.available_width(), ui.available_height().max(120.0));
            ui.allocate_ui(room, |ui| {
                ui.horizontal_top(|ui| {
                    tray(ui, &merged, &facts, &lines, &mut w, &mut acts);
                    let over = ui.available_rect_before_wrap();
                    canvas(ui, &placed, &merged, &lines, &mut w, &mut acts);
                    floating_bar(ui, over, &mut w, &merged, &mut acts);
                });
            });
        });
        if toggle_live {
            w.live = match w.live.take() {
                Some(_) => None,
                None => {
                    let every = Duration::from_secs(u64::from(self.cfg.map_ping_secs));
                    let (s, wake) = (self.s.clone(), ctx.clone());
                    Some(Pinger::start(
                        every,
                        self.cfg.map_ping_misses,
                        move || s.state().adapter.clone(),
                        move || wake.request_repaint(),
                    ))
                }
            };
        }
        if let Some(id) = w.details.take() {
            let found = self
                .s
                .state()
                .devices
                .iter()
                .find(|d| NodeId::from_mac(&d.mac) == id || (d.is_router && id == NodeId::router()))
                .cloned();
            if let Some(d) = found {
                self.properties = Some(Properties::new(&d, &self.s, ctx));
            }
        }
        match picked {
            Some(Pick::Map(stem)) => self.switch_map(&mut w, &stem),
            Some(Pick::UseHere) => self.use_for_network(&mut w),
            None => {}
        }
        if same_site {
            self.confirm_site(&mut w);
        }
        self.apply_acts(&mut w, acts);
        if fields != self.cfg.map_card_fields || show_tags != self.cfg.map_show_tags {
            self.cfg.map_card_fields = fields;
            self.cfg.map_show_tags = show_tags;
            self.push();
        }
        let view = match w.view {
            layout::Mode::Radial => "star",
            layout::Mode::Tree => "down",
            layout::Mode::Across => "across",
        };
        if self.cfg.map_view != view && !self.s.demo {
            self.cfg.map_view = view.to_owned();
            self.push();
        }
        if !done {
            self.map = Some(w);
        }
    }
}

/// Asks whether a saved map is this network's; true for yes.
fn site_question(ui: &mut Ui, w: &mut MapWindow) -> bool {
    let Some((_, name)) = &w.question else {
        return false;
    };
    let words = format!("Is this the network of the map \u{201c}{name}\u{201d}?");
    let (mut yes, mut no) = (false, false);
    ui.horizontal(|ui| {
        ui.label(words);
        yes = button(ui, None, "Yes", Look::Primary).clicked();
        no = button(ui, None, "No, new map", Look::Secondary).clicked();
    });
    if no {
        w.question = None;
    }
    yes
}

/// Whatever the moment needs, floating over the top of the map so the map never moves for it.
fn floating_bar(
    ui: &mut Ui,
    canvas: Rect,
    w: &mut MapWindow,
    merged: &Merged,
    acts: &mut Vec<Act>,
) {
    let picked = w.selected.is_some() || w.multi.len() > 1;
    if !(picked || w.confirm.is_some() || w.ask.is_some() || !w.editor.site.vlans.is_empty()) {
        return;
    }
    egui::Area::new(ui.scope_id().with("map context"))
        .pivot(Align2::CENTER_TOP)
        .fixed_pos(pos2(canvas.center().x, canvas.top() + 10.0))
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_max_width((canvas.width() - 40.0).max(200.0));
                if w.confirm.is_some() {
                    confirm_bar(ui, w, acts);
                } else if w.ask.is_some() {
                    ask_bar(ui, w, merged, acts);
                } else if picked {
                    selection_bar(ui, w, merged, acts);
                } else {
                    vlan_row(ui, w);
                }
            });
        });
}

/// The one row of commands: adding, history and view on the left, live ping and the rest right.
fn command_bar(
    ui: &mut Ui,
    w: &mut MapWindow,
    acts: &mut Vec<Act>,
    toggle_live: &mut bool,
    fields: &mut Vec<String>,
    show_tags: &mut bool,
) {
    ui.horizontal(|ui| {
        let add = button(ui, Some(ic::NEW), "Add", Look::Primary);
        egui::Popup::menu(&add).show(|ui| add_menu(ui, w));
        ui.separator();
        if icon_button(ui, w.editor.can_undo(), ic::UNDO, "Undo (Ctrl+Z)").clicked() {
            acts.push(Act::Undo);
        }
        if icon_button(ui, w.editor.can_redo(), ic::REDO, "Redo (Ctrl+Y)").clicked() {
            acts.push(Act::Redo);
        }
        ui.separator();
        if icon_button(ui, true, ic::FIT, "Fit everything in view").clicked() {
            w.fit = true;
        }
        let arrange = "Auto arrange: lay the map out again, forgetting dragged places";
        if icon_button(ui, true, ic::ARRANGE, arrange).clicked() {
            acts.push(Act::Reset(map::Reset::Layout));
        }
        let folded = w.editor.site.nodes.iter().any(|n| n.collapsed);
        if expand_button(ui, folded, "Expand all: show every collapsed branch again").clicked() {
            acts.push(Act::Edit(Edit::ExpandAll));
        }
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            let more = icon_button(ui, true, ic::MORE, "More");
            egui::Popup::menu(&more).show(|ui| map_menu(ui, w, fields, show_tags));
            ui.add_space(8.0);
            ui.label(RichText::new("Live ping").font(body(-1.0)));
            if live_switch(ui, w.live.is_some()).clicked() {
                *toggle_live = true;
            }
        });
    });
}

/// What can be put on the map by hand.
/// What was chosen in the menu of maps.
enum Pick {
    Map(String),
    UseHere,
}

/// The name of the map; opens the list of maps.
fn site_menu(ui: &mut Ui, w: &mut MapWindow) -> Option<Pick> {
    let mut pick = None;
    let open = button(ui, Some(ic::DOWN), &w.editor.site.name, Look::Secondary);
    egui::Popup::menu(&open).show(|ui| {
        for (stem, name) in &w.maps {
            let shown = w.stem.as_ref() == Some(stem);
            if ui.selectable_label(shown, name).clicked() && !shown {
                pick = Some(Pick::Map(stem.clone()));
                ui.close();
            }
        }
        if !w.maps.is_empty() {
            ui.separator();
        }
        if ui.button("Rename this map...").clicked() {
            w.ask = Some(Ask {
                kind: AskKind::NameMap,
                text: w.editor.site.name.clone(),
                focus: true,
            });
            ui.close();
        }
        if w.elsewhere
            && w.network.is_some()
            && ui.button("Use this map for this network").clicked()
        {
            pick = Some(Pick::UseHere);
            ui.close();
        }
    });
    if w.elsewhere && w.network.is_some() {
        muted(ui, "not this network");
    }
    pick
}

fn add_menu(ui: &mut Ui, w: &mut MapWindow) {
    let mut ask = None;
    for (label, kind) in [("Switch", Kind::Switch), ("Access point", Kind::Ap)] {
        if ui.button(label).clicked() {
            ask = Some(AskKind::NewHub(kind));
        }
    }
    if ui.button("VLAN").clicked() {
        ask = Some(AskKind::NewVlan);
    }
    if let Some(kind) = ask {
        w.ask = Some(Ask {
            kind,
            text: String::new(),
            focus: true,
        });
        ui.close();
    }
}

/// The commands needed now and then.
fn map_menu(ui: &mut Ui, w: &mut MapWindow, fields: &mut Vec<String>, tags: &mut bool) {
    ui.menu_button("Card shows", |ui| {
        for (key, label) in map::CARD_FIELDS {
            let mut on = fields.iter().any(|f| f == key);
            if ui.checkbox(&mut on, label).changed() {
                fields.retain(|f| f != key);
                if on {
                    fields.push(key.to_owned());
                }
            }
        }
        ui.checkbox(tags, "Tags");
    });
    ui.separator();
    if ui.button("Unsort all devices...").clicked() {
        w.confirm = Some(map::Reset::Unsort);
        ui.close();
    }
    if ui.button("Start the map again...").clicked() {
        w.confirm = Some(map::Reset::All);
        ui.close();
    }
}

/// The switch for the live ping: a pill that slides.
fn live_switch(ui: &mut Ui, on: bool) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(40.0, 22.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, "Live ping"));
    let t = ui.ctx().animate_bool(resp.id, on);
    let track = pal::mix(pal::switch_off(), pal::green(), t);
    let p = ui.painter();
    p.rect_filled(r, 11.0, track);
    let x = r.left() + 11.0 + t * (r.width() - 22.0);
    p.circle_filled(pos2(x, r.center().y), 8.0, Color32::WHITE);
    if resp.has_focus() {
        p.rect_stroke(
            r.expand(2.0),
            13.0,
            Stroke::new(2.0, pal::accent()),
            StrokeKind::Outside,
        );
    }
    resp.on_hover_text(if on {
        "Asking the devices on the screen now; click to stop"
    } else {
        "Ask the devices on the screen again and again"
    })
}

/// Where the focus is, from the whole network down; each step can be clicked to go back up.
fn breadcrumb(ui: &mut Ui, w: &mut MapWindow, merged: &Merged) {
    let Some(focus) = w.focus.clone() else { return };
    let mut path = Vec::new();
    let mut at = Some(focus);
    // A loop in the file is cut by the length.
    while let Some(id) = at.take().filter(|_| path.len() < 64) {
        let Some(e) = merged.entries.iter().find(|e| e.id == id) else {
            break;
        };
        at = e.parent.clone();
        path.push(e);
    }
    path.reverse();
    ui.horizontal_wrapped(|ui| {
        if ui.link("Whole network").clicked() {
            w.focus = None;
            w.fit = true;
        }
        for (i, e) in path
            .iter()
            .enumerate()
            .filter(|(_, e)| e.kind != Kind::Router)
        {
            muted(ui, "\u{203a}");
            if i + 1 == path.len() {
                ui.label(RichText::new(&e.name).font(bold(-1.0)));
            } else if ui.link(&e.name).clicked() {
                w.focus = Some(e.id.clone());
                w.fit = true;
            }
        }
    });
}

/// A reset that is only done after a yes. It can be undone, and the file is kept as it was.
fn confirm_bar(ui: &mut Ui, w: &mut MapWindow, acts: &mut Vec<Act>) {
    let Some(level) = w.confirm else { return };
    let (words, yes) = match level {
        map::Reset::Unsort => (
            "Every device goes back to Uncategorised. Switches and VLANs stay.",
            "Unsort",
        ),
        _ => (
            "The whole map is emptied, switches and VLANs too.",
            "Start again",
        ),
    };
    ui.horizontal(|ui| {
        ui.colored_label(pal::red(), words);
        if button(ui, None, yes, Look::Primary).clicked() {
            acts.push(Act::Reset(level));
            w.confirm = None;
        }
        if button(ui, None, "Cancel", Look::Secondary).clicked() {
            w.confirm = None;
        }
    });
}

/// The name, address or text being typed.
fn ask_bar(ui: &mut Ui, w: &mut MapWindow, merged: &Merged, acts: &mut Vec<Act>) {
    let Some(ask) = &mut w.ask else { return };
    let (label, hint) = match &ask.kind {
        AskKind::NewHub(Kind::Ap) => ("Name of the access point", "such as Lounge"),
        AskKind::NewHub(_) => ("Name of the switch", "such as Office"),
        AskKind::NameMap => ("Name of the map", "such as Home"),
        AskKind::Rename(_) => ("New name", "a name or note"),
        AskKind::Address(_) => (
            "Address of the switch",
            "such as 192.168.1.2; empty for none",
        ),
        AskKind::NewVlan => ("New VLAN", "number and name, such as 10 Guests"),
        AskKind::EditVlan(_) => ("Name of the VLAN", "such as Guests"),
    };
    let (mut ok, mut cancel, mut delete) = (false, false, false);
    let editing = match ask.kind {
        AskKind::EditVlan(id) => Some(id),
        _ => None,
    };
    ui.horizontal(|ui| {
        muted(ui, label);
        let field = ui.add(
            TextEdit::singleline(&mut ask.text)
                .desired_width(240.0)
                .hint_text(hint),
        );
        if ask.focus {
            field.request_focus();
            ask.focus = false;
        }
        ok = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        ok |= button(ui, None, "OK", Look::Primary).clicked();
        if editing.is_some() {
            delete = ui.button("Delete VLAN").clicked();
        }
        cancel = button(ui, None, "Cancel", Look::Secondary).clicked()
            || ui.input(|i| i.key_pressed(Key::Escape));
    });
    if !(ok || cancel || delete) {
        return;
    }
    let Some(ask) = w.ask.take() else { return };
    if cancel {
        return;
    }
    if let (true, Some(id)) = (delete, editing) {
        acts.push(Act::Edit(Edit::DeleteVlan { id }));
        return;
    }
    let text = ask.text.trim().to_owned();
    match ask.kind {
        AskKind::NewHub(kind) => {
            // Under the selected switch, else under the router.
            let parent = w
                .selected
                .clone()
                .filter(|id| {
                    merged
                        .entries
                        .iter()
                        .any(|e| e.id == *id && e.kind.is_parent())
                })
                .unwrap_or_else(NodeId::router);
            acts.push(Act::Edit(Edit::AddHub {
                name: text,
                kind,
                parent: Some(parent),
            }));
        }
        AskKind::NameMap => acts.push(Act::Edit(Edit::RenameSite { name: text })),
        AskKind::Rename(id) => {
            let by_mac = id.mac_text().is_some();
            acts.push(if by_mac {
                Act::UserText(id, text)
            } else {
                Act::Edit(Edit::Rename {
                    id,
                    name: Some(text),
                })
            });
        }
        AskKind::NewVlan => {
            let (number, name) = text.split_once(' ').unwrap_or((&text, ""));
            match number.parse::<u16>() {
                Ok(id) => {
                    let colour = (w.editor.site.vlans.len() % VLAN_COLOURS.len()) as u8;
                    acts.push(Act::Edit(Edit::AddVlan(Vlan {
                        id,
                        name: name.trim().to_owned(),
                        colour,
                        subnet: None,
                        extra: Default::default(),
                    })));
                }
                Err(_) => w.notice = "Start with the VLAN number, 1 to 4094.".to_owned(),
            }
        }
        AskKind::EditVlan(id) => {
            if let Some(old) = w.editor.site.vlans.iter().find(|v| v.id == id) {
                let mut v = old.clone();
                v.name = text;
                acts.push(Act::Edit(Edit::ChangeVlan(v)));
            }
        }
        AskKind::Address(id) => acts.push(Act::Edit(Edit::SetAddress {
            id,
            address: (!text.is_empty()).then_some(text),
        })),
    }
}

/// What can be done with the card that is picked.
fn selection_bar(ui: &mut Ui, w: &mut MapWindow, merged: &Merged, acts: &mut Vec<Act>) {
    if w.multi.len() > 1 {
        multi_bar(ui, w, merged, acts);
        return;
    }
    let Some(e) = w
        .selected
        .as_ref()
        .and_then(|id| merged.entries.iter().find(|e| e.id == *id))
    else {
        w.selected = None;
        return;
    };
    let is_router = e.kind == Kind::Router;
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(&e.name).font(bold(-1.0)));
        if !is_router {
            let from = e.parent.clone();
            let shown = |id: &Option<NodeId>| {
                id.as_ref()
                    .and_then(|id| merged.entries.iter().find(|h| h.id == *id))
                    .map_or("Uncategorised", |h| h.name.as_str())
                    .to_owned()
            };
            let mut pick: Option<Option<NodeId>> = None;
            egui::ComboBox::from_id_salt("map-move")
                .selected_text(format!("Under: {}", shown(&from)))
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(from.is_none(), "Uncategorised")
                        .clicked()
                    {
                        pick = Some(None);
                    }
                    for h in merged.entries.iter().filter(|h| {
                        h.kind.is_parent() && h.id != e.id && !w.editor.site.is_below(&h.id, &e.id)
                    }) {
                        let on = from.as_ref() == Some(&h.id);
                        if ui.selectable_label(on, &h.name).clicked() {
                            pick = Some(Some(h.id.clone()));
                        }
                    }
                });
            if let Some(parent) = pick.filter(|p| *p != from) {
                acts.push(Act::Edit(place_edit(e, parent)));
            }
        }
        if !is_router && ui.button("Rename").clicked() {
            let text = if e.placeholder {
                String::new()
            } else {
                e.name.clone()
            };
            w.ask = Some(Ask {
                kind: AskKind::Rename(e.id.clone()),
                text,
                focus: true,
            });
        }
        if e.kind.is_parent()
            && w.focus.as_ref() != Some(&e.id)
            && ui.button("Focus here").clicked()
        {
            w.focus = (!is_router).then(|| e.id.clone());
            w.fit = true;
        }
        if e.kind.is_hub() {
            if ui.button("Address").clicked() {
                w.ask = Some(Ask {
                    kind: AskKind::Address(e.id.clone()),
                    text: e.ip.map(net::ip_str).unwrap_or_default(),
                    focus: true,
                });
            }
            if ui.button(branch_label(e)).clicked() {
                acts.push(toggle_branch(e));
            }
            if ui
                .button("Delete")
                .on_hover_text("Its devices become uncategorised")
                .clicked()
            {
                acts.push(Act::Edit(Edit::DeleteHub {
                    id: e.id.clone(),
                    orphans: map::Orphans::Unsorted,
                }));
                w.selected = None;
            }
        }
        if !is_router
            && e.parent.as_ref() != Some(&NodeId::router())
            && ui.button("Assign to router").clicked()
        {
            acts.push(Act::Edit(place_edit(e, Some(NodeId::router()))));
        }
        if e.kind == Kind::Device {
            for (label, kind) in [
                ("Make access point", Kind::Ap),
                ("Make switch", Kind::Switch),
            ] {
                if ui
                    .button(label)
                    .on_hover_text("It keeps its address and can then have devices under it")
                    .clicked()
                {
                    acts.push(make_hub(e, kind));
                }
            }
        }
        if !is_router {
            vlan_pick(ui, w, e, acts);
        }
        if e.kind == Kind::Device {
            let mut mobile = e.mobile;
            if ui
                .checkbox(&mut mobile, "Moves around")
                .on_hover_text("Drawn with a dashed line: it may be elsewhere")
                .changed()
                && e.saved
            {
                acts.push(Act::Edit(Edit::SetMobile {
                    id: e.id.clone(),
                    mobile,
                }));
            }
            if !e.seen && e.saved && ui.button("Forget").clicked() {
                acts.push(Act::Edit(Edit::Forget { id: e.id.clone() }));
                w.selected = None;
            }
        }
    });
}

/// A found device turned into a switch or access point.
fn make_hub(e: &Entry, kind: Kind) -> Act {
    let name = if e.placeholder {
        e.ip.map(net::ip_str).unwrap_or_default()
    } else {
        e.name.clone()
    };
    Act::MakeHub {
        name,
        ip: e.ip,
        kind,
        parent: e.parent.clone().unwrap_or_else(NodeId::router),
        from: e.id.clone(),
        pos: e.pos,
        vlan: e.vlan,
    }
}

/// Several devices of the list picked: what can be done with all of them.
fn multi_bar(ui: &mut Ui, w: &mut MapWindow, merged: &Merged, acts: &mut Vec<Act>) {
    let picked: Vec<&Entry> = w
        .multi
        .iter()
        .filter_map(|id| merged.entries.iter().find(|e| e.id == *id))
        .collect();
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(format!("{} selected", picked.len())).font(bold(-1.0)));
        for (label, kind) in [
            ("Make access points", Kind::Ap),
            ("Make switches", Kind::Switch),
        ] {
            if ui.button(label).clicked() {
                acts.extend(picked.iter().map(|e| make_hub(e, kind)));
                w.multi.clear();
            }
        }
        let mut under = None;
        egui::ComboBox::from_id_salt("map-move-many")
            .selected_text("Put under")
            .show_ui(ui, |ui| {
                for h in merged.entries.iter().filter(|h| h.kind.is_parent()) {
                    if ui.selectable_label(false, &h.name).clicked() {
                        under = Some(h.id.clone());
                    }
                }
            });
        if let Some(h) = under {
            acts.extend(
                picked
                    .iter()
                    .map(|e| Act::Edit(place_edit(e, Some(h.clone())))),
            );
            w.multi.clear();
        }
        if ui.button("Clear").clicked() {
            w.multi.clear();
        }
    });
}

/// The VLAN of the picked card, and the one its address suggests.
fn vlan_pick(ui: &mut Ui, w: &MapWindow, e: &Entry, acts: &mut Vec<Act>) {
    let site = &w.editor.site;
    let set = |vlan: Option<u16>| {
        let mut list = Vec::new();
        if !e.saved {
            list.push(Act::Edit(place_edit(e, None)));
        }
        list.push(Act::Edit(Edit::SetVlan {
            id: e.id.clone(),
            vlan,
        }));
        list
    };
    let current = e
        .vlan
        .and_then(|id| site.vlans.iter().find(|v| v.id == id))
        .map_or_else(
            || e.vlan.map_or("none".to_owned(), |id| format!("VLAN {id}")),
            vlan_text,
        );
    egui::ComboBox::from_id_salt("map-vlan")
        .selected_text(format!("VLAN: {current}"))
        .show_ui(ui, |ui| {
            if ui.selectable_label(e.vlan.is_none(), "None").clicked() {
                acts.extend(set(None));
            }
            for v in &site.vlans {
                if ui
                    .selectable_label(e.vlan == Some(v.id), vlan_text(v))
                    .clicked()
                {
                    acts.extend(set(Some(v.id)));
                }
            }
        });
    // What the subnet says; only a suggestion, never applied by itself.
    if let (None, Some(ip)) = (e.vlan, e.ip)
        && let Some(id) = site.suggested_vlan(ip)
        && ui
            .button(format!("Use VLAN {id}"))
            .on_hover_text("The subnet of this address belongs to it")
            .clicked()
    {
        acts.extend(set(Some(id)));
    }
}

/// `192.168.0.2-9` in the search box: from the first address up to that last number.
fn ip_range(text: &str) -> Option<(u32, u32)> {
    let (first, last) = text.split_once('-')?;
    let lo = net::parse_ip(first)?;
    let last: u32 = last.trim().parse().ok().filter(|n| *n <= 255)?;
    let hi = (lo & !0xff) | last;
    (hi >= lo).then_some((lo, hi))
}

/// The devices with no place yet.
fn tray(
    ui: &mut Ui,
    merged: &Merged,
    facts: &HashMap<NodeId, Facts>,
    lines: &HashMap<NodeId, Vec<Line>>,
    w: &mut MapWindow,
    acts: &mut Vec<Act>,
) {
    let needle = w.search.trim().to_lowercase();
    let range = ip_range(&needle);
    // A device that was made a switch or access point is that now, not a device in the list.
    let hubs: Vec<u32> = merged
        .entries
        .iter()
        .filter(|e| e.kind.is_hub())
        .filter_map(|e| e.ip)
        .collect();
    let loose: Vec<&Entry> = merged
        .unsorted()
        .into_iter()
        .filter(|e| e.ip.is_none_or(|ip| !hubs.contains(&ip)))
        .filter(|e| !e.ignored())
        .filter(|e| {
            if let Some((lo, hi)) = range {
                return e.ip.is_some_and(|ip| (lo..=hi).contains(&ip));
            }
            // Everything the scan knows counts: name, host, address, MAC, vendor, last seen.
            let f = facts.get(&e.id);
            let hay = [
                e.name.as_str(),
                e.hostname.as_str(),
                f.map_or("", |f| f.ip.as_str()),
                f.map_or("", |f| f.mac.as_str()),
                f.map_or("", |f| f.vendor.as_str()),
                f.map_or("", |f| f.seen.as_str()),
                if e.seen { "online" } else { "offline" },
            ]
            .join("\n")
            .to_lowercase();
            needle.is_empty() || hay.contains(&needle) || hay.contains(&needle.replace('-', ":"))
        })
        .collect();
    ui.allocate_ui_with_layout(
        vec2(TRAY_WIDTH, ui.available_height()),
        egui::Layout::top_down(Align::Min),
        |ui| {
            ui.set_width(TRAY_WIDTH);
            heading(ui, &format!("Uncategorised {}", loose.len()), -1.0);
            ui.add(
                TextEdit::singleline(&mut w.search)
                    .desired_width(TRAY_WIDTH)
                    .hint_text("Search devices"),
            );
            ui.horizontal(|ui| {
                if ui
                    .small_button("Select all shown")
                    .on_hover_text(
                        "Then make them access points or switches, or put them under one",
                    )
                    .clicked()
                {
                    w.multi = loose.iter().map(|e| e.id.clone()).collect();
                }
                if !w.multi.is_empty() && ui.small_button("Clear").clicked() {
                    w.multi.clear();
                }
            });
            ui.add_space(4.0);
            // What the user waved away stays at the bottom, one click from coming back.
            let gone: Vec<&Entry> = merged
                .unsorted()
                .into_iter()
                .filter(|e| e.ignored())
                .collect();
            let reserve = match (gone.is_empty(), w.ignored_open) {
                (true, _) => 0.0,
                (false, false) => 34.0,
                (false, true) => 176.0,
            };
            let parents: Vec<(NodeId, String)> = merged
                .entries
                .iter()
                .filter(|h| h.kind.is_parent())
                .map(|h| (h.id.clone(), h.name.clone()))
                .collect();
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .max_height((ui.available_height() - reserve).max(80.0))
                .show(ui, |ui| {
                    for e in loose {
                        let picked = w.selected.as_ref() == Some(&e.id) || w.multi.contains(&e.id);
                        let fill = if e.fresh {
                            pal::amber().gamma_multiply(0.18)
                        } else {
                            pal::card()
                        };
                        let edge = if picked {
                            Stroke::new(2.0, pal::accent())
                        } else {
                            Stroke::new(1.0, pal::line())
                        };
                        let inner = egui::Frame::new()
                            .fill(fill)
                            .stroke(edge)
                            .corner_radius(R_WIDGET)
                            .inner_margin(egui::Margin::symmetric(8, 5))
                            .show(ui, |ui| {
                                ui.set_width(TRAY_WIDTH - 24.0);
                                for l in lines.get(&e.id).map_or(&[][..], Vec::as_slice) {
                                    if l.tone == Tone::Tags {
                                        let size = vec2(ui.available_width(), 20.0);
                                        let (r, _) = ui.allocate_exact_size(size, Sense::hover());
                                        let names = tag_names(l);
                                        let p = ui.painter();
                                        tags::chips(p, r, 0.0, &w.tags, &names, !e.seen, 1.0);
                                        continue;
                                    }
                                    let (font, colour) = match l.tone {
                                        Tone::Title | Tone::Tags => (bold(-1.0), pal::text()),
                                        Tone::StandIn | Tone::Faint => (body(-2.0), pal::faint()),
                                        Tone::Normal => (body(-2.0), pal::muted()),
                                        Tone::Mono => {
                                            (FontId::monospace(pal::size() - 3.0), pal::muted())
                                        }
                                    };
                                    let colour = if e.seen {
                                        colour
                                    } else {
                                        colour.gamma_multiply(0.6)
                                    };
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&l.text).font(font).color(colour),
                                        )
                                        .truncate(),
                                    );
                                }
                                if !e.seen {
                                    let last = facts.get(&e.id).map_or("", |f| f.seen.as_str());
                                    muted(ui, &format!("Offline \u{b7} {last}"));
                                }
                            });
                        let r = inner.response.interact(Sense::click_and_drag());
                        r.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Button, true, e.name.as_str())
                        });
                        if r.double_clicked() {
                            w.details = Some(e.id.clone());
                        }
                        r.context_menu(|ui| card_menu(ui, e, &parents, acts, &mut w.details));
                        if r.clicked() {
                            if ui.input(|i| i.modifiers.command) {
                                // Ctrl+click picks one more, or takes one back.
                                if let Some(i) = w.multi.iter().position(|m| *m == e.id) {
                                    w.multi.remove(i);
                                } else {
                                    if w.multi.is_empty() {
                                        w.multi.extend(w.selected.clone());
                                    }
                                    w.multi.push(e.id.clone());
                                }
                            } else {
                                w.multi.clear();
                                w.selected = Some(e.id.clone());
                            }
                        }
                        if r.drag_started() {
                            w.tray_drag = Some(e.id.clone());
                            w.selected = Some(e.id.clone());
                        }
                        if r.dragged()
                            && let Some(q) = ui.input(|i| i.pointer.latest_pos())
                        {
                            let layer = egui::LayerId::new(
                                egui::Order::Tooltip,
                                ui.scope_id().with("map-ghost"),
                            );
                            let p = ui.ctx().layer_painter(layer);
                            pill(
                                &p,
                                q + vec2(8.0, 8.0),
                                &e.name,
                                pal::on_accent(),
                                pal::accent(),
                            );
                        }
                        if r.drag_stopped()
                            && let (Some(id), Some(q)) =
                                (w.tray_drag.take(), ui.input(|i| i.pointer.latest_pos()))
                        {
                            w.drop = Some((id, q));
                        }
                        ui.add_space(4.0);
                    }
                });
            if !gone.is_empty() {
                ui.add_space(4.0);
                let words = if w.ignored_open { "hide" } else { "show" };
                let title = format!("Ignored {} \u{b7} {words}", gone.len());
                if ui.add(egui::Button::new(title).frame(false)).clicked() {
                    w.ignored_open = !w.ignored_open;
                }
                if w.ignored_open {
                    egui::ScrollArea::vertical()
                        .id_salt("map-ignored")
                        .max_height(130.0)
                        .show(ui, |ui| {
                            for e in gone {
                                ui.horizontal(|ui| {
                                    let name = RichText::new(&e.name).font(body(-1.0));
                                    ui.add(egui::Label::new(name).truncate());
                                    if ui.small_button("Restore").clicked() {
                                        acts.push(Act::Edit(Edit::SetTags {
                                            id: e.id.clone(),
                                            tags: e.tags_ignoring(false),
                                        }));
                                    }
                                });
                            }
                        });
                }
            }
        },
    );
}

/// The colours a VLAN can have, in the order they are given out.
const VLAN_COLOURS: [&str; 8] = [
    "#4f8cff", "#e8833a", "#2fb38a", "#c05fd0", "#d9b13b", "#e5586b", "#4ec3d6", "#8a7ae0",
];

fn vlan_colour(index: u8) -> Color32 {
    pal::hex(VLAN_COLOURS[index as usize % VLAN_COLOURS.len()])
}

/// How a VLAN is named: its number, and its name if it has one.
fn vlan_text(v: &Vlan) -> String {
    if v.name.is_empty() {
        format!("VLAN {}", v.id)
    } else {
        format!("{} \u{b7} {}", v.id, v.name)
    }
}

/// The VLANs of the map, each a chip to rename or delete, and one to add.
fn vlan_row(ui: &mut Ui, w: &mut MapWindow) {
    ui.horizontal_wrapped(|ui| {
        muted(ui, "VLANs");
        let mut open = None;
        for v in &w.editor.site.vlans {
            let (dot, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
            ui.painter()
                .circle_filled(dot.center(), 5.0, vlan_colour(v.colour));
            if ui
                .link(vlan_text(v))
                .on_hover_text("Rename or delete")
                .clicked()
            {
                open = Some(Ask {
                    kind: AskKind::EditVlan(v.id),
                    text: v.name.clone(),
                    focus: true,
                });
            }
        }
        if open.is_some() {
            w.ask = open;
        }
    });
}

/// Filled is up, a ring with a cross is down, a hollow ring is not known. The shape says it as much as the colour.
fn status_mark(p: &Painter, at: Pos2, z: f32, state: State) {
    let r = 4.0 * z;
    match state {
        State::Up(_) => {
            p.circle_filled(at, r, pal::green());
        }
        State::Down => {
            let ink = Stroke::new(1.5, pal::red());
            p.circle_stroke(at, r, ink);
            let d = r * 0.5;
            p.line_segment([at - vec2(d, d), at + vec2(d, d)], ink);
            p.line_segment([at - vec2(d, -d), at + vec2(d, -d)], ink);
        }
        State::Unknown => {
            p.circle_stroke(at, r, Stroke::new(1.0, pal::faint()));
        }
    }
}

/// Where the map is on the screen.
fn view_rect(view: &View, c: &layout::Placed) -> Rect {
    Rect::from_center_size(view.at(c.pos), vec2(c.size[0], c.size[1]) * view.z)
}

#[derive(Clone, Copy)]
struct View {
    origin: Pos2,
    z: f32,
}

impl View {
    fn at(self, pos: [f32; 2]) -> Pos2 {
        self.origin + vec2(pos[0], pos[1]) * self.z
    }
}

fn canvas(
    ui: &mut Ui,
    placed: &Layout,
    merged: &Merged,
    lines: &HashMap<NodeId, Vec<Line>>,
    w: &mut MapWindow,
    acts: &mut Vec<Act>,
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
            .clamp(*ZOOM.start(), 1.5);
        w.pan = -vec2((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0) * w.zoom;
        w.fit = false;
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
    let view = View {
        origin: rect.center() + w.pan,
        z: w.zoom,
    };
    let z = view.z;
    let place: HashMap<&NodeId, &layout::Placed> =
        placed.cards.iter().map(|c| (&c.id, c)).collect();
    let entries: HashMap<&NodeId, &Entry> = merged.entries.iter().map(|e| (&e.id, e)).collect();
    let site = &w.editor.site;
    let pos_of = |c: &layout::Placed, grab: &Option<Grab>| match grab {
        Some(g) if g.id == c.id => g.at,
        _ => c.pos,
    };
    let hit = |q: Pos2, skip: Option<&NodeId>, grab: &Option<Grab>| {
        placed
            .cards
            .iter()
            .rev()
            .filter(|c| Some(&c.id) != skip)
            .find(|c| {
                Rect::from_center_size(view.at(pos_of(c, grab)), vec2(c.size[0], c.size[1]) * z)
                    .contains(q)
            })
            .map(|c| c.id.clone())
    };
    // Can `moved` go under `target`?
    let fits = |moved: &NodeId, target: &NodeId| {
        entries.get(target).is_some_and(|t| t.kind.is_parent())
            && target != moved
            && !site.is_below(target, moved)
    };
    let latest = ui.input(|i| i.pointer.latest_pos());
    // Only what is on the screen is asked.
    if let Some(live) = &w.live {
        let mut ips: Vec<u32> = placed
            .cards
            .iter()
            .filter(|c| view_rect(&view, c).intersects(rect))
            .filter_map(|c| entries.get(&c.id).and_then(|e| e.ip))
            .collect();
        ips.sort_unstable();
        ips.dedup();
        live.set_targets(ips);
    }

    // A device let go from the list.
    if let Some((id, q)) = w.drop.take()
        && let Some(t) = hit(q, Some(&id), &None)
        && fits(&id, &t)
    {
        // A device that is one of several picked takes the others with it.
        let ids = if w.multi.contains(&id) {
            std::mem::take(&mut w.multi)
        } else {
            vec![id]
        };
        for e in ids.iter().filter_map(|id| entries.get(id)) {
            acts.push(Act::Edit(place_edit(e, Some(t.clone()))));
        }
    }

    if resp.drag_started() {
        // Where the button went down: a quick drag is already elsewhere by now.
        let pressed = ui.input(|i| i.pointer.press_origin());
        if let Some(id) = pressed.and_then(|q| hit(q, None, &None))
            && id != NodeId::router()
            && let Some(c) = place.get(&id)
        {
            w.grab = Some(Grab {
                id: id.clone(),
                at: c.pos,
            });
            w.selected = Some(id);
        }
    }
    if resp.dragged() {
        let d = resp.drag_delta();
        match &mut w.grab {
            Some(g) => {
                g.at[0] += d.x / z;
                g.at[1] += d.y / z;
            }
            None => w.pan += d,
        }
    }
    if resp.drag_stopped()
        && let Some(g) = w.grab.take()
    {
        let target = latest
            .and_then(|q| {
                hit(
                    q,
                    Some(&g.id),
                    &Some(Grab {
                        id: g.id.clone(),
                        at: g.at,
                    }),
                )
            })
            .filter(|t| fits(&g.id, t));
        if let Some(e) = entries.get(&g.id) {
            match target {
                Some(t) if e.parent.as_ref() != Some(&t) => {
                    acts.push(Act::Edit(place_edit(e, Some(t))));
                }
                _ => {
                    if !e.saved {
                        acts.push(Act::Edit(place_edit(e, None)));
                    }
                    acts.push(Act::Edit(Edit::SetPos {
                        id: g.id.clone(),
                        pos: Some(g.at),
                    }));
                }
            }
        }
    }
    let over = w.grab.as_ref().and_then(|g| {
        latest
            .and_then(|q| hit(q, Some(&g.id), &w.grab))
            .filter(|t| fits(&g.id, t))
    });

    for l in &placed.links {
        let (Some(a), Some(b)) = (place.get(&l.from), place.get(&l.to)) else {
            continue;
        };
        let (pa, pb) = (pos_of(a, &w.grab), pos_of(b, &w.grab));
        // From the top down a link leaves below a card, bends, and enters above the next.
        let pts: Vec<Pos2> = if placed.across {
            let from = view.at([pa[0] + a.size[0] / 2.0, pa[1]]);
            let to = view.at([pb[0] - b.size[0] / 2.0, pb[1]]);
            let bend = (from.x + to.x) / 2.0;
            vec![from, pos2(bend, from.y), pos2(bend, to.y), to]
        } else if placed.tree {
            let from = view.at([pa[0], pa[1] + a.size[1] / 2.0]);
            let to = view.at([pb[0], pb[1] - b.size[1] / 2.0]);
            let bend = (from.y + to.y) / 2.0;
            vec![from, pos2(from.x, bend), pos2(to.x, bend), to]
        } else {
            vec![view.at(pa), view.at(pb)]
        };
        let (mobile, wifi) = entries
            .get(&l.to)
            .map_or((false, false), |e| (e.mobile, e.wifi));
        let unit = z.max(0.5);
        if wifi {
            // Wi-Fi: a blue dashed line with the sign of Wi-Fi in the middle.
            let stroke = Stroke::new(1.5, pal::blue());
            p.extend(egui::Shape::dashed_line(
                &pts,
                stroke,
                6.0 * unit,
                4.0 * unit,
            ));
            let mid = if placed.across {
                pos2(pts[1].x, (pts[1].y + pts[2].y) / 2.0)
            } else if placed.tree {
                pos2((pts[1].x + pts[2].x) / 2.0, pts[1].y)
            } else {
                pts[0].lerp(pts[1], 0.5)
            };
            p.circle_filled(mid, 8.0 * unit, pal::solid());
            p.circle_stroke(
                mid,
                8.0 * unit,
                Stroke::new(1.0, pal::alpha(pal::blue(), 120)),
            );
            wifi_arcs(&p, mid + vec2(0.0, 3.5 * unit), unit * 0.8, pal::blue());
        } else if mobile || l.faint {
            let stroke = Stroke::new(1.0, if l.faint { pal::line() } else { pal::faint() });
            p.extend(egui::Shape::dashed_line(
                &pts,
                stroke,
                2.0 * unit,
                4.0 * unit,
            ));
        } else {
            p.add(egui::Shape::line(pts, Stroke::new(1.2, pal::faint())));
        }
    }
    let glyph_of = |e: &Entry| card_glyph(e, &w.icons, &w.guessed);
    let mut clicked = None;
    let branches: HashSet<&NodeId> = placed.links.iter().map(|l| &l.from).collect();
    for c in &placed.cards {
        let Some(e) = entries.get(&c.id) else {
            continue;
        };
        let r = Rect::from_center_size(view.at(pos_of(c, &w.grab)), vec2(c.size[0], c.size[1]) * z);
        if !r.intersects(rect) {
            continue;
        }
        if resp.clicked() && resp.interact_pointer_pos().is_some_and(|q| r.contains(q)) {
            clicked = Some(c.id.clone());
        }
        let stripe = e.vlan.filter(|_| w.colour_vlans).map(|id| {
            site.vlans
                .iter()
                .find(|v| v.id == id)
                .map_or(pal::faint(), |v| vlan_colour(v.colour))
        });
        let status = w.live.as_ref().and_then(|l| e.ip.map(|ip| l.state(ip)));
        let suspect = w.live.as_ref().is_some_and(|l| {
            let kids: Vec<State> = merged
                .children(&e.id)
                .iter()
                .filter_map(|k| k.ip)
                .map(|ip| l.state(ip))
                .collect();
            e.kind.is_hub()
                && e.ip.is_none()
                && !kids.is_empty()
                && kids.iter().all(|s| *s == State::Down)
        });
        let mark = Mark {
            status,
            suspect,
            stripe,
            selected: w.selected.as_ref() == Some(&c.id),
            target: over.as_ref() == Some(&c.id),
            tags: &w.tags,
            glyph: glyph_of(e),
        };
        paint_card(&p, r, z, e, c, lines.get(&c.id), mark);
        if e.kind.is_hub() && (c.hidden > 0 || branches.contains(&c.id)) {
            let at = if placed.across {
                r.right_center()
            } else {
                r.center_bottom() + vec2(0.0, 4.0 * z) // clear of the text
            };
            let near = mark.selected || resp.hover_pos().is_some_and(|q| r.contains(q));
            if branch_toggle(ui, &p, at, z, e, c.hidden, near) {
                acts.push(toggle_branch(e));
                w.selected = Some(c.id.clone());
            }
        }
    }
    // Zoomed out, the card under the mouse is shown whole beside it.
    if z < READABLE
        && w.grab.is_none()
        && let Some(q) = resp.hover_pos()
        && let Some(id) = hit(q, None, &None)
        && let (Some(e), Some(c)) = (entries.get(&id), place.get(&id))
    {
        let size = vec2(c.size[0], c.size[1]);
        let mut full = Rect::from_min_size(q + vec2(16.0, 16.0), size);
        if full.right() > rect.right() {
            full = full.translate(vec2(-size.x - 32.0, 0.0));
        }
        if full.bottom() > rect.bottom() {
            full = full.translate(vec2(0.0, -size.y - 32.0));
        }
        let mark = Mark {
            tags: &w.tags,
            stripe: None,
            status: w.live.as_ref().and_then(|l| e.ip.map(|ip| l.state(ip))),
            suspect: false,
            selected: false,
            target: false,
            glyph: glyph_of(e),
        };
        paint_card(&p, full, 1.0, e, c, lines.get(&id), mark);
    }
    if resp.clicked() {
        w.selected = clicked;
    }
    if resp.double_clicked()
        && let Some(q) = resp.interact_pointer_pos()
        && let Some(id) = hit(q, None, &None)
        && (id.mac_text().is_some() || id == NodeId::router())
    {
        w.details = Some(id);
    }
    if resp.secondary_clicked()
        && let Some(q) = resp.interact_pointer_pos()
    {
        w.menu = hit(q, None, &None);
        if w.menu.is_some() {
            w.selected = w.menu.clone();
        }
    }
    p.text(
        rect.left_bottom() + vec2(12.0, -10.0),
        Align2::LEFT_BOTTOM,
        HINT,
        body(-2.0),
        pal::faint(),
    );
    resp.context_menu(|ui| match w.menu.as_ref().and_then(|id| entries.get(id)) {
        Some(e) => {
            let parents = parents_of(merged, e);
            card_menu(ui, e, &parents, acts, &mut w.details);
        }
        None => {
            if ui.button("Auto Arrange").clicked() {
                acts.push(Act::Reset(map::Reset::Layout));
                ui.close();
            }
            if ui.button("Fit the view").clicked() {
                w.fit = true;
                ui.close();
            }
        }
    });
}

/// What the right button offers on a card (and on a device in the list).
/// What a card can hang from: the router and every switch or access point, but not itself.
fn parents_of(merged: &Merged, e: &Entry) -> Vec<(NodeId, String)> {
    merged
        .entries
        .iter()
        .filter(|h| h.kind.is_parent() && h.id != e.id)
        .map(|h| (h.id.clone(), h.name.clone()))
        .collect()
}

fn card_menu(
    ui: &mut Ui,
    e: &Entry,
    parents: &[(NodeId, String)],
    acts: &mut Vec<Act>,
    details: &mut Option<NodeId>,
) {
    if e.kind == Kind::Router {
        if e.ip.is_some() && ui.button("Information").clicked() {
            *details = Some(e.id.clone());
            ui.close();
        }
        muted(ui, "The router stays in the middle");
        return;
    }
    let device = e.kind == Kind::Device;
    let mut done = false;
    if device && e.id.mac_text().is_some() && ui.button("Information").clicked() {
        *details = Some(e.id.clone());
        done = true;
    }
    if e.kind.is_hub() && ui.button(branch_label(e)).clicked() {
        acts.push(toggle_branch(e));
        done = true;
    }
    ui.menu_button("Put under", |ui| {
        for (id, name) in parents {
            if e.parent.as_ref() == Some(id) {
                continue;
            }
            if ui.button(name).clicked() {
                acts.push(Act::Edit(place_edit(e, Some(id.clone()))));
                ui.close();
            }
        }
    });
    if e.parent.is_some() && ui.button("Move to Uncategorised").clicked() {
        acts.push(Act::Edit(place_edit(e, None)));
        done = true;
    }
    if device {
        let label = if e.ignored() {
            "Stop ignoring"
        } else {
            "Ignore"
        };
        if ui.button(label).clicked() {
            if e.parent.is_some() {
                acts.push(Act::Edit(place_edit(e, None)));
            }
            acts.push(Act::Edit(Edit::SetTags {
                id: e.id.clone(),
                tags: e.tags_ignoring(!e.ignored()),
            }));
            done = true;
        }
    }
    // A link needs something to be linked to.
    if e.parent.is_some() {
        let wifi = e.link.as_deref() == Some("Wi-Fi");
        let link = |medium| {
            Act::Edit(Edit::SetLink {
                id: e.id.clone(),
                link: map::Link {
                    medium,
                    ..map::Link::default()
                },
            })
        };
        if !wifi && ui.button("Mark as Wi-Fi connection").clicked() {
            acts.push(link(map::Medium::Wifi));
            done = true;
        }
        // A device that moves around is drawn dashed too, so wired has to take that off.
        if (wifi || e.mobile) && ui.button("Mark as wired").clicked() {
            acts.extend(wired(e));
            done = true;
        }
    }
    if done {
        ui.close();
    }
}

fn branch_label(e: &Entry) -> &'static str {
    if e.collapsed {
        "Expand branch"
    } else {
        "Collapse branch"
    }
}

fn toggle_branch(e: &Entry) -> Act {
    Act::Edit(Edit::SetCollapsed {
        id: e.id.clone(),
        collapsed: !e.collapsed,
    })
}

/// The round handle where a branch leaves its switch: a minus to collapse it, or how many
/// cards it hides, to bring them back. The minus only shows while the card is in hand.
fn branch_toggle(
    ui: &mut Ui,
    p: &Painter,
    at: Pos2,
    z: f32,
    e: &Entry,
    hidden: usize,
    near: bool,
) -> bool {
    let count = format!("+{hidden}");
    let radius = (9.0 * z).max(7.0);
    let size = if hidden > 0 {
        pill_size(p, &count)
    } else {
        Vec2::splat(radius * 2.0)
    };
    let id = ui.scope_id().with(("branch", &e.id));
    let resp = ui.interact(Rect::from_center_size(at, size), id, Sense::click());
    let tip = match hidden {
        0 => "Collapse branch".to_owned(),
        1 => "Expand branch (1 hidden)".to_owned(),
        n => format!("Expand branch ({n} hidden)"),
    };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &tip));
    let hot = resp.hovered() || resp.has_focus();
    if hidden > 0 {
        let r = pill(
            p,
            at - vec2(size.x / 2.0, 0.0),
            &count,
            pal::on_accent(),
            pal::accent(),
        );
        if hot {
            let ring = Stroke::new(2.0, pal::alpha(pal::accent(), 110));
            p.rect_stroke(r.expand(2.0), r.height(), ring, StrokeKind::Outside);
        }
    } else if near || hot {
        let tone = if hot { pal::accent() } else { kind_colour(e) };
        p.circle_filled(at, radius, pal::solid());
        p.circle_stroke(at, radius, Stroke::new(1.5, tone));
        let arm = vec2(radius * 0.5, 0.0);
        p.line_segment([at - arm, at + arm], Stroke::new(1.5, tone));
    }
    resp.on_hover_text(tip).clicked()
}

/// Plugged in with a cable: the link says so, and the device no longer counts as moving around.
fn wired(e: &Entry) -> Vec<Act> {
    let mut acts = vec![Act::Edit(Edit::SetLink {
        id: e.id.clone(),
        link: map::Link {
            medium: map::Medium::Wired,
            ..map::Link::default()
        },
    })];
    if e.mobile {
        acts.push(Act::Edit(Edit::SetMobile {
            id: e.id.clone(),
            mobile: false,
        }));
    }
    acts
}

/// How a card is marked.
#[derive(Clone, Copy)]
struct Mark<'a> {
    /// The user's tags, for the colours of the chips on it.
    tags: &'a [Tag],
    /// The colour of its VLAN, as a stripe on its left edge.
    stripe: Option<Color32>,
    /// The answer of the live ping, when it is on.
    status: Option<State>,
    /// A switch without an address whose devices all stopped answering: it may be off.
    suspect: bool,
    selected: bool,
    /// A dragged card would land on it.
    target: bool,
    /// The icon the user chose, drawn in place of the card's own.
    glyph: Option<char>,
}

/// The colour that says what a card is.
fn kind_colour(e: &Entry) -> Color32 {
    match e.kind {
        Kind::Router => pal::accent(),
        Kind::Ap => pal::blue(),
        Kind::Switch | Kind::Hub | Kind::Other => pal::green(),
        Kind::Device if e.mobile => pal::amber(),
        Kind::Device => pal::muted(),
    }
}

/// Three arcs over a dot: the sign for Wi-Fi. `base` is the dot, `s` the size of one step.
fn wifi_arcs(p: &Painter, base: Pos2, s: f32, ink: Color32) {
    let stroke = Stroke::new(1.5 * s.max(0.6), ink);
    p.circle_filled(base, 1.6 * s, ink);
    for radius in [4.0, 7.0] {
        let points: Vec<Pos2> = (0..=8)
            .map(|i| {
                let a = -std::f32::consts::PI * 0.75 + i as f32 * std::f32::consts::PI * 0.5 / 8.0;
                base + vec2(a.cos(), a.sin()) * radius * s
            })
            .collect();
        p.add(egui::Shape::line(points, stroke));
    }
}

/// A small drawing of what the card is: router, switch, access point, phone or computer.
fn paint_icon(p: &Painter, c: Pos2, z: f32, e: &Entry, ink: Color32) {
    let stroke = Stroke::new(1.5 * z.max(0.6), ink);
    match e.kind {
        Kind::Router => {
            let body = Rect::from_center_size(c + vec2(0.0, 3.0 * z), vec2(17.0, 7.0) * z);
            p.rect_stroke(body, 2.0 * z, stroke, StrokeKind::Inside);
            for dx in [-4.0, 0.0, 4.0] {
                p.circle_filled(body.center() + vec2(dx, 0.0) * z, 0.9 * z, ink);
            }
            for dx in [-5.5, 5.5] {
                let foot = c + vec2(dx, -0.5) * z;
                p.line_segment([foot, foot + vec2(dx * 0.25, -6.0 * z)], stroke);
            }
        }
        Kind::Switch | Kind::Hub | Kind::Other => {
            let body = Rect::from_center_size(c, vec2(18.0, 8.0) * z);
            p.rect_stroke(body, 2.0 * z, stroke, StrokeKind::Inside);
            for i in 0..4 {
                let x = body.left() + (3.0 + 4.0 * i as f32) * z;
                p.rect_filled(
                    Rect::from_center_size(pos2(x, c.y), vec2(2.2, 3.0) * z),
                    0.5 * z,
                    ink,
                );
            }
        }
        Kind::Ap => wifi_arcs(p, c + vec2(0.0, 5.0 * z), z, ink),
        Kind::Device if e.mobile => {
            let body = Rect::from_center_size(c, vec2(8.0, 14.0) * z);
            p.rect_stroke(body, 2.0 * z, stroke, StrokeKind::Inside);
            p.line_segment(
                [
                    pos2(c.x - 1.5 * z, body.bottom() - 2.0 * z),
                    pos2(c.x + 1.5 * z, body.bottom() - 2.0 * z),
                ],
                stroke,
            );
        }
        Kind::Device => {
            let screen = Rect::from_center_size(c + vec2(0.0, -1.5 * z), vec2(15.0, 9.5) * z);
            p.rect_stroke(screen, 2.0 * z, stroke, StrokeKind::Inside);
            p.line_segment(
                [pos2(c.x, screen.bottom()), pos2(c.x, c.y + 6.0 * z)],
                stroke,
            );
            p.line_segment(
                [
                    pos2(c.x - 3.5 * z, c.y + 6.0 * z),
                    pos2(c.x + 3.5 * z, c.y + 6.0 * z),
                ],
                stroke,
            );
        }
    }
}

fn paint_card(
    p: &Painter,
    r: Rect,
    z: f32,
    e: &Entry,
    c: &layout::Placed,
    lines: Option<&Vec<Line>>,
    mark: Mark,
) {
    let hub = e.kind != Kind::Device;
    let dark = pal::is_dark();
    let radius = 12.0 * z;
    let tone = kind_colour(e);
    // Two soft layers of shadow, then a flat card: no bevels, no double lines.
    for (grow, drop, alpha) in [
        (1.0, 1.5, if dark { 70 } else { 18 }),
        (5.0, 7.0, if dark { 40 } else { 10 }),
    ] {
        let shade = Color32::from_black_alpha(alpha);
        p.rect_filled(
            r.translate(vec2(0.0, drop * z)).expand(grow * z),
            radius + grow * z,
            shade,
        );
    }
    p.rect_filled(r, radius, pal::solid());
    if hub {
        p.rect_filled(r, radius, pal::alpha(tone, if dark { 30 } else { 22 }));
    } else if e.fresh {
        p.rect_filled(r, radius, pal::alpha(pal::amber(), 36));
    }
    let edge = if mark.target {
        Stroke::new(2.5, pal::green())
    } else if mark.selected {
        Stroke::new(2.0, pal::accent())
    } else if hub {
        Stroke::new(1.0, pal::alpha(tone, 110))
    } else {
        Stroke::new(1.0, pal::line())
    };
    if c.unsorted && !mark.selected && !mark.target {
        let o = [
            r.left_top(),
            r.right_top(),
            r.right_bottom(),
            r.left_bottom(),
            r.left_top(),
        ];
        p.extend(egui::Shape::dashed_line(&o, edge, 4.0 * z, 3.0 * z));
    } else {
        p.rect_stroke(r, radius, edge, StrokeKind::Inside);
    }
    if z < READABLE {
        if let Some(colour) = mark.stripe {
            let bar = Rect::from_min_size(r.left_top(), vec2(3.0, r.height()));
            p.rect_filled(bar, 1.5, colour);
        }
        paint_label(p, r, e, &mark);
    } else {
        // The badge: what it is, in a soft disc of its own colour.
        let badge = pos2(r.left() + 21.0 * z, r.center().y);
        p.circle_filled(
            badge,
            14.0 * z,
            pal::alpha(tone, if dark { 55 } else { 34 }),
        );
        let ink = if e.seen {
            tone
        } else {
            tone.gamma_multiply(0.5)
        };
        match mark.glyph {
            Some(glyph) => icon_at(p, badge, glyph, 15.0 * z, ink),
            None => paint_icon(p, badge, z, e, ink),
        }
        if let Some(colour) = mark.stripe {
            let bar = Rect::from_min_max(
                pos2(r.left() + 1.0 * z, r.top() + 9.0 * z),
                pos2(r.left() + 4.0 * z, r.bottom() - 9.0 * z),
            );
            p.rect_filled(bar, 1.5 * z, colour);
        }
        if mark.suspect {
            let at = pos2(r.right() - 9.0 * z, r.top() + 10.0 * z);
            p.circle_stroke(at, 4.0 * z, Stroke::new(1.5, pal::amber()));
        }
        if let Some(state) = mark.status {
            status_mark(p, pos2(r.right() - 9.0 * z, r.top() + 10.0 * z), z, state);
        }
        {
            let ink = |c: Color32| if e.seen { c } else { c.gamma_multiply(0.5) };
            let clip = p.with_clip_rect(Rect::from_min_max(
                pos2(r.left() + 38.0 * z, r.top()),
                pos2(r.right() - 16.0 * z, r.bottom()),
            ));
            let shown = lines.map_or(&[][..], Vec::as_slice);
            let count = shown.len();
            let top = r.center().y - count as f32 * LINE_H * z / 2.0 + LINE_H / 2.0 * z;
            for (i, l) in shown.iter().take(count).enumerate() {
                if l.tone == Tone::Tags {
                    let row = Rect::from_center_size(
                        pos2(r.center().x, top + LINE_H * z * i as f32),
                        vec2(r.width(), LINE_H * z),
                    );
                    let cell = row.with_max_x(r.right() - 11.0 * z);
                    tags::chips(&clip, cell, 40.0 * z, mark.tags, &tag_names(l), !e.seen, z);
                    continue;
                }
                let (font, colour) = match l.tone {
                    Tone::Title | Tone::Tags => (bold(-1.0), ink(pal::text())),
                    Tone::StandIn => (body(-1.0), pal::faint()),
                    Tone::Normal => (body(-2.0), ink(pal::muted())),
                    Tone::Mono => (FontId::monospace(pal::size() - 3.0), ink(pal::muted())),
                    Tone::Faint => (body(-2.0), pal::faint()),
                };
                let font = FontId::new(font.size * z, font.family);
                clip.text(
                    pos2(r.left() + 40.0 * z, top + LINE_H * z * i as f32),
                    Align2::LEFT_CENTER,
                    &l.text,
                    font,
                    colour,
                );
            }
        }
    }
}

/// What a zoomed-out card says, the most wanted first: its name, or its MAC address if it
/// has none, and then its IP address. Each comes whole, followed by a shorter form of it.
fn label_texts(e: &Entry) -> [Option<(Tone, [String; 2])>; 2] {
    let mac = e.id.mac_text().filter(|_| e.placeholder);
    let first = match mac.map(str::to_uppercase) {
        // The second half tells devices of one maker apart.
        Some(mac) => {
            let end = mac.get(9..).unwrap_or(&mac).to_owned();
            (Tone::Mono, [mac, end])
        }
        None => (Tone::Title, [e.name.clone(), e.name.clone()]),
    };
    let ip = e.ip.map(|ip| {
        let [_, _, c, d] = ip.to_be_bytes();
        (Tone::Normal, [net::ip_str(ip), format!(".{c}.{d}")])
    });
    [Some(first), ip]
}

/// How far two lines may reach past a card before the second is left out.
const LINE_SLACK: f32 = 3.0;

/// The text of a zoomed-out card, from the left, in the same fonts as at full size.
/// A line that the card has no height for is left out.
fn paint_label(p: &Painter, r: Rect, e: &Entry, mark: &Mark) {
    let status = mark.status;
    let ink = |c: Color32| if e.seen { c } else { c.gamma_multiply(0.5) };
    let icon = if r.width() >= 120.0 { 24.0 } else { 0.0 };
    if icon > 0.0 {
        let at = pos2(r.left() + 14.0, r.center().y);
        let colour = ink(kind_colour(e));
        match mark.glyph {
            Some(glyph) => icon_at(p, at, glyph, 12.0, colour),
            None => paint_icon(p, at, 0.8, e, colour),
        }
    }
    let dot = if status.is_some() { 10.0 } else { 0.0 };
    let left = r.left() + 5.0 + icon;
    let width = (r.right() - 3.0 - dot - left).max(8.0);
    let mut lines = Vec::new();
    let mut tall = 0.0;
    for (tone, [whole, short]) in label_texts(e).into_iter().flatten() {
        let (font, colour) = match tone {
            Tone::Mono => (FontId::monospace(pal::size() - 3.0), pal::muted()),
            Tone::Normal => (body(-2.0), pal::muted()),
            _ => (bold(-1.0), pal::text()),
        };
        let colour = ink(colour);
        let layout = |text: String| {
            let mut job = egui::text::LayoutJob::simple_singleline(text, font.clone(), colour);
            job.wrap = egui::text::TextWrapping::truncate_at_width(width);
            p.layout_job(job)
        };
        let mut text = layout(whole);
        if text.elided {
            text = layout(short);
        }
        if !lines.is_empty() && tall + text.size().y > r.height() + LINE_SLACK {
            break;
        }
        tall += text.size().y;
        lines.push((text, colour));
    }
    let clip = p.with_clip_rect(r.expand(LINE_SLACK / 2.0));
    let mut at = pos2(left, r.center().y - tall / 2.0);
    for (text, colour) in lines {
        let height = text.size().y;
        clip.galley(at, text, colour);
        at.y += height;
    }
    if let Some(state) = status {
        status_mark(p, pos2(r.right() - 7.0, r.center().y), 0.6, state);
    } else if mark.suspect {
        let at = pos2(r.right() - 7.0, r.center().y);
        p.circle_stroke(at, 3.0, Stroke::new(1.5, pal::amber()));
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
            online: true,
            router: false,
        }
    }

    #[test]
    fn a_card_has_the_icon_the_device_window_shows() {
        let s = crate::engine::start_demo();
        let mut phone = s.state().devices[0].clone();
        (phone.is_router, phone.mac) = (false, [2, 0, 0, 0, 0, 1]);
        phone.name = "Android_EXAMPLE".into();
        let e = entry(&Site::default(), seen(&phone.name, ""));
        let guessed = guessed_icons(std::slice::from_ref(&phone));
        let glyph = card_glyph(&e, &Default::default(), &guessed);
        assert_eq!(glyph, Some(device_icon(&phone)));
        assert_eq!(glyph, Some(crate::ui::widgets::ic::PHONE));
    }

    fn texts(lines: &[Line]) -> Vec<&str> {
        lines.iter().map(|l| l.text.as_str()).collect()
    }

    #[test]
    fn a_zoomed_out_card_leads_with_the_name_or_else_the_mac() {
        let named = entry(&Site::default(), seen("tab-9f3a", "Kids' tablet"));
        let [first, second] = label_texts(&named);
        assert_eq!(first.unwrap().1[0], "Kids' tablet");
        assert_eq!(second.unwrap().1, ["192.168.1.20", ".1.20"]);
        let nameless = entry(&Site::default(), seen("", ""));
        let [first, _] = label_texts(&nameless);
        assert_eq!(first.unwrap().1, ["02-00-00-00-00-01", "00-00-01"]);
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
    fn a_range_in_the_search_box_means_those_addresses() {
        let lo = net::parse_ip("192.168.0.2").unwrap();
        assert_eq!(ip_range("192.168.0.2-9"), Some((lo, lo + 7)));
        assert_eq!(ip_range("192.168.0.9-2"), None);
        assert_eq!(ip_range("192.168.0.2-300"), None);
        assert_eq!(ip_range("printer"), None);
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

    /// The demo map drawn without a window, and the mouse moved over it.
    struct Bench {
        ctx: egui::Context,
        w: MapWindow,
    }

    impl Bench {
        fn new() -> Self {
            let s = crate::engine::start_demo();
            let devices = s.state().devices.clone();
            let ctx = egui::Context::default();
            crate::ui::look(&ctx);
            Self {
                ctx,
                w: MapWindow::demo(&devices),
            }
        }

        fn places(&self) -> (Merged, Layout) {
            let merged = map::merge(&self.w.editor.site, &[]);
            let options = layout::Options {
                mode: self.w.view,
                root: NodeId::router(),
                show_unseen: true,
                show_unsorted: false,
            };
            let placed = layout::layout(&merged, &options, |_| layout::card_size(3));
            (merged, placed)
        }

        fn frame(&mut self, events: Vec<egui::Event>) -> Vec<Act> {
            let (merged, placed) = self.places();
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0))),
                events,
                ..Default::default()
            };
            let mut acts = Vec::new();
            let w = &mut self.w;
            let mut out = self.ctx.run_ui(input, |ui| {
                canvas(ui, &placed, &merged, &HashMap::new(), w, &mut acts);
            });
            out.textures_delta.clear(); // nothing is drawn
            acts
        }

        /// Where a card is on the screen, after a frame has fitted the view.
        fn on_screen(&self, id: &NodeId) -> Pos2 {
            let (_, placed) = self.places();
            let card = placed.cards.iter().find(|c| c.id == *id).unwrap();
            pos2(500.0, 350.0) + self.w.pan + vec2(card.pos[0], card.pos[1]) * self.w.zoom
        }

        fn hubs(&self) -> Vec<NodeId> {
            let nodes = &self.w.editor.site.nodes;
            nodes
                .iter()
                .filter(|n| n.kind.is_hub())
                .map(|n| n.id.clone())
                .collect()
        }

        fn drag(&mut self, from: Pos2, to: Pos2) -> Vec<Act> {
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            let mut acts = Vec::new();
            for events in [
                vec![egui::Event::PointerMoved(from)],
                vec![button(from, true)],
                vec![egui::Event::PointerMoved(from.lerp(to, 0.5))],
                vec![egui::Event::PointerMoved(to)],
                vec![button(to, false)],
            ] {
                acts.extend(self.frame(events));
            }
            acts
        }
    }

    #[test]
    fn marking_a_moving_device_as_wired_stops_it_moving() {
        let mut bench = Bench::new();
        let (merged, _) = bench.places();
        let mut e = merged
            .entries
            .iter()
            .find(|e| e.kind == Kind::Device && e.parent.is_some())
            .unwrap()
            .clone();
        e.mobile = true;
        for act in wired(&e) {
            let Act::Edit(edit) = act else {
                panic!("only edits")
            };
            bench.w.editor.apply(edit).unwrap();
        }
        let node = bench.w.editor.site.node(&e.id).unwrap();
        assert!(!node.mobile && node.uplinks[0].medium == map::Medium::Wired);
    }

    #[test]
    fn delete_moves_only_the_picked_card_to_uncategorised() {
        let mut bench = Bench::new();
        let hub = bench.hubs()[0].clone();
        let (merged, _) = bench.places();
        assert!(bench.w.unplace_picked(&merged).is_empty());
        bench.w.selected = Some(NodeId::router());
        assert!(bench.w.unplace_picked(&merged).is_empty());
        bench.w.selected = Some(hub.clone());
        assert!(matches!(
            bench.w.unplace_picked(&merged).as_slice(),
            [Act::Edit(Edit::Place { id, parent: None, .. })] if *id == hub
        ));
    }

    #[test]
    fn escape_puts_away_what_is_open_before_the_map() {
        let mut w = Bench::new().w;
        w.selected = Some(NodeId::router());
        assert!(w.step_back() && w.selected.is_none());
        assert!(!w.step_back());
    }

    #[test]
    fn a_click_on_a_card_picks_it() {
        let mut bench = Bench::new();
        bench.frame(Vec::new());
        let hub = bench.hubs()[0].clone();
        let at = bench.on_screen(&hub);
        bench.drag(at, at);
        assert_eq!(bench.w.selected, Some(hub));
    }

    #[test]
    fn the_handle_under_a_switch_collapses_its_branch() {
        let mut bench = Bench::new();
        bench.frame(Vec::new());
        let hub = bench.hubs()[0].clone();
        let (_, placed) = bench.places();
        let half = placed.card(&hub).unwrap().size[1] / 2.0;
        let at = bench.on_screen(&hub) + vec2(0.0, half * bench.w.zoom);
        let acts = bench.drag(at, at);
        assert!(acts.iter().any(|a| matches!(
            a,
            Act::Edit(Edit::SetCollapsed { id, collapsed: true }) if *id == hub
        )));
    }

    #[test]
    fn a_device_dragged_onto_another_switch_moves_under_it() {
        let mut bench = Bench::new();
        bench.frame(Vec::new());
        let hubs = bench.hubs();
        let device = bench
            .w
            .editor
            .site
            .nodes
            .iter()
            .find(|n| n.parent() == Some(&hubs[0]))
            .unwrap()
            .id
            .clone();
        let (from, to) = (bench.on_screen(&device), bench.on_screen(&hubs[1]));
        let acts = bench.drag(from, to);
        assert!(acts.iter().any(|a| matches!(
            a,
            Act::Edit(Edit::Place { id, parent, .. })
                if *id == device && parent.as_ref() == Some(&hubs[1])
        )));
    }
}
