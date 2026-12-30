//! Map Builder, the model: the network as a tree the user builds by hand, and the rules that keep it sound.
//!
//! The file holds what the user decided (names, where each device hangs, VLAN labels, flags).
//! What is true right now (who answers, which address) is merged in from the scan and never saved.
//! Design notes and the plan for the rest: MapView.md.

use crate::net::{self, Mac};
use crate::store::{self, Config, JsonFile};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

/// The format of the site file. Older ones still load; the file is kept as it was before it is rewritten.
pub const VERSION: u32 = 1;
/// More nodes than this in a file are set aside, so a bad file can't use up the memory.
pub const MOST_NODES: usize = 5_000;
pub const MOST_VLANS: usize = 256;
pub const VLAN_IDS: RangeInclusive<u16> = 1..=4094;
const MOST_UPLINKS: usize = 4;
const MOST_TAGS: usize = 16;
const MOST_MATCHES: usize = 16;
const NAME_CHARS: usize = 64;
const NOTE_CHARS: usize = 500;
const TAG_CHARS: usize = 32;
const PORT_CHARS: usize = 32;
const STEM_CHARS: usize = 40;
/// How many edits can be taken back.
const HISTORY: usize = 100;

pub const PING_SECS: RangeInclusive<u32> = 1..=60;
pub const PING_SECS_USUAL: u32 = 2;
pub const PING_BACKGROUND_SECS: RangeInclusive<u32> = 0..=3600;
pub const PING_BACKGROUND_SECS_USUAL: u32 = 10;
pub const PING_MISSES: RangeInclusive<u32> = 1..=10;
pub const PING_MISSES_USUAL: u32 = 3;
pub const COLLAPSE_OVER: RangeInclusive<u32> = 3..=200;
pub const COLLAPSE_OVER_USUAL: u32 = 12;

/// The name of the tool, everywhere it is shown.
pub const NAME: &str = "Map Builder";

/// What a card can show besides its name: key and label, in the order of the chips.
pub const CARD_FIELDS: [(&str, &str); 8] = [
    ("ip", "IP"),
    ("mac", "MAC"),
    ("host", "Hostname"),
    ("vendor", "Vendor"),
    ("ping", "Ping time"),
    ("seen", "Last seen"),
    ("vlan", "VLAN"),
    ("port", "Port or link"),
];

pub fn card_fields_usual() -> Vec<String> {
    vec!["ip".to_owned(), "mac".to_owned()]
}

/// Brings the Map Builder settings into their allowed range.
pub fn tidy_settings(c: &mut Config) {
    let clamp = |v: u32, r: &RangeInclusive<u32>| v.clamp(*r.start(), *r.end());
    c.map_ping_secs = clamp(c.map_ping_secs, &PING_SECS);
    c.map_ping_background_secs = clamp(c.map_ping_background_secs, &PING_BACKGROUND_SECS);
    c.map_ping_misses = clamp(c.map_ping_misses, &PING_MISSES);
    c.map_collapse_over = clamp(c.map_collapse_over, &COLLAPSE_OVER);
    // Only fields that exist, each once, in the order of the chips.
    let wanted = std::mem::take(&mut c.map_card_fields);
    c.map_card_fields = CARD_FIELDS
        .iter()
        .filter(|(key, _)| wanted.iter().any(|w| w == key))
        .map(|(key, _)| (*key).to_owned())
        .collect();
    if !valid_stem(&c.map_last_site) {
        c.map_last_site.clear();
    }
    // Anything else than the three known views means the usual one.
    if !matches!(c.map_view.as_str(), "down" | "across") {
        c.map_view = "star".to_owned();
    }
}

// ------------------------------------------------------------------- ids

/// What a node is called in the file: `router`, `mac:aa-bb-cc-dd-ee-ff`, `hub:1a2b3c4d` or `man:1a2b3c4d`.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize)]
#[serde(transparent)]
pub struct NodeId(String);

impl<'de> Deserialize<'de> for NodeId {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        NodeId::parse(&text).ok_or_else(|| serde::de::Error::custom("not a node id"))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IdKind {
    Router,
    Mac,
    Hub,
    Manual,
}

impl NodeId {
    pub fn router() -> Self {
        NodeId("router".to_owned())
    }

    /// The id of a device with this MAC address, in any of the usual spellings.
    #[cfg(test)]
    pub fn mac(text: &str) -> Option<Self> {
        Some(NodeId(format!("mac:{}", normalise_mac(text)?)))
    }

    pub fn from_mac(m: &Mac) -> Self {
        NodeId(format!("mac:{}", net::mac_str(m).to_lowercase()))
    }

    pub fn parse(text: &str) -> Option<Self> {
        if text == "router" {
            return Some(Self::router());
        }
        let (prefix, rest) = text.split_once(':')?;
        let fresh =
            |r: &str| r.len() == 8 && r.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'));
        match prefix {
            "mac" => normalise_mac(rest).map(|m| NodeId(format!("mac:{m}"))),
            "hub" | "man" if fresh(rest) => Some(NodeId(text.to_owned())),
            _ => None,
        }
    }

    #[cfg(test)]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn kind(&self) -> IdKind {
        match self.0.split_once(':') {
            None => IdKind::Router,
            Some(("mac", _)) => IdKind::Mac,
            Some(("hub", _)) => IdKind::Hub,
            _ => IdKind::Manual,
        }
    }

    /// The MAC address of a device id, as `aa-bb-cc-dd-ee-ff`.
    pub fn mac_text(&self) -> Option<&str> {
        self.0.strip_prefix("mac:")
    }

    fn generated(prefix: &str, taken: impl Fn(&NodeId) -> bool) -> NodeId {
        loop {
            let id = NodeId(format!("{prefix}:{}", random_hex()));
            if !taken(&id) {
                return id;
            }
        }
    }
}

/// Eight hex digits that differ from run to run and call to call.
fn random_hex() -> String {
    use std::hash::{BuildHasher, Hasher};
    static CALLS: AtomicU32 = AtomicU32::new(0);
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u32(CALLS.fetch_add(1, Ordering::Relaxed));
    h.write_u64(crate::win::now());
    format!("{:08x}", h.finish() as u32)
}

/// `aa-bb-cc-dd-ee-ff` in lower case, from the same address written with `:` or `-`, in any case.
pub fn normalise_mac(text: &str) -> Option<String> {
    let mut parts = text.trim().split(['-', ':']);
    let mut m = [0u8; 6];
    for b in &mut m {
        let p = parts.next()?;
        if p.is_empty() || p.len() > 2 || !p.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        *b = u8::from_str_radix(p, 16).ok()?;
    }
    parts.next().is_none().then(|| {
        format!(
            "{:02x}-{:02x}-{:02x}-{:02x}-{:02x}-{:02x}",
            m[0], m[1], m[2], m[3], m[4], m[5]
        )
    })
}

/// Phones make up a new address for each network; one of those looks like a new device every time.
#[cfg(test)]
pub fn is_random_mac(text: &str) -> bool {
    normalise_mac(text)
        .and_then(|m| u8::from_str_radix(&m[..2], 16).ok())
        .is_some_and(|first| first & 0x02 != 0)
}

// ----------------------------------------------------------------- model

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Router,
    Switch,
    Ap,
    Hub,
    Other,
    Device,
}

impl Kind {
    /// Can others hang from it?
    pub fn is_parent(self) -> bool {
        self != Kind::Device
    }

    /// A switch, access point, hub or the like that the user makes.
    pub fn is_hub(self) -> bool {
        !matches!(self, Kind::Router | Kind::Device)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Medium {
    #[default]
    Wired,
    Wifi,
    Fibre,
    Powerline,
    Other,
}

/// Whether the live ping asks it.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PingMode {
    #[default]
    Auto,
    Always,
    Never,
}

/// The link of a node to what it hangs from.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Uplink {
    pub parent: NodeId,
    #[serde(default)]
    pub medium: Medium,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed_mbps: Option<u32>,
    /// The VLANs a trunk carries tagged. For information.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub vlans: Vec<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssid: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Uplink {
    /// How to say what this link is: its port, else its network name, else a kind other than a cable.
    pub fn text(&self) -> Option<String> {
        let kind = match self.medium {
            Medium::Wired => None,
            Medium::Wifi => Some("Wi-Fi"),
            Medium::Fibre => Some("fibre"),
            Medium::Powerline => Some("powerline"),
            Medium::Other => None,
        };
        self.port
            .clone()
            .or_else(|| self.ssid.clone())
            .or_else(|| kind.map(str::to_owned))
    }

    fn to(parent: NodeId, medium: Medium) -> Self {
        Self {
            parent,
            medium,
            port: None,
            speed_mbps: None,
            vlans: Vec::new(),
            ssid: None,
            extra: Map::new(),
        }
    }
}

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Node {
    pub id: NodeId,
    pub kind: Kind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The name it was last seen under, for showing a device that is not there now. Never shown over live data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_cache: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mac: Option<String>,
    /// Typed in: the address of a switch or of a device that has no MAC. Found devices have theirs from the scan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// Empty = not sorted yet (or the router, the root). Only the first is used and drawn for now.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uplinks: Vec<Uplink>,
    /// The VLAN of this node's own port. None is "not stated", not VLAN 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vlan: Option<u16>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub mobile: bool,
    #[serde(default, skip_serializing_if = "is_auto")]
    pub ping: PingMode,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub collapsed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pos: Option<[f32; 2]>,
    /// This address belongs to the same device as that node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alias_of: Option<NodeId>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn is_auto(p: &PingMode) -> bool {
    *p == PingMode::Auto
}

impl Node {
    fn new(id: NodeId, kind: Kind) -> Self {
        let mac = id.mac_text().map(str::to_owned);
        Self {
            id,
            kind,
            name: None,
            label_cache: None,
            mac,
            address: None,
            uplinks: Vec::new(),
            vlan: None,
            mobile: false,
            ping: PingMode::Auto,
            tags: Vec::new(),
            note: None,
            collapsed: false,
            pos: None,
            alias_of: None,
            extra: Map::new(),
        }
    }

    pub fn parent(&self) -> Option<&NodeId> {
        self.uplinks.first().map(|u| &u.parent)
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Vlan {
    pub id: u16,
    #[serde(default)]
    pub name: String,
    /// A place in the colours of the theme, not a colour.
    #[serde(default)]
    pub colour: u8,
    /// Only to suggest a VLAN for a device; never changes one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subnet: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Something in the file that could not be read. Kept as it was and written back.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Quarantined {
    /// Where it came from: "nodes" or "vlans".
    pub list: String,
    pub value: Value,
}

/// One map: usually one building, which may hold several networks.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct Site {
    pub version: u32,
    pub name: String,
    /// Gateway MAC addresses and networks (a.b.c.d/n) that select this map.
    #[serde(rename = "match")]
    pub matches: Vec<String>,
    pub vlans: Vec<Vlan>,
    pub nodes: Vec<Node>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub quarantine: Vec<Quarantined>,
    /// How it was last looked at (zoom, focus); kept as it is until the view needs it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<Value>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
    /// The version the file had when it was read; 0 for a new map.
    #[serde(skip)]
    pub loaded_version: u32,
}

impl Default for Site {
    fn default() -> Self {
        Self {
            version: VERSION,
            name: String::new(),
            matches: Vec::new(),
            vlans: Vec::new(),
            nodes: vec![Node::new(NodeId::router(), Kind::Router)],
            quarantine: Vec::new(),
            view: None,
            extra: Map::new(),
            loaded_version: 0,
        }
    }
}

// --------------------------------------------------------------- reading

/// Text a person typed, without control characters or edge spaces, and not longer than `most`.
fn clean(text: &str, most: usize) -> String {
    let t: String = text.chars().filter(|c| !c.is_control()).collect();
    t.trim()
        .chars()
        .take(most)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn clean_opt(text: Option<String>, most: usize) -> Option<String> {
    text.map(|t| clean(&t, most)).filter(|t| !t.is_empty())
}

/// What selects a site: a gateway MAC or a network, written one way.
pub fn match_key(text: &str) -> Option<String> {
    if let Some(m) = normalise_mac(text) {
        return Some(m);
    }
    let (ip, prefix) = crate::networks::parse_network(text)?;
    Some(format!("{}/{prefix}", net::ip_str(ip)))
}

fn valid_address(text: &str) -> bool {
    net::parse_ip(text).is_some()
}

impl Node {
    /// Brings every value into its allowed range. False when the node can't be what its id says.
    fn tidy(&mut self) -> bool {
        let fits = match self.id.kind() {
            IdKind::Router => self.kind == Kind::Router,
            IdKind::Mac | IdKind::Manual => self.kind == Kind::Device,
            IdKind::Hub => self.kind.is_hub(),
        };
        if !fits {
            return false;
        }
        self.name = clean_opt(self.name.take(), NAME_CHARS);
        self.label_cache = clean_opt(self.label_cache.take(), NAME_CHARS);
        self.note = clean_opt(self.note.take(), NOTE_CHARS);
        self.mac = match self.id.mac_text() {
            Some(m) => Some(m.to_owned()),
            None => self.mac.take().and_then(|m| normalise_mac(&m)),
        };
        self.address = self.address.take().filter(|a| valid_address(a));
        self.vlan = self.vlan.filter(|v| VLAN_IDS.contains(v));
        self.pos = self.pos.filter(|p| p.iter().all(|v| v.is_finite()));
        let mut tags: Vec<String> = Vec::new();
        for t in self.tags.iter().map(|t| clean(t, TAG_CHARS)) {
            if !t.is_empty() && !tags.contains(&t) && tags.len() < MOST_TAGS {
                tags.push(t);
            }
        }
        self.tags = tags;
        if !self.kind.is_hub() {
            self.collapsed = false;
        }
        self.uplinks.truncate(MOST_UPLINKS);
        for u in &mut self.uplinks {
            u.port = clean_opt(u.port.take(), PORT_CHARS);
            u.ssid = clean_opt(u.ssid.take(), NAME_CHARS);
            u.vlans.retain(|v| VLAN_IDS.contains(v));
            u.vlans.sort_unstable();
            u.vlans.dedup();
        }
        true
    }
}

impl Site {
    /// What `text` holds, as far as it makes sense. None when it is not a JSON object at all.
    /// An entry that can't be read is not dropped: it is set aside and written back as it was.
    pub fn parse(text: &str) -> Option<Site> {
        let Ok(Value::Object(mut top)) = serde_json::from_str(text) else {
            return None;
        };
        let mut site = Site {
            nodes: Vec::new(),
            ..Site::default()
        };
        let version = top.remove("version").and_then(|v| v.as_u64());
        site.loaded_version = version.map_or(1, |v| v.clamp(1, u64::from(u32::MAX)) as u32);
        site.version = site.loaded_version.max(VERSION);
        site.name = match top.remove("name") {
            Some(Value::String(s)) => clean(&s, NAME_CHARS),
            _ => String::new(),
        };
        if let Some(Value::Array(list)) = top.remove("match") {
            let keys = list.iter().filter_map(|v| v.as_str()).filter_map(match_key);
            for k in keys {
                if !site.matches.contains(&k) && site.matches.len() < MOST_MATCHES {
                    site.matches.push(k);
                }
            }
        }
        if let Some(Value::Array(list)) = top.remove("quarantine") {
            site.quarantine = list
                .into_iter()
                .filter_map(|v| serde_json::from_value(v).ok())
                .collect();
        }
        let mut vlans = Vec::new();
        if let Some(Value::Array(list)) = top.remove("vlans") {
            vlans = list;
        }
        let mut nodes = Vec::new();
        if let Some(Value::Array(list)) = top.remove("nodes") {
            nodes = list;
        }
        site.view = top.remove("view");
        site.extra = top;
        for v in vlans {
            match serde_json::from_value::<Vlan>(v.clone()) {
                Ok(vlan) => site.vlans.push(vlan),
                Err(_) => site.set_aside("vlans", v),
            }
        }
        for v in nodes {
            match serde_json::from_value::<Node>(v.clone()) {
                Ok(node) => site.nodes.push(node),
                Err(_) => site.set_aside("nodes", v),
            }
        }
        site.repair();
        Some(site)
    }

    fn set_aside(&mut self, list: &str, value: Value) {
        self.quarantine.push(Quarantined {
            list: list.to_owned(),
            value,
        });
    }

    fn set_aside_node(&mut self, node: &Node) {
        if let Ok(value) = serde_json::to_value(node) {
            self.set_aside("nodes", value);
        }
    }

    /// Makes the rules hold whatever the file said: one router, known ids once, parents that exist, no loops.
    fn repair(&mut self) {
        // Vlans: a number in range, once.
        let mut seen_vlan = HashSet::new();
        for v in std::mem::take(&mut self.vlans) {
            let mut v = v;
            v.name = clean(&v.name, NAME_CHARS);
            v.subnet = v
                .subnet
                .take()
                .and_then(|s| match_key(&s))
                .filter(|s| s.contains('/'));
            let fine =
                VLAN_IDS.contains(&v.id) && seen_vlan.insert(v.id) && self.vlans.len() < MOST_VLANS;
            if fine {
                self.vlans.push(v);
            } else if let Ok(value) = serde_json::to_value(&v) {
                self.set_aside("vlans", value);
            }
        }
        // Nodes: what its id says it is, once, and not too many.
        let mut ids = HashSet::new();
        for mut n in std::mem::take(&mut self.nodes) {
            if n.tidy() && self.nodes.len() < MOST_NODES && ids.insert(n.id.clone()) {
                self.nodes.push(n);
            } else {
                self.set_aside_node(&n);
            }
        }
        if !self.nodes.iter().any(|n| n.id == NodeId::router()) {
            self.nodes
                .insert(0, Node::new(NodeId::router(), Kind::Router));
        }
        if let Some(r) = self.nodes.iter_mut().find(|n| n.id == NodeId::router()) {
            r.uplinks.clear();
            r.alias_of = None;
        }
        // Parents must exist and be able to carry others.
        let parents: HashSet<NodeId> = self
            .nodes
            .iter()
            .filter(|n| n.kind.is_parent())
            .map(|n| n.id.clone())
            .collect();
        for n in &mut self.nodes {
            let me = n.id.clone();
            n.uplinks
                .retain(|u| u.parent != me && parents.contains(&u.parent));
        }
        // An address that belongs to another device is no node of its own.
        let devices: HashSet<NodeId> = self
            .nodes
            .iter()
            .filter(|n| n.kind == Kind::Device)
            .map(|n| n.id.clone())
            .collect();
        let aliased: HashMap<NodeId, Option<NodeId>> = self
            .nodes
            .iter()
            .map(|n| (n.id.clone(), n.alias_of.clone()))
            .collect();
        for n in &mut self.nodes {
            let ok = n.alias_of.as_ref().is_some_and(|t| {
                *t != n.id && devices.contains(t) && aliased.get(t).is_some_and(Option::is_none)
            });
            if ok {
                n.uplinks.clear();
            } else {
                n.alias_of = None;
            }
        }
        self.break_loops();
    }

    /// A node that is its own ancestor is set loose.
    fn break_loops(&mut self) {
        let up: HashMap<NodeId, NodeId> = self
            .nodes
            .iter()
            .filter_map(|n| Some((n.id.clone(), n.parent()?.clone())))
            .collect();
        let mut loose = Vec::new();
        for start in up.keys() {
            let mut at = start;
            let mut steps = 0;
            while let Some(next) = up.get(at) {
                steps += 1;
                if next == start {
                    loose.push(start.clone());
                    break;
                }
                if steps > up.len() {
                    break;
                }
                at = next;
            }
        }
        for n in &mut self.nodes {
            if loose.contains(&n.id) {
                n.uplinks.clear();
            }
        }
    }

    pub fn to_text(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    // ------------------------------------------------------------ asking

    pub fn node(&self, id: &NodeId) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == *id)
    }

    fn node_mut(&mut self, id: &NodeId) -> Option<&mut Node> {
        self.nodes.iter_mut().find(|n| n.id == *id)
    }

    /// What hangs from it, in a steady order.
    #[cfg(test)]
    pub fn children(&self, id: &NodeId) -> Vec<&Node> {
        let mut list: Vec<&Node> = self
            .nodes
            .iter()
            .filter(|n| n.parent() == Some(id))
            .collect();
        list.sort_by_key(|n| {
            (
                n.name.clone().unwrap_or_default().to_lowercase(),
                n.id.clone(),
            )
        });
        list
    }

    /// The ids from the node's parent up to the router.
    pub fn path_to_root(&self, id: &NodeId) -> Vec<NodeId> {
        let mut path = Vec::new();
        let mut at = id;
        while let Some(parent) = self.node(at).and_then(Node::parent) {
            if path.len() > self.nodes.len() {
                break;
            }
            path.push(parent.clone());
            at = parent;
        }
        path
    }

    /// Does `id` sit below `ancestor`, at any depth?
    pub fn is_below(&self, id: &NodeId, ancestor: &NodeId) -> bool {
        self.path_to_root(id).contains(ancestor)
    }

    /// Does an address in a VLAN's network suggest that VLAN? Only a suggestion, never saved.
    pub fn suggested_vlan(&self, ip: u32) -> Option<u16> {
        self.vlans.iter().find_map(|v| {
            let (net_ip, prefix) = crate::networks::parse_network(v.subnet.as_deref()?)?;
            let mask = if prefix == 0 {
                0
            } else {
                u32::MAX << (32 - prefix)
            };
            (ip & mask == net_ip).then_some(v.id)
        })
    }
}

// ----------------------------------------------------------------- edits

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Orphans {
    /// What hung from a deleted switch goes back to "not sorted".
    Unsorted,
    /// It hangs from what the switch hung from.
    #[allow(dead_code)] // the rules are in place, Map Builder has no control for it yet
    Parent,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reset {
    /// Dragged places and collapsed switches are forgotten; the structure stays.
    Layout,
    /// Every device is not sorted again; switches and VLANs stay.
    Unsort,
    /// Back to the router alone.
    All,
}

/// Link details to set on the first uplink.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Link {
    pub medium: Medium,
    pub port: Option<String>,
    pub speed_mbps: Option<u32>,
    pub vlans: Vec<u16>,
    pub ssid: Option<String>,
}

/// Everything the user can change, one command each. Rules are checked here, in one place.
#[derive(Clone, PartialEq, Debug)]
pub enum Edit {
    /// What the whole map is called.
    RenameSite {
        name: String,
    },
    AddHub {
        name: String,
        kind: Kind,
        parent: Option<NodeId>,
    },
    #[allow(dead_code)] // the rules are in place, Map Builder has no control for it yet
    AddManual {
        name: String,
        address: Option<String>,
        parent: Option<NodeId>,
    },
    /// Hangs a node from another, or from nothing. A found device is entered in the file by this.
    Place {
        id: NodeId,
        parent: Option<NodeId>,
        label: Option<String>,
    },
    SetLink {
        id: NodeId,
        link: Link,
    },
    Rename {
        id: NodeId,
        name: Option<String>,
    },
    SetAddress {
        id: NodeId,
        address: Option<String>,
    },
    SetVlan {
        id: NodeId,
        vlan: Option<u16>,
    },
    SetMobile {
        id: NodeId,
        mobile: bool,
    },
    #[allow(dead_code)] // the rules are in place, Map Builder has no control for it yet
    SetPing {
        id: NodeId,
        mode: PingMode,
    },
    #[allow(dead_code)] // the rules are in place, Map Builder has no control for it yet
    SetNote {
        id: NodeId,
        note: Option<String>,
    },
    SetTags {
        id: NodeId,
        tags: Vec<String>,
    },
    SetCollapsed {
        id: NodeId,
        collapsed: bool,
    },
    /// Every collapsed branch is shown again, in one step to undo.
    ExpandAll,
    SetPos {
        id: NodeId,
        pos: Option<[f32; 2]>,
    },
    /// `id` is another address of the device `into`.
    #[allow(dead_code)] // the rules are in place, Map Builder has no control for it yet
    Merge {
        id: NodeId,
        into: NodeId,
    },
    #[allow(dead_code)] // the rules are in place, Map Builder has no control for it yet
    Unmerge {
        id: NodeId,
    },
    DeleteHub {
        id: NodeId,
        orphans: Orphans,
    },
    /// A device that is not there any more.
    Forget {
        id: NodeId,
    },
    AddVlan(Vlan),
    ChangeVlan(Vlan),
    DeleteVlan {
        id: u16,
    },
    Reset(Reset),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EditError {
    NoSuchNode,
    NotAParent,
    NotAHub,
    NotADevice,
    IsRouter,
    WouldLoop,
    IsMerged,
    NoUplink,
    BadName,
    BadAddress,
    BadVlan,
    BadPosition,
    Duplicate,
    TooMany,
}

impl EditError {
    pub fn message(self) -> &'static str {
        match self {
            Self::NoSuchNode => "That is not on the map.",
            Self::NotAParent => {
                "Only the router, a switch, an access point or a hub can hold others."
            }
            Self::NotAHub => "That only works for a switch, access point or hub.",
            Self::NotADevice => "That only works for a device.",
            Self::IsRouter => "The router can't be moved, merged or deleted.",
            Self::WouldLoop => "A switch can't sit below itself.",
            Self::IsMerged => "That address is part of another device; unmerge it first.",
            Self::NoUplink => "Put it under a switch first.",
            Self::BadName => "Give it a name.",
            Self::BadAddress => "That is not an IP address.",
            Self::BadVlan => "A VLAN number is from 1 to 4094.",
            Self::BadPosition => "That place is not a number.",
            Self::Duplicate => "There already is one.",
            Self::TooMany => "There is no room for more.",
        }
    }
}

impl Site {
    /// Makes the change, or says why not and leaves everything as it was.
    /// The id of what was made, for an edit that makes something.
    pub fn apply(&mut self, edit: Edit) -> Result<Option<NodeId>, EditError> {
        match edit {
            Edit::RenameSite { name } => {
                self.name = clean_opt(Some(name), NAME_CHARS).ok_or(EditError::BadName)?;
                Ok(None)
            }
            Edit::AddHub { name, kind, parent } => {
                if !kind.is_hub() {
                    return Err(EditError::NotAHub);
                }
                let id = NodeId::generated("hub", |i| self.node(i).is_some());
                self.add(Node::new(id.clone(), kind), Some(name), parent)?;
                Ok(Some(id))
            }
            Edit::AddManual {
                name,
                address,
                parent,
            } => {
                if address.as_deref().is_some_and(|a| !valid_address(a)) {
                    return Err(EditError::BadAddress);
                }
                let id = NodeId::generated("man", |i| self.node(i).is_some());
                let mut node = Node::new(id.clone(), Kind::Device);
                node.address = address.map(|a| a.trim().to_owned());
                self.add(node, Some(name), parent)?;
                Ok(Some(id))
            }
            Edit::Place { id, parent, label } => {
                self.place(&id, parent, label)?;
                Ok(None)
            }
            Edit::SetLink { id, link } => {
                let medium_ok = self
                    .node(&id)
                    .ok_or(EditError::NoSuchNode)?
                    .parent()
                    .is_some();
                if !medium_ok {
                    return Err(EditError::NoUplink);
                }
                let node = self.node_mut(&id).ok_or(EditError::NoSuchNode)?;
                if let Some(u) = node.uplinks.first_mut() {
                    u.medium = link.medium;
                    u.port = clean_opt(link.port, PORT_CHARS);
                    u.speed_mbps = link.speed_mbps;
                    u.ssid = clean_opt(link.ssid, NAME_CHARS);
                    u.vlans = link
                        .vlans
                        .into_iter()
                        .filter(|v| VLAN_IDS.contains(v))
                        .collect();
                    u.vlans.sort_unstable();
                    u.vlans.dedup();
                }
                Ok(None)
            }
            Edit::Rename { id, name } => {
                let name = clean_opt(name, NAME_CHARS);
                let node = self.node_mut(&id).ok_or(EditError::NoSuchNode)?;
                if name.is_none() && node.kind.is_hub() {
                    return Err(EditError::BadName);
                }
                node.name = name;
                Ok(None)
            }
            Edit::SetAddress { id, address } => {
                if address.as_deref().is_some_and(|a| !valid_address(a)) {
                    return Err(EditError::BadAddress);
                }
                let node = self.node_mut(&id).ok_or(EditError::NoSuchNode)?;
                node.address = address.map(|a| a.trim().to_owned());
                Ok(None)
            }
            Edit::SetVlan { id, vlan } => {
                if vlan.is_some_and(|v| !VLAN_IDS.contains(&v)) {
                    return Err(EditError::BadVlan);
                }
                self.node_mut(&id).ok_or(EditError::NoSuchNode)?.vlan = vlan;
                Ok(None)
            }
            Edit::SetMobile { id, mobile } => {
                self.node_mut(&id).ok_or(EditError::NoSuchNode)?.mobile = mobile;
                Ok(None)
            }
            Edit::SetPing { id, mode } => {
                self.node_mut(&id).ok_or(EditError::NoSuchNode)?.ping = mode;
                Ok(None)
            }
            Edit::SetNote { id, note } => {
                let note = clean_opt(note, NOTE_CHARS);
                self.node_mut(&id).ok_or(EditError::NoSuchNode)?.note = note;
                Ok(None)
            }
            Edit::SetTags { id, tags } => {
                let node = self.node_mut(&id).ok_or(EditError::NoSuchNode)?;
                node.tags = tags;
                let mut probe = node.clone();
                probe.tidy();
                node.tags = probe.tags;
                Ok(None)
            }
            Edit::SetCollapsed { id, collapsed } => {
                let node = self.node_mut(&id).ok_or(EditError::NoSuchNode)?;
                if !node.kind.is_hub() {
                    return Err(EditError::NotAHub);
                }
                node.collapsed = collapsed;
                Ok(None)
            }
            Edit::ExpandAll => {
                for n in &mut self.nodes {
                    n.collapsed = false;
                }
                Ok(None)
            }
            Edit::SetPos { id, pos } => {
                if pos.is_some_and(|p| p.iter().any(|v| !v.is_finite())) {
                    return Err(EditError::BadPosition);
                }
                self.node_mut(&id).ok_or(EditError::NoSuchNode)?.pos = pos;
                Ok(None)
            }
            Edit::Merge { id, into } => {
                self.merge(&id, &into)?;
                Ok(None)
            }
            Edit::Unmerge { id } => {
                self.node_mut(&id).ok_or(EditError::NoSuchNode)?.alias_of = None;
                Ok(None)
            }
            Edit::DeleteHub { id, orphans } => {
                self.delete_hub(&id, orphans)?;
                Ok(None)
            }
            Edit::Forget { id } => {
                let node = self.node(&id).ok_or(EditError::NoSuchNode)?;
                if node.kind != Kind::Device {
                    return Err(if node.kind == Kind::Router {
                        EditError::IsRouter
                    } else {
                        EditError::NotADevice
                    });
                }
                self.nodes.retain(|n| n.id != id);
                for n in &mut self.nodes {
                    if n.alias_of.as_ref() == Some(&id) {
                        n.alias_of = None;
                    }
                }
                Ok(None)
            }
            Edit::AddVlan(vlan) => {
                self.check_vlan(&vlan)?;
                if self.vlans.iter().any(|v| v.id == vlan.id) {
                    return Err(EditError::Duplicate);
                }
                if self.vlans.len() >= MOST_VLANS {
                    return Err(EditError::TooMany);
                }
                self.vlans.push(self.tidy_vlan(vlan));
                self.vlans.sort_by_key(|v| v.id);
                Ok(None)
            }
            Edit::ChangeVlan(vlan) => {
                self.check_vlan(&vlan)?;
                let at = self
                    .vlans
                    .iter()
                    .position(|v| v.id == vlan.id)
                    .ok_or(EditError::NoSuchNode)?;
                self.vlans[at] = self.tidy_vlan(vlan);
                Ok(None)
            }
            Edit::DeleteVlan { id } => {
                if !self.vlans.iter().any(|v| v.id == id) {
                    return Err(EditError::NoSuchNode);
                }
                self.vlans.retain(|v| v.id != id);
                for n in &mut self.nodes {
                    if n.vlan == Some(id) {
                        n.vlan = None;
                    }
                    for u in &mut n.uplinks {
                        u.vlans.retain(|v| *v != id);
                    }
                }
                Ok(None)
            }
            Edit::Reset(what) => {
                self.reset(what);
                Ok(None)
            }
        }
    }

    fn check_vlan(&self, v: &Vlan) -> Result<(), EditError> {
        if !VLAN_IDS.contains(&v.id) {
            return Err(EditError::BadVlan);
        }
        Ok(())
    }

    fn tidy_vlan(&self, mut v: Vlan) -> Vlan {
        v.name = clean(&v.name, NAME_CHARS);
        v.subnet = v
            .subnet
            .take()
            .and_then(|s| match_key(&s))
            .filter(|s| s.contains('/'));
        v
    }

    /// A new node with a name, hanging from `parent` if there is one.
    fn add(
        &mut self,
        mut node: Node,
        name: Option<String>,
        parent: Option<NodeId>,
    ) -> Result<(), EditError> {
        let name = clean_opt(name, NAME_CHARS).ok_or(EditError::BadName)?;
        if self.nodes.len() >= MOST_NODES {
            return Err(EditError::TooMany);
        }
        if let Some(p) = &parent {
            let p = self.node(p).ok_or(EditError::NoSuchNode)?;
            if !p.kind.is_parent() {
                return Err(EditError::NotAParent);
            }
            node.uplinks.push(Uplink::to(p.id.clone(), Medium::Wired));
        }
        node.name = Some(name);
        self.nodes.push(node);
        Ok(())
    }

    fn place(
        &mut self,
        id: &NodeId,
        parent: Option<NodeId>,
        label: Option<String>,
    ) -> Result<(), EditError> {
        if *id == NodeId::router() {
            return Err(EditError::IsRouter);
        }
        if let Some(p) = &parent {
            let target = self.node(p).ok_or(EditError::NoSuchNode)?;
            if !target.kind.is_parent() {
                return Err(EditError::NotAParent);
            }
            if p == id || self.is_below(p, id) {
                return Err(EditError::WouldLoop);
            }
        }
        match self.node(id) {
            Some(n) if n.alias_of.is_some() => return Err(EditError::IsMerged),
            Some(_) => {}
            None => {
                // A device that was found is entered in the file when it is first sorted.
                if id.kind() != IdKind::Mac {
                    return Err(EditError::NoSuchNode);
                }
                if parent.is_none() {
                    return Ok(());
                }
                if self.nodes.len() >= MOST_NODES {
                    return Err(EditError::TooMany);
                }
                self.nodes.push(Node::new(id.clone(), Kind::Device));
            }
        }
        let Some(node) = self.node_mut(id) else {
            return Err(EditError::NoSuchNode);
        };
        if let Some(label) = clean_opt(label, NAME_CHARS) {
            node.label_cache = Some(label);
        }
        let medium = node.uplinks.first().map(|u| u.medium).unwrap_or_default();
        let rest: Vec<Uplink> = node.uplinks.drain(..).skip(1).collect();
        node.uplinks = match parent {
            // The port and speed belonged to the old place.
            Some(p) => std::iter::once(Uplink::to(p, medium)).chain(rest).collect(),
            None => Vec::new(),
        };
        Ok(())
    }

    fn merge(&mut self, id: &NodeId, into: &NodeId) -> Result<(), EditError> {
        let a = self.node(id).ok_or(EditError::NoSuchNode)?;
        let b = self.node(into).ok_or(EditError::NoSuchNode)?;
        if a.kind != Kind::Device || b.kind != Kind::Device {
            return Err(EditError::NotADevice);
        }
        // Whatever the target is merged into, that is the device.
        let target = b.alias_of.clone().unwrap_or_else(|| into.clone());
        if target == *id {
            return Err(EditError::WouldLoop);
        }
        let others: Vec<NodeId> = self
            .nodes
            .iter()
            .filter(|n| n.alias_of.as_ref() == Some(id))
            .map(|n| n.id.clone())
            .collect();
        for n in &mut self.nodes {
            if others.contains(&n.id) {
                n.alias_of = Some(target.clone());
            }
        }
        let node = self.node_mut(id).ok_or(EditError::NoSuchNode)?;
        node.alias_of = Some(target);
        node.uplinks.clear();
        Ok(())
    }

    fn delete_hub(&mut self, id: &NodeId, orphans: Orphans) -> Result<(), EditError> {
        let hub = self.node(id).ok_or(EditError::NoSuchNode)?;
        if hub.kind == Kind::Router {
            return Err(EditError::IsRouter);
        }
        if !hub.kind.is_hub() {
            return Err(EditError::NotAHub);
        }
        let above = match orphans {
            Orphans::Parent => hub.parent().cloned(),
            Orphans::Unsorted => None,
        };
        for n in &mut self.nodes {
            for u in n.uplinks.iter_mut().filter(|u| u.parent == *id) {
                if let Some(p) = &above {
                    u.parent = p.clone();
                    u.port = None;
                    u.speed_mbps = None;
                    u.vlans.clear();
                    u.ssid = None;
                }
            }
            if above.is_none() {
                n.uplinks.retain(|u| u.parent != *id);
            }
        }
        self.nodes.retain(|n| n.id != *id);
        Ok(())
    }

    fn reset(&mut self, what: Reset) {
        match what {
            Reset::Layout => {
                for n in &mut self.nodes {
                    n.pos = None;
                    n.collapsed = false;
                }
            }
            Reset::Unsort => {
                for n in &mut self.nodes {
                    if n.kind == Kind::Device {
                        n.uplinks.clear();
                    }
                }
            }
            Reset::All => {
                self.nodes.retain(|n| n.id == NodeId::router());
                self.vlans.clear();
                if let Some(r) = self.nodes.first_mut() {
                    r.pos = None;
                }
                self.view = None;
            }
        }
    }
}

/// A site and what can be taken back and redone, as whole copies of the map: it is small.
pub struct Editor {
    pub site: Site,
    undo: Vec<(Vec<Node>, Vec<Vlan>)>,
    redo: Vec<(Vec<Node>, Vec<Vlan>)>,
}

impl Editor {
    pub fn new(site: Site) -> Self {
        Self {
            site,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    fn state(&self) -> (Vec<Node>, Vec<Vlan>) {
        (self.site.nodes.clone(), self.site.vlans.clone())
    }

    fn restore(&mut self, (nodes, vlans): (Vec<Node>, Vec<Vlan>)) {
        self.site.nodes = nodes;
        self.site.vlans = vlans;
    }

    /// An edit that changes nothing is not something to take back.
    pub fn apply(&mut self, edit: Edit) -> Result<Option<NodeId>, EditError> {
        let before = self.state();
        let made = self.site.apply(edit)?;
        if self.state() != before {
            self.undo.push(before);
            if self.undo.len() > HISTORY {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
        Ok(made)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(old) = self.undo.pop() else {
            return false;
        };
        let now = self.state();
        self.redo.push(now);
        self.restore(old);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        let now = self.state();
        self.undo.push(now);
        self.restore(next);
        true
    }
}

// ----------------------------------------------------------------- merge

/// A device the scan found.
#[derive(Clone, PartialEq, Debug)]
pub struct Seen {
    pub id: NodeId,
    pub ip: Option<u32>,
    /// The name the network gives it.
    pub name: String,
    /// "Friendly name" of the list, a name or a note. It wins over every other name.
    pub friendly: String,
    /// Never seen before it joined, and not looked at since.
    pub fresh: bool,
    /// On the network now. A device that is off is still known, so it can be sorted.
    pub online: bool,
    /// The network's gateway: it is the Router card, not a device beside it.
    pub router: bool,
}

/// One thing to show: the saved node with what the scan knows about it.
#[derive(Clone, PartialEq, Debug)]
pub struct Entry {
    pub id: NodeId,
    pub kind: Kind,
    /// The first row of its card: see `first_row`.
    pub name: String,
    /// `name` is only a stand-in because it has no name at all.
    pub placeholder: bool,
    /// The name the network gives it, which the first row may hide behind a friendly name.
    pub hostname: String,
    /// A switch or access point with an address typed in, so that it can be asked.
    pub managed: bool,
    pub ip: Option<u32>,
    /// On the network now. Only a device with a MAC can be away; the rest count as there.
    pub seen: bool,
    /// Has a place in the file.
    pub saved: bool,
    /// Found, and not sorted yet.
    pub fresh: bool,
    pub parent: Option<NodeId>,
    pub mobile: bool,
    /// Its link to what it hangs from is Wi-Fi.
    pub wifi: bool,
    /// Words the user gave it; "ignored" keeps it out of the list.
    pub tags: Vec<String>,
    pub vlan: Option<u16>,
    /// The port or kind of link to what it hangs from, such as "port 5" or "Wi-Fi".
    pub link: Option<String>,
    /// Where the user dragged it to, if they did.
    pub pos: Option<[f32; 2]>,
    /// A switch whose devices are hidden.
    pub collapsed: bool,
}

/// The tag of a device the user does not want in the list.
pub const IGNORED: &str = "ignored";

impl Entry {
    pub fn ignored(&self) -> bool {
        self.tags.iter().any(|t| t == IGNORED)
    }

    /// Its tags with "ignored" on or off.
    pub fn tags_ignoring(&self, ignore: bool) -> Vec<String> {
        let mut tags: Vec<String> = self
            .tags
            .iter()
            .filter(|t| *t != IGNORED)
            .cloned()
            .collect();
        if ignore {
            tags.push(IGNORED.to_owned());
        }
        tags
    }
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Merged {
    pub entries: Vec<Entry>,
}

impl Merged {
    /// Devices with no place yet, found now or kept from before.
    pub fn unsorted(&self) -> Vec<&Entry> {
        self.entries
            .iter()
            .filter(|e| e.kind == Kind::Device && e.parent.is_none())
            .collect()
    }

    pub fn children(&self, id: &NodeId) -> Vec<&Entry> {
        self.entries
            .iter()
            .filter(|e| e.parent.as_ref() == Some(id))
            .collect()
    }
}

/// What to put in the first row of a card, and whether that is only a stand-in.
/// The friendly name wins, then the name given on the map (a switch, a manual device), then the name
/// the network gives, then the one last seen. A device with none of them is "Unnamed device".
fn first_row(
    friendly: &str,
    given: Option<&str>,
    host: &str,
    last: Option<&str>,
    kind: Kind,
) -> (String, bool) {
    let friendly = clean(friendly, NOTE_CHARS);
    let host = clean(host, NAME_CHARS);
    let found = [Some(friendly.as_str()), given, Some(host.as_str()), last]
        .into_iter()
        .flatten()
        .find(|t| !t.is_empty());
    match (found, kind) {
        (Some(t), _) => (t.to_owned(), false),
        (None, Kind::Router) => ("Router".to_owned(), false),
        (None, Kind::Device) => ("Unnamed device".to_owned(), true),
        (None, _) => ("Unnamed".to_owned(), true),
    }
}

/// The map as it is now: the saved nodes, the devices that were found, and those two put together.
/// Another address of a device counts as that device. Nothing here is written to the file.
pub fn merge(site: &Site, found: &[Seen]) -> Merged {
    let mut now: HashMap<&NodeId, &Seen> = found.iter().map(|s| (&s.id, s)).collect();
    let mut entries = Vec::new();
    // The gateway is shown once, as the router.
    let gateway = found.iter().find(|s| s.router);
    if let Some(g) = gateway {
        now.remove(&g.id);
    }
    // What the other addresses of a device saw counts for the device, unless it was found itself.
    let mut by_alias: HashMap<&NodeId, &Seen> = HashMap::new();
    for n in site.nodes.iter().filter(|n| n.alias_of.is_some()) {
        if let (Some(target), Some(seen)) = (&n.alias_of, now.remove(&n.id)) {
            by_alias.entry(target).or_insert(seen);
        }
    }
    for n in &site.nodes {
        if n.alias_of.is_some() || gateway.is_some_and(|g| g.id == n.id) {
            continue;
        }
        let seen = match gateway {
            Some(g) if n.kind == Kind::Router => Some(g),
            _ => now.remove(&n.id).or_else(|| by_alias.get(&n.id).copied()),
        };
        let host = seen.map_or("", |s| s.name.as_str());
        let friendly = seen.map_or("", |s| s.friendly.as_str());
        let (shown, placeholder) = first_row(
            friendly,
            n.name.as_deref(),
            host,
            n.label_cache.as_deref(),
            n.kind,
        );
        let away = n.id.kind() == IdKind::Mac && !seen.is_some_and(|s| s.online);
        entries.push(Entry {
            id: n.id.clone(),
            kind: n.kind,
            name: shown,
            placeholder,
            hostname: host.to_owned(),
            managed: n.kind.is_hub() && n.address.is_some(),
            ip: seen
                .and_then(|s| s.ip)
                .or_else(|| n.address.as_deref().and_then(net::parse_ip)),
            seen: !away,
            saved: true,
            fresh: false,
            parent: n.parent().cloned(),
            mobile: n.mobile,
            wifi: n.uplinks.first().is_some_and(|u| u.medium == Medium::Wifi),
            tags: n.tags.clone(),
            vlan: n.vlan,
            link: n.uplinks.first().and_then(Uplink::text),
            pos: n.pos,
            collapsed: n.collapsed,
        });
    }
    for s in found {
        if !now.contains_key(&s.id) || s.id.kind() != IdKind::Mac {
            continue;
        }
        entries.push(Entry {
            id: s.id.clone(),
            kind: Kind::Device,
            name: first_row(&s.friendly, None, &s.name, None, Kind::Device).0,
            placeholder: first_row(&s.friendly, None, &s.name, None, Kind::Device).1,
            hostname: s.name.clone(),
            managed: false,
            ip: s.ip,
            seen: s.online,
            saved: false,
            fresh: s.fresh && s.online,
            parent: None,
            mobile: false,
            wifi: false,
            tags: Vec::new(),
            vlan: None,
            link: None,
            pos: None,
            collapsed: false,
        });
    }
    let rank = |k: Kind| match k {
        Kind::Router => 0,
        Kind::Device => 2,
        _ => 1,
    };
    entries.sort_by_key(|e| (rank(e.kind), e.name.to_lowercase(), e.id.clone()));
    Merged { entries }
}

pub mod layout;
pub mod live;
pub mod site;

// ----------------------------------------------------------- sites, files

/// A file name for a site: lower case letters, digits and dashes only, so no text a person typed is ever a path.
pub fn file_stem(name: &str) -> String {
    let mut s = String::new();
    for c in name.trim().chars().flat_map(char::to_lowercase) {
        let c = if c.is_ascii_alphanumeric() { c } else { '-' };
        if c != '-' || !(s.is_empty() || s.ends_with('-')) {
            s.push(c);
        }
        if s.len() >= STEM_CHARS {
            break;
        }
    }
    let s = s.trim_end_matches('-');
    if s.is_empty() {
        "site".to_owned()
    } else {
        s.to_owned()
    }
}

pub fn valid_stem(stem: &str) -> bool {
    !stem.is_empty()
        && stem.len() <= STEM_CHARS
        && stem
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

/// `home`, then `home-2`, `home-3`, until it is one that is not taken.
pub fn unique_stem(wanted: &str, taken: &[String]) -> String {
    let base = file_stem(wanted);
    let mut stem = base.clone();
    let mut n = 1;
    while taken.contains(&stem) {
        n += 1;
        stem = format!(
            "{}-{n}",
            base.chars().take(STEM_CHARS - 4).collect::<String>()
        );
    }
    stem
}

pub enum Loaded {
    /// Nothing saved yet.
    Missing,
    Site(Site),
    /// It could not be read at all; a copy is kept beside it.
    Damaged,
}

/// The file of one site.
pub struct SiteFile {
    path: PathBuf,
    file: JsonFile,
}

impl SiteFile {
    pub fn at(path: PathBuf) -> Self {
        Self {
            path,
            file: JsonFile::new(),
        }
    }

    /// The file of a site in the maps folder; none for a name that is not one of ours.
    pub fn named(stem: &str) -> Option<Self> {
        valid_stem(stem).then(|| {
            Self::at(
                store::maps_dir()
                    .unwrap_or_default()
                    .join(format!("{stem}.json")),
            )
        })
    }

    #[cfg(test)]
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    pub fn load(&self) -> Loaded {
        let Some(text) = self.file.load(&self.path) else {
            return Loaded::Missing;
        };
        match Site::parse(&text) {
            Some(site) => {
                // While this is a beta the format may change: the file as it was stays.
                if site.loaded_version < VERSION {
                    self.copy_to(&format!("v{}.bak", site.loaded_version), false);
                }
                Loaded::Site(site)
            }
            None => {
                self.copy_to("damaged.json", true);
                Loaded::Damaged
            }
        }
    }

    /// The map, when someone else changed the file since it was last read or written.
    #[cfg(test)]
    pub fn edited(&self) -> Option<Site> {
        self.file.edited(&self.path, Site::parse)
    }

    pub fn save(&self, site: &Site) -> std::io::Result<()> {
        self.file
            .save(&self.path, site.to_text(), |t| Site::parse(t).is_some())
    }

    /// Takes the map out of use. The file stays beside the others, under a name that isn't read.
    pub fn put_away(&self) -> std::io::Result<()> {
        std::fs::rename(&self.path, self.path.with_extension("forgotten.bak"))
    }

    /// Keeps the file as it is before a reset, in one place that the next reset replaces.
    pub fn keep_before_reset(&self) {
        self.copy_to("reset.bak", true);
    }

    fn copy_to(&self, extension: &str, replace: bool) {
        let copy = self.path.with_extension(extension);
        if replace || !copy.exists() {
            let _ = std::fs::copy(&self.path, copy);
        }
    }
}

/// Every readable site in the maps folder, by file name.
pub fn sites() -> Vec<(String, Site)> {
    let Some(dir) = store::maps_dir() else {
        return Vec::new();
    };
    let mut list: Vec<(String, Site)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let stem = path.file_stem()?.to_str()?.to_owned();
            if path.extension()? != "json" || !valid_stem(&stem) {
                return None;
            }
            let site = Site::parse(&std::fs::read_to_string(&path).ok()?)?;
            Some((stem, site))
        })
        .collect();
    list.sort_by(|a, b| a.0.cmp(&b.0));
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mac(n: u8) -> NodeId {
        NodeId::mac(&format!("02:00:00:00:00:{n:02x}")).unwrap()
    }

    fn hub(site: &mut Site, name: &str, parent: Option<NodeId>) -> NodeId {
        site.apply(Edit::AddHub {
            name: name.into(),
            kind: Kind::Switch,
            parent,
        })
        .unwrap()
        .unwrap()
    }

    fn place(site: &mut Site, id: &NodeId, parent: &NodeId) {
        site.apply(Edit::Place {
            id: id.clone(),
            parent: Some(parent.clone()),
            label: None,
        })
        .unwrap();
    }

    fn found(id: &NodeId, name: &str) -> Seen {
        Seen {
            id: id.clone(),
            ip: Some(0x0A00_0001),
            name: name.into(),
            friendly: String::new(),
            fresh: true,
            online: true,
            router: false,
        }
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("netscan-map-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn mac_addresses_compare_equal_in_any_case_and_separator() {
        let a = NodeId::mac("AA:BB:CC:DD:EE:0F").unwrap();
        assert_eq!(a, NodeId::mac("aa-bb-cc-dd-ee-0f").unwrap());
        assert_eq!(a.as_str(), "mac:aa-bb-cc-dd-ee-0f");
        assert_eq!(NodeId::parse("mac:aa:bb:cc:dd:ee:0f").unwrap(), a);
        assert!(NodeId::mac("aa-bb-cc").is_none() && NodeId::mac("zz-bb-cc-dd-ee-ff").is_none());
        assert_eq!(NodeId::from_mac(&[0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0x0F]), a);
    }

    #[test]
    fn a_random_mac_is_recognised() {
        assert!(is_random_mac("DA:A1:19:00:00:01"));
        assert!(is_random_mac("02-00-00-00-00-01"));
        assert!(!is_random_mac("00:1A:2B:3C:4D:5E"));
        assert!(!is_random_mac("nonsense"));
    }

    #[test]
    fn ids_that_are_not_ours_are_refused() {
        assert!(NodeId::parse("router").is_some());
        assert!(NodeId::parse("hub:0123abcd").is_some() && NodeId::parse("man:0123abcd").is_some());
        for bad in [
            "",
            "hub:1",
            "hub:0123ABCD",
            "hub:../../x",
            "router:1",
            "mac:1",
            "x:0123abcd",
        ] {
            assert!(NodeId::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn the_gateway_is_the_router_card_and_not_a_second_one() {
        let id = NodeId::mac("02:00:00:00:00:01").unwrap();
        let mut gateway = found(&id, "gate");
        gateway.router = true;
        let merged = merge(&Site::default(), &[gateway]);
        assert_eq!(merged.entries.len(), 1);
        let router = &merged.entries[0];
        assert_eq!((router.kind, router.name.as_str()), (Kind::Router, "gate"));
        assert!(router.ip.is_some() && router.seen);
    }

    #[test]
    fn a_new_site_has_the_router_alone() {
        let site = Site::default();
        assert_eq!(site.nodes.len(), 1);
        assert_eq!(site.nodes[0].kind, Kind::Router);
    }

    #[test]
    fn a_new_device_goes_to_uncategorised() {
        let site = Site::default();
        let a = mac(1);
        let merged = merge(&site, &[found(&a, "printer")]);
        let loose = merged.unsorted();
        assert_eq!(loose.len(), 1);
        assert!(loose[0].fresh && !loose[0].saved && loose[0].name == "printer");
        // The scan alone puts nothing in the file.
        assert_eq!(site.nodes.len(), 1);
    }

    #[test]
    fn a_categorised_device_keeps_its_parent_after_reload() {
        let mut site = Site::default();
        let s = hub(&mut site, "Office", Some(NodeId::router()));
        let a = mac(1);
        site.apply(Edit::Place {
            id: a.clone(),
            parent: Some(s.clone()),
            label: Some("printer".into()),
        })
        .unwrap();
        let back = Site::parse(&site.to_text()).unwrap();
        assert_eq!(
            back,
            Site {
                loaded_version: VERSION,
                ..site
            }
        );
        assert_eq!(back.node(&a).unwrap().parent(), Some(&s));
        let merged = merge(&back, &[]);
        let e = merged.entries.iter().find(|e| e.id == a).unwrap();
        assert!(e.saved && !e.seen && e.name == "printer");
    }

    #[test]
    fn an_unseen_device_stays_on_the_map_greyed_out() {
        let mut site = Site::default();
        let a = mac(1);
        place(&mut site, &a, &NodeId::router());
        let merged = merge(&site, &[]);
        let e = merged.entries.iter().find(|e| e.id == a).unwrap();
        assert!(!e.seen && e.parent == Some(NodeId::router()));
        assert!(e.placeholder && e.name == "Unnamed device");
    }

    #[test]
    fn your_text_wins_the_first_row_over_every_other_name() {
        let mut site = Site::default();
        let a = mac(1);
        site.apply(Edit::Place {
            id: a.clone(),
            parent: Some(NodeId::router()),
            label: Some("old".into()),
        })
        .unwrap();
        site.apply(Edit::Rename {
            id: a.clone(),
            name: Some("map name".into()),
        })
        .unwrap();
        let first = |site: &Site, host: &str, friendly: &str| {
            let seen = Seen {
                friendly: friendly.into(),
                ..found(&a, host)
            };
            let merged = merge(site, &[seen]);
            let e = merged.entries.iter().find(|e| e.id == a).unwrap().clone();
            (e.name, e.placeholder, e.hostname)
        };
        assert_eq!(
            first(&site, "host", "Kids' tablet"),
            ("Kids' tablet".into(), false, "host".into())
        );
        assert_eq!(
            first(&site, "host", "  "),
            ("map name".into(), false, "host".into())
        );
        site.apply(Edit::Rename {
            id: a.clone(),
            name: None,
        })
        .unwrap();
        assert_eq!(first(&site, "host", "").0, "host");
        assert_eq!(first(&site, "", "").0, "old");
    }

    #[test]
    fn a_device_without_any_name_gets_a_stand_in_and_a_new_one_too() {
        let site = Site::default();
        let a = mac(1);
        let merged = merge(&site, &[found(&a, "")]);
        let e = &merged.unsorted()[0].clone();
        assert!(e.placeholder && e.name == "Unnamed device");
        let seen = Seen {
            friendly: "Garage camera".into(),
            ..found(&a, "")
        };
        let merged = merge(&site, &[seen]);
        assert!(!merged.unsorted()[0].placeholder);
        assert_eq!(merged.unsorted()[0].name, "Garage camera");
    }

    #[test]
    fn a_switch_with_an_address_is_managed_and_one_without_is_not() {
        let mut site = Site::default();
        let plain = hub(&mut site, "Desk", Some(NodeId::router()));
        let smart = hub(&mut site, "Rack", Some(NodeId::router()));
        site.apply(Edit::SetAddress {
            id: smart.clone(),
            address: Some("192.168.1.2".into()),
        })
        .unwrap();
        let merged = merge(&site, &[]);
        let get = |id: &NodeId| merged.entries.iter().find(|e| e.id == *id).unwrap().clone();
        assert!(!get(&plain).managed && get(&plain).ip.is_none());
        assert!(get(&smart).managed && get(&smart).ip == net::parse_ip("192.168.1.2"));
        assert_eq!(get(&NodeId::router()).name, "Router");
    }

    #[test]
    fn a_sorted_device_is_not_new() {
        let mut site = Site::default();
        let a = mac(1);
        place(&mut site, &a, &NodeId::router());
        let merged = merge(&site, &[found(&a, "tv")]);
        let e = merged.entries.iter().find(|e| e.id == a).unwrap();
        assert!(e.seen && !e.fresh && e.saved && e.ip == Some(0x0A00_0001));
        assert!(merged.unsorted().is_empty());
    }

    #[test]
    fn moving_a_switch_under_itself_is_refused() {
        let mut site = Site::default();
        let a = hub(&mut site, "A", Some(NodeId::router()));
        let b = hub(&mut site, "B", Some(a.clone()));
        let c = hub(&mut site, "C", Some(b.clone()));
        let move_to = |site: &mut Site, id: &NodeId, to: &NodeId| {
            site.apply(Edit::Place {
                id: id.clone(),
                parent: Some(to.clone()),
                label: None,
            })
        };
        assert_eq!(move_to(&mut site, &a, &a), Err(EditError::WouldLoop));
        assert_eq!(move_to(&mut site, &a, &c), Err(EditError::WouldLoop));
        assert_eq!(move_to(&mut site, &b, &c), Err(EditError::WouldLoop));
        assert!(move_to(&mut site, &c, &a).is_ok());
        assert_eq!(site.path_to_root(&c), [a.clone(), NodeId::router()]);
    }

    #[test]
    fn a_device_cannot_be_a_parent() {
        let mut site = Site::default();
        let (a, b) = (mac(1), mac(2));
        place(&mut site, &a, &NodeId::router());
        let r = site.apply(Edit::Place {
            id: b,
            parent: Some(a),
            label: None,
        });
        assert_eq!(r, Err(EditError::NotAParent));
    }

    #[test]
    fn the_router_stays_the_root() {
        let mut site = Site::default();
        let s = hub(&mut site, "S", None);
        let r = NodeId::router();
        assert_eq!(
            site.apply(Edit::Place {
                id: r.clone(),
                parent: Some(s),
                label: None
            }),
            Err(EditError::IsRouter)
        );
        assert_eq!(
            site.apply(Edit::DeleteHub {
                id: r,
                orphans: Orphans::Unsorted
            }),
            Err(EditError::IsRouter)
        );
    }

    #[test]
    fn deleting_a_switch_sends_its_devices_to_uncategorised() {
        let mut site = Site::default();
        let s = hub(&mut site, "S", Some(NodeId::router()));
        let a = mac(1);
        place(&mut site, &a, &s);
        site.apply(Edit::DeleteHub {
            id: s.clone(),
            orphans: Orphans::Unsorted,
        })
        .unwrap();
        assert!(site.node(&s).is_none());
        let n = site.node(&a).unwrap();
        assert!(n.uplinks.is_empty());
    }

    #[test]
    fn deleting_a_switch_can_hand_its_devices_to_the_one_above() {
        let mut site = Site::default();
        let top = hub(&mut site, "Top", Some(NodeId::router()));
        let low = hub(&mut site, "Low", Some(top.clone()));
        let a = mac(1);
        place(&mut site, &a, &low);
        site.apply(Edit::DeleteHub {
            id: low,
            orphans: Orphans::Parent,
        })
        .unwrap();
        assert_eq!(site.node(&a).unwrap().parent(), Some(&top));
    }

    #[test]
    fn a_switch_needs_a_name_and_a_kind_that_is_one() {
        let mut site = Site::default();
        let bad = |name: &str, kind| Edit::AddHub {
            name: name.into(),
            kind,
            parent: None,
        };
        assert_eq!(
            site.apply(bad("  \t ", Kind::Switch)),
            Err(EditError::BadName)
        );
        assert_eq!(site.apply(bad("x", Kind::Device)), Err(EditError::NotAHub));
        assert_eq!(site.apply(bad("x", Kind::Router)), Err(EditError::NotAHub));
        assert_eq!(site.nodes.len(), 1);
    }

    #[test]
    fn a_name_is_cleaned_before_it_is_kept() {
        let mut site = Site::default();
        let s = hub(&mut site, "  Of\u{7}fice  ", None);
        assert_eq!(site.node(&s).unwrap().name.as_deref(), Some("Office"));
        let long = "x".repeat(500);
        site.apply(Edit::Rename {
            id: s.clone(),
            name: Some(long),
        })
        .unwrap();
        assert_eq!(
            site.node(&s)
                .unwrap()
                .name
                .as_ref()
                .unwrap()
                .chars()
                .count(),
            NAME_CHARS
        );
    }

    #[test]
    fn a_vlan_outside_1_to_4094_is_refused() {
        let mut site = Site::default();
        let vlan = |id| Vlan {
            id,
            name: "x".into(),
            colour: 0,
            subnet: None,
            extra: Map::new(),
        };
        assert_eq!(site.apply(Edit::AddVlan(vlan(0))), Err(EditError::BadVlan));
        assert_eq!(
            site.apply(Edit::AddVlan(vlan(4095))),
            Err(EditError::BadVlan)
        );
        assert!(site.apply(Edit::AddVlan(vlan(4094))).is_ok());
        assert_eq!(
            site.apply(Edit::AddVlan(vlan(4094))),
            Err(EditError::Duplicate)
        );
        let r = site.apply(Edit::SetVlan {
            id: NodeId::router(),
            vlan: Some(0),
        });
        assert_eq!(r, Err(EditError::BadVlan));
    }

    #[test]
    fn an_unstated_vlan_is_not_vlan_1() {
        let mut site = Site::default();
        let a = mac(1);
        place(&mut site, &a, &NodeId::router());
        assert_eq!(site.node(&a).unwrap().vlan, None);
        assert!(!site.to_text().contains("\"vlan\""));
    }

    #[test]
    fn deleting_a_vlan_clears_it_everywhere() {
        let mut site = Site::default();
        let a = mac(1);
        place(&mut site, &a, &NodeId::router());
        site.apply(Edit::AddVlan(Vlan {
            id: 20,
            name: "IoT".into(),
            colour: 2,
            subnet: None,
            extra: Map::new(),
        }))
        .unwrap();
        site.apply(Edit::SetVlan {
            id: a.clone(),
            vlan: Some(20),
        })
        .unwrap();
        site.apply(Edit::SetLink {
            id: a.clone(),
            link: Link {
                vlans: vec![20, 30],
                ..Link::default()
            },
        })
        .unwrap();
        site.apply(Edit::DeleteVlan { id: 20 }).unwrap();
        let n = site.node(&a).unwrap();
        assert!(site.vlans.is_empty() && n.vlan.is_none() && n.uplinks[0].vlans == [30]);
    }

    #[test]
    fn a_device_in_a_vlan_network_gets_a_suggestion_not_a_change() {
        let mut site = Site::default();
        site.apply(Edit::AddVlan(Vlan {
            id: 20,
            name: "IoT".into(),
            colour: 1,
            subnet: Some("192.168.20.0/24".into()),
            extra: Map::new(),
        }))
        .unwrap();
        let ip = net::parse_ip("192.168.20.44").unwrap();
        assert_eq!(site.suggested_vlan(ip), Some(20));
        assert_eq!(
            site.suggested_vlan(net::parse_ip("192.168.21.1").unwrap()),
            None
        );
        assert!(site.nodes.iter().all(|n| n.vlan.is_none()));
    }

    #[test]
    fn a_manual_device_needs_an_address_that_is_one() {
        let mut site = Site::default();
        let add = |address: Option<&str>| Edit::AddManual {
            name: "NAS".into(),
            address: address.map(str::to_owned),
            parent: None,
        };
        assert_eq!(
            site.apply(add(Some("nas.local"))),
            Err(EditError::BadAddress)
        );
        let id = site.apply(add(Some("192.168.1.9"))).unwrap().unwrap();
        assert_eq!(id.kind(), IdKind::Manual);
        let merged = merge(&site, &[]);
        let e = merged.entries.iter().find(|e| e.id == id).unwrap();
        assert!(e.seen && e.ip == net::parse_ip("192.168.1.9"));
    }

    #[test]
    fn another_address_of_a_device_counts_as_that_device() {
        let mut site = Site::default();
        let (wifi, wired) = (mac(1), mac(2));
        place(&mut site, &wired, &NodeId::router());
        place(&mut site, &wifi, &NodeId::router());
        site.apply(Edit::Merge {
            id: wifi.clone(),
            into: wired.clone(),
        })
        .unwrap();
        assert!(site.node(&wifi).unwrap().uplinks.is_empty());
        // Only the Wi-Fi address is on the network now.
        let merged = merge(&site, &[found(&wifi, "laptop")]);
        assert!(merged.entries.iter().all(|e| e.id != wifi));
        let e = merged.entries.iter().find(|e| e.id == wired).unwrap();
        assert!(e.seen && !e.fresh && e.name == "laptop");
        assert!(merged.unsorted().is_empty());
        assert_eq!(
            site.apply(Edit::Place {
                id: wifi,
                parent: Some(NodeId::router()),
                label: None
            }),
            Err(EditError::IsMerged)
        );
    }

    #[test]
    fn merging_follows_the_device_to_the_end_and_never_in_a_circle() {
        let mut site = Site::default();
        let (a, b, c) = (mac(1), mac(2), mac(3));
        for id in [&a, &b, &c] {
            place(&mut site, id, &NodeId::router());
        }
        site.apply(Edit::Merge {
            id: a.clone(),
            into: b.clone(),
        })
        .unwrap();
        site.apply(Edit::Merge {
            id: b.clone(),
            into: c.clone(),
        })
        .unwrap();
        assert_eq!(site.node(&a).unwrap().alias_of, Some(c.clone()));
        assert_eq!(site.node(&b).unwrap().alias_of, Some(c.clone()));
        assert_eq!(
            site.apply(Edit::Merge { id: c, into: a }),
            Err(EditError::WouldLoop)
        );
    }

    #[test]
    fn forgetting_a_device_frees_what_was_merged_into_it() {
        let mut site = Site::default();
        let (a, b) = (mac(1), mac(2));
        place(&mut site, &a, &NodeId::router());
        place(&mut site, &b, &NodeId::router());
        site.apply(Edit::Merge {
            id: a.clone(),
            into: b.clone(),
        })
        .unwrap();
        site.apply(Edit::Forget { id: b.clone() }).unwrap();
        assert!(site.node(&b).is_none() && site.node(&a).unwrap().alias_of.is_none());
        assert_eq!(
            site.apply(Edit::Forget {
                id: NodeId::router()
            }),
            Err(EditError::IsRouter)
        );
    }

    #[test]
    fn undo_restores_the_state_before_a_move() {
        let mut ed = Editor::new(Site::default());
        let s = ed
            .apply(Edit::AddHub {
                name: "S".into(),
                kind: Kind::Switch,
                parent: None,
            })
            .unwrap()
            .unwrap();
        let a = mac(1);
        ed.apply(Edit::Place {
            id: a.clone(),
            parent: Some(s.clone()),
            label: None,
        })
        .unwrap();
        assert!(ed.site.node(&a).is_some());
        assert!(ed.undo());
        assert!(ed.site.node(&a).is_none() && ed.site.node(&s).is_some());
        assert!(ed.redo());
        assert_eq!(ed.site.node(&a).unwrap().parent(), Some(&s));
        assert!(ed.undo() && ed.undo() && !ed.undo());
        assert_eq!(ed.site.nodes.len(), 1);
    }

    #[test]
    fn an_edit_that_changes_nothing_is_not_kept_for_undo() {
        let mut ed = Editor::new(Site::default());
        let a = mac(1);
        // Not sorted and not in the file: nothing to do.
        ed.apply(Edit::Place {
            id: a,
            parent: None,
            label: None,
        })
        .unwrap();
        assert!(!ed.can_undo());
        let r = ed.apply(Edit::SetVlan {
            id: NodeId::router(),
            vlan: Some(0),
        });
        assert!(r.is_err() && !ed.can_undo());
    }

    #[test]
    fn a_failed_edit_leaves_the_map_as_it_was() {
        let mut ed = Editor::new(Site::default());
        let a = hub_in(&mut ed, "A");
        let before = ed.site.clone();
        assert!(
            ed.apply(Edit::Place {
                id: a.clone(),
                parent: Some(a),
                label: None
            })
            .is_err()
        );
        assert_eq!(ed.site, before);
    }

    fn hub_in(ed: &mut Editor, name: &str) -> NodeId {
        ed.apply(Edit::AddHub {
            name: name.into(),
            kind: Kind::Ap,
            parent: Some(NodeId::router()),
        })
        .unwrap()
        .unwrap()
    }

    #[test]
    fn a_damaged_node_does_not_stop_the_file_loading() {
        let text = r#"{
            "version": 1,
            "nodes": [
                {"id": "router", "kind": "router"},
                {"id": "mac:aa-bb-cc-dd-ee-01", "kind": "device", "name": "tv", "uplinks": [{"parent": "router"}]},
                {"id": 7, "kind": "device"},
                {"id": "hub:0123abcd", "kind": "device"}
            ]
        }"#;
        let site = Site::parse(text).unwrap();
        assert_eq!(site.nodes.len(), 2);
        assert_eq!(site.quarantine.len(), 2);
        assert!(site.quarantine.iter().all(|q| q.list == "nodes"));
        // Set aside, not thrown away: still in what is written back.
        let back = Site::parse(&site.to_text()).unwrap();
        assert_eq!(back.quarantine.len(), 2);
        assert!(site.to_text().contains("\"id\": 7"));
    }

    #[test]
    fn a_text_that_is_not_a_map_is_not_read() {
        for bad in ["", "[1]", "null", "{\"nodes\": [", "plain"] {
            assert!(Site::parse(bad).is_none(), "{bad}");
        }
        assert!(Site::parse("{}").is_some());
    }

    #[test]
    fn an_older_file_version_still_loads() {
        let site = Site::parse(r#"{"version": 1, "name": "Home"}"#).unwrap();
        assert_eq!(site.loaded_version, 1);
        assert_eq!(site.nodes.len(), 1);
        let none = Site::parse(r#"{"name": "Home"}"#).unwrap();
        assert_eq!(none.loaded_version, 1);
    }

    #[test]
    fn a_newer_file_keeps_its_version_and_what_this_one_does_not_know() {
        let text = r#"{
            "version": 9, "future": {"a": [1, 2]},
            "nodes": [
                {"id": "router", "kind": "router", "colour": "red"},
                {"id": "hub:0123abcd", "kind": "switch", "name": "S", "ports": 24,
                 "uplinks": [{"parent": "router", "duplex": "full"}]}
            ],
            "vlans": [{"id": 10, "name": "Home", "mtu": 1500}]
        }"#;
        let site = Site::parse(text).unwrap();
        assert_eq!(site.version, 9);
        let back: Value = serde_json::from_str(&site.to_text()).unwrap();
        assert_eq!(back["future"]["a"][1], 2);
        assert_eq!(back["nodes"][0]["colour"], "red");
        assert_eq!(back["nodes"][1]["ports"], 24);
        assert_eq!(back["nodes"][1]["uplinks"][0]["duplex"], "full");
        assert_eq!(back["vlans"][0]["mtu"], 1500);
    }

    #[test]
    fn a_file_with_a_loop_or_a_missing_parent_is_made_sound() {
        let text = r#"{"nodes": [
            {"id": "hub:00000001", "kind": "switch", "name": "A", "uplinks": [{"parent": "hub:00000002"}]},
            {"id": "hub:00000002", "kind": "switch", "name": "B", "uplinks": [{"parent": "hub:00000001"}]},
            {"id": "hub:00000003", "kind": "switch", "name": "C", "uplinks": [{"parent": "hub:0000ffff"}]},
            {"id": "mac:aa-bb-cc-dd-ee-01", "kind": "device", "uplinks": [{"parent": "mac:aa-bb-cc-dd-ee-02"}]},
            {"id": "mac:aa-bb-cc-dd-ee-02", "kind": "device"},
            {"id": "router", "kind": "router", "uplinks": [{"parent": "hub:00000001"}]}
        ]}"#;
        let site = Site::parse(text).unwrap();
        for n in &site.nodes {
            assert!(
                site.path_to_root(&n.id).len() <= site.nodes.len(),
                "{:?}",
                n.id
            );
        }
        let router = site.node(&NodeId::router()).unwrap();
        assert!(router.uplinks.is_empty());
        let c = site.node(&NodeId::parse("hub:00000003").unwrap()).unwrap();
        assert!(c.uplinks.is_empty());
        assert!(site.node(&mac_id("01")).unwrap().uplinks.is_empty());
        let (a, b) = (
            site.node(&NodeId::parse("hub:00000001").unwrap()).unwrap(),
            site.node(&NodeId::parse("hub:00000002").unwrap()).unwrap(),
        );
        assert!(a.uplinks.is_empty() || b.uplinks.is_empty());
    }

    fn mac_id(last: &str) -> NodeId {
        NodeId::mac(&format!("aa-bb-cc-dd-ee-{last}")).unwrap()
    }

    #[test]
    fn a_file_without_a_router_gets_one_and_two_are_not_kept() {
        let none = Site::parse(r#"{"nodes": []}"#).unwrap();
        assert_eq!(none.nodes[0].id, NodeId::router());
        let two = Site::parse(
            r#"{"nodes": [{"id": "router", "kind": "router"}, {"id": "router", "kind": "router", "name": "x"}]}"#,
        )
        .unwrap();
        assert_eq!(two.nodes.len(), 1);
        assert_eq!(two.quarantine.len(), 1);
    }

    #[test]
    fn values_out_of_range_in_a_file_are_brought_back() {
        let text = r#"{"nodes": [{"id": "router", "kind": "router"},
            {"id": "mac:aa-bb-cc-dd-ee-01", "kind": "device", "vlan": 9000, "address": "not an ip",
             "mac": "zz", "name": "  tv\u0007 ", "pos": [1.5, 2], "tags": ["a", "a", " ", "b"]}],
            "vlans": [{"id": 0}, {"id": 5, "subnet": "nonsense"}, {"id": 5}],
            "match": ["AA:BB:CC:DD:EE:01", "192.168.1.77/24", "nonsense"]}"#;
        let site = Site::parse(text).unwrap();
        let n = site.node(&mac_id("01")).unwrap();
        assert_eq!(
            (n.vlan, n.address.clone(), n.pos),
            (None, None, Some([1.5, 2.0]))
        );
        assert_eq!(n.mac.as_deref(), Some("aa-bb-cc-dd-ee-01"));
        assert_eq!(n.name.as_deref(), Some("tv"));
        assert_eq!(n.tags, ["a", "b"]);
        assert_eq!(site.vlans.len(), 1);
        assert_eq!(site.vlans[0].subnet, None);
        assert_eq!(site.quarantine.len(), 2);
        assert_eq!(site.matches, ["aa-bb-cc-dd-ee-01", "192.168.1.0/24"]);
    }

    #[test]
    fn too_many_nodes_in_a_file_are_set_aside() {
        let mut nodes = vec![r#"{"id": "router", "kind": "router"}"#.to_owned()];
        for i in 0..MOST_NODES + 5 {
            nodes.push(format!(
                r#"{{"id": "mac:00-00-00-00-{:02x}-{:02x}", "kind": "device"}}"#,
                i / 256,
                i % 256
            ));
        }
        let site = Site::parse(&format!(r#"{{"nodes": [{}]}}"#, nodes.join(","))).unwrap();
        assert_eq!(site.nodes.len(), MOST_NODES);
        assert_eq!(site.quarantine.len(), 6);
    }

    #[test]
    fn a_map_can_be_renamed_but_not_to_nothing() {
        let mut site = Site::default();
        let name = |n: &str| Edit::RenameSite { name: n.into() };
        assert!(site.apply(name("  Office  ")).is_ok());
        assert_eq!(site.name, "Office");
        assert!(site.apply(name("   ")).is_err());
        assert_eq!(site.name, "Office");
    }

    #[test]
    fn a_file_name_never_holds_more_than_letters_digits_and_dashes() {
        assert_eq!(file_stem("Home / Office"), "home-office");
        assert_eq!(file_stem("..\\..\\Windows"), "windows");
        assert_eq!(file_stem("  "), "site");
        assert!(valid_stem(&file_stem(&"ÃƒÂ©".repeat(300))));
        for bad in ["", "a.b", "../x", "A", "a b", &"a".repeat(41)] {
            assert!(!valid_stem(bad), "{bad}");
        }
        assert_eq!(
            unique_stem("Home", &["home".into(), "home-2".into()]),
            "home-3"
        );
        assert!(SiteFile::named("../x").is_none());
    }

    #[test]
    fn settings_are_brought_into_range() {
        let mut c = Config {
            map_ping_secs: 0,
            map_ping_background_secs: 999_999,
            map_ping_misses: 99,
            map_collapse_over: 1,
            map_last_site: "../../Windows".into(),
            map_view: "sideways".into(),
            ..Config::default()
        };
        tidy_settings(&mut c);
        assert_eq!(
            (
                c.map_ping_secs,
                c.map_ping_background_secs,
                c.map_ping_misses,
                c.map_collapse_over
            ),
            (1, 3600, 10, 3)
        );
        assert!(c.map_last_site.is_empty());
        assert_eq!(c.map_view, "star");
        let usual = Config::default();
        assert_eq!(usual.map_ping_secs, PING_SECS_USUAL);
        assert!(!usual.map_group_vlans && usual.map_color_vlans);
    }

    #[test]
    fn expand_all_shows_every_branch_and_is_one_step_to_undo() {
        let mut editor = Editor::new(Site::default());
        let hubs: Vec<NodeId> = ["A", "B"]
            .iter()
            .map(|n| hub(&mut editor.site, n, Some(NodeId::router())))
            .collect();
        for id in &hubs {
            let edit = Edit::SetCollapsed {
                id: id.clone(),
                collapsed: true,
            };
            editor.apply(edit).unwrap();
        }
        let collapsed = |e: &Editor| e.site.nodes.iter().filter(|n| n.collapsed).count();
        editor.apply(Edit::ExpandAll).unwrap();
        assert_eq!(collapsed(&editor), 0);
        assert!(editor.undo());
        assert_eq!(collapsed(&editor), 2);
    }

    #[test]
    fn resets_go_as_far_as_they_say() {
        let mut site = Site::default();
        let s = hub(&mut site, "S", Some(NodeId::router()));
        let a = mac(1);
        place(&mut site, &a, &s);
        site.apply(Edit::SetPos {
            id: s.clone(),
            pos: Some([1.0, 2.0]),
        })
        .unwrap();
        site.apply(Edit::SetCollapsed {
            id: s.clone(),
            collapsed: true,
        })
        .unwrap();
        site.apply(Edit::Reset(Reset::Layout)).unwrap();
        assert!(site.node(&s).unwrap().pos.is_none() && !site.node(&s).unwrap().collapsed);
        assert_eq!(site.node(&a).unwrap().parent(), Some(&s));
        site.apply(Edit::Reset(Reset::Unsort)).unwrap();
        assert!(site.node(&a).unwrap().uplinks.is_empty() && site.node(&s).is_some());
        site.apply(Edit::Reset(Reset::All)).unwrap();
        assert_eq!(site.nodes.len(), 1);
    }

    #[test]
    fn what_the_user_set_aside_survives_a_reset_of_everything() {
        let mut site = Site::parse(r#"{"nodes": [{"id": 3}]}"#).unwrap();
        site.apply(Edit::Reset(Reset::All)).unwrap();
        assert_eq!(site.quarantine.len(), 1);
    }

    #[test]
    fn the_file_is_kept_when_the_format_changes_and_before_a_reset() {
        let d = temp("backups");
        let path = d.join("home.json");
        std::fs::write(&path, r#"{"version": 0, "name": "Old"}"#).unwrap();
        let file = SiteFile::at(path.clone());
        let Loaded::Site(site) = file.load() else {
            panic!("not read")
        };
        assert_eq!(site.loaded_version, 1);
        // Same version: nothing to keep.
        assert!(!d.join("home.v1.bak").exists());
        let text = r#"{"name": "Old"}"#;
        std::fs::write(&path, text).unwrap();
        file.keep_before_reset();
        assert_eq!(
            std::fs::read_to_string(d.join("home.reset.bak")).unwrap(),
            text
        );
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_site_is_saved_and_read_back_and_outside_edits_are_not_overwritten() {
        let d = temp("saving");
        let file = SiteFile::at(d.join("maps").join("home.json"));
        assert!(matches!(file.load(), Loaded::Missing));
        let mut site = Site {
            name: "Home".into(),
            ..Site::default()
        };
        let s = hub(&mut site, "Office", None);
        file.save(&site).unwrap();
        assert!(file.edited().is_none());
        let again = SiteFile::at(file.path().to_owned());
        let Loaded::Site(back) = again.load() else {
            panic!("not read")
        };
        assert!(back.node(&s).is_some());
        // Someone edits the file; the next save of this program leaves that alone.
        let theirs = back.to_text().replace("Office", "Their office");
        std::fs::write(file.path(), &theirs).unwrap();
        site.name = "Mine".into();
        file.save(&site).unwrap();
        assert_eq!(std::fs::read_to_string(file.path()).unwrap(), theirs);
        let seen = file.edited().unwrap();
        assert_eq!(seen.node(&s).unwrap().name.as_deref(), Some("Their office"));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_damaged_file_is_kept_beside_the_new_one() {
        let d = temp("damaged");
        let path = d.join("home.json");
        std::fs::write(&path, "{ not json").unwrap();
        let file = SiteFile::at(path.clone());
        assert!(matches!(file.load(), Loaded::Damaged));
        file.save(&Site::default()).unwrap();
        assert_eq!(
            std::fs::read_to_string(d.join("home.damaged.json")).unwrap(),
            "{ not json"
        );
        assert!(Site::parse(&std::fs::read_to_string(&path).unwrap()).is_some());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_device_that_is_off_is_still_listed_to_be_sorted() {
        let site = Site::default();
        let mut gone = found(&NodeId::mac("02:00:00:00:00:09").unwrap(), "attic");
        gone.online = false;
        let merged = merge(&site, &[gone]);
        let list = merged.unsorted();
        assert_eq!(list.len(), 1);
        assert!(!list[0].seen);
    }

    #[test]
    fn the_same_children_come_in_the_same_order() {
        let mut site = Site::default();
        let s = hub(&mut site, "S", None);
        for (n, name) in [(3u8, "b"), (1, "A"), (2, "")] {
            let id = mac(n);
            place(&mut site, &id, &s);
            if !name.is_empty() {
                site.apply(Edit::Rename {
                    id,
                    name: Some(name.into()),
                })
                .unwrap();
            }
        }
        let order: Vec<String> = site
            .children(&s)
            .iter()
            .map(|n| n.id.as_str().to_owned())
            .collect();
        assert_eq!(
            order,
            [
                "mac:02-00-00-00-00-02",
                "mac:02-00-00-00-00-01",
                "mac:02-00-00-00-00-03"
            ]
        );
    }
}
