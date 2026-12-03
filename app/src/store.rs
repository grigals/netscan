//! Settings and the remembered devices.

use crate::net::{self, Mac};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Col {
    Ip,
    Name,
    Mac,
    Company,
    Info,
    User,
    First,
    Last,
    Count,
    Active,
    Ping,
    Reliability,
    History,
}

impl Col {
    /// In the order of the enum: a column's number is its place here.
    pub const ALL: [Col; 13] = [
        Col::Ip,
        Col::Name,
        Col::Mac,
        Col::Company,
        Col::Info,
        Col::User,
        Col::First,
        Col::Last,
        Col::Count,
        Col::Active,
        Col::Ping,
        Col::Reliability,
        Col::History,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Col::Ip => "IP Address",
            Col::Name => "Device Name",
            Col::Mac => "MAC Address",
            Col::Company => "Network Adapter Company",
            Col::Info => "Device Information",
            Col::User => "User Text",
            Col::First => "First Detected On",
            Col::Last => "Last Detected On",
            Col::Count => "Detection Count",
            Col::Active => "Active",
            Col::Ping => "Ping",
            Col::Reliability => "Reliability",
            Col::History => "History",
        }
    }

    pub fn default_width(self) -> f32 {
        match self {
            Col::Ip => 146.0,
            Col::Name => 140.0,
            Col::Mac => 128.0,
            Col::Company => 190.0,
            Col::Info => 130.0,
            Col::User => 90.0,
            Col::First | Col::Last => 134.0,
            Col::Count => 102.0,
            Col::Active => 56.0,
            Col::Ping => 64.0,
            Col::Reliability => 80.0,
            Col::History => 98.0,
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ColumnSetup {
    pub col: Col,
    pub shown: bool,
    pub width: f32,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub adapter: String,
    pub custom_range: bool,
    pub range_from: String,
    pub range_to: String,
    pub scan_on_start: bool,
    pub background: bool,
    pub interval_secs: u32,
    pub beep_new: bool,
    pub beep_gone: bool,
    pub balloon_new: bool,
    pub balloon_gone: bool,
    pub tray: bool,
    pub auto_update: bool,
    /// Sounds and tray messages only for the devices in `watch`.
    pub watch_only: bool,
    /// Only when a device joins that was never seen before. With `watch_only`, both kinds.
    pub new_only: bool,
    /// MAC or IP addresses.
    pub watch: Vec<String>,
    pub command_new: String,
    pub command_gone: String,
    pub grid_lines: bool,
    pub shade_rows: bool,
    pub only_active: bool,
    /// The desktop shows through the window, `see_through` percent of it.
    pub glass: bool,
    pub see_through: u8,
    pub columns: Vec<ColumnSetup>,
    pub sort: Col,
    pub sort_desc: bool,
    pub window: [f32; 2],
}

impl Default for Config {
    fn default() -> Self {
        Self {
            adapter: String::new(),
            custom_range: false,
            range_from: String::new(),
            range_to: String::new(),
            scan_on_start: true,
            background: true,
            interval_secs: 30,
            beep_new: false,
            beep_gone: false,
            balloon_new: false,
            balloon_gone: false,
            tray: false,
            auto_update: true,
            watch_only: false,
            new_only: false,
            watch: Vec::new(),
            command_new: String::new(),
            command_gone: String::new(),
            grid_lines: true,
            shade_rows: false,
            only_active: false,
            glass: false,
            see_through: 50,
            columns: default_columns(),
            sort: Col::Ip,
            sort_desc: false,
            window: [1230.0, 600.0],
        }
    }
}

impl Config {
    /// Is anything announced at all?
    pub fn alerts_on(&self) -> bool {
        self.beep_new || self.beep_gone || self.balloon_new || self.balloon_gone
    }
}

pub fn default_columns() -> Vec<ColumnSetup> {
    let mut order = Col::ALL.to_vec();
    // The connection is shown right after the maker.
    let tail = order.split_off(Col::Ping as usize);
    order.splice(Col::Info as usize..Col::Info as usize, tail);
    order.into_iter().map(|col| ColumnSetup { col, shown: true, width: col.default_width() }).collect()
}

/// The one way an address is written in the watch list.
pub fn watch_entry(s: &str) -> Option<String> {
    let s = s.trim();
    net::parse_ip(s).map(net::ip_str).or_else(|| net::parse_mac(&s.replace(':', "-")).map(|m| net::mac_str(&m)))
}

pub fn watches_mac(list: &[String], mac: &Mac) -> bool {
    list.contains(&net::mac_str(mac))
}

/// Watched by its MAC or by its IP address.
pub fn watches(list: &[String], d: &Device) -> bool {
    watches_mac(list, &d.mac) || watches_ip(list, d.ip)
}

/// Starts or stops watching a device; true when it is watched now.
pub fn toggle_watch(list: &mut Vec<String>, d: &Device) -> bool {
    let (mac, ip) = (net::mac_str(&d.mac), net::ip_str(d.ip));
    let on = !watches(list, d);
    list.retain(|a| *a != mac && *a != ip);
    if on {
        list.push(mac);
    }
    on
}

pub fn watches_ip(list: &[String], ip: u32) -> bool {
    list.contains(&net::ip_str(ip))
}

/// How a device did in one finished scan.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sample {
    Miss,
    /// Here, but it did not answer the echo request.
    Here,
    /// Answered after this many milliseconds.
    Ping(u32),
}

/// Scans a device is judged by.
pub const HISTORY: usize = 20;
const ENOUGH: usize = 5;
const STEADY_PERCENT: usize = 90;

#[derive(Clone, Debug)]
pub struct Device {
    pub mac: Mac,
    pub ip: u32,
    pub name: String,
    pub info: String,
    pub user: String,
    pub first: u64,
    pub last: u64,
    pub count: u32,
    pub active: bool,
    /// Number of the scan that saw it last; 0 = not in this session.
    pub seen: u64,
    /// Number of the scan it was asked for its name; 0 = never.
    pub asked: u64,
    /// Never seen before it joined, and not looked at since.
    pub fresh: bool,
    pub is_self: bool,
    pub is_router: bool,
    /// Answer time in the scan that is running.
    pub rtt: Option<u32>,
    /// Finished scans in a row that did not see it.
    pub missed: u32,
    /// Oldest first; only this session.
    pub history: Vec<Sample>,
}

impl Device {
    pub fn key(&self) -> (Mac, u32) {
        (self.mac, self.ip)
    }

    pub fn reliability(&self) -> Option<usize> {
        let n = self.history.len();
        (n > 0).then(|| self.history.iter().filter(|s| **s != Sample::Miss).count() * 100 / n)
    }

    /// Here, but it keeps missing scans.
    pub fn unstable(&self) -> bool {
        self.active && self.history.len() >= ENOUGH && self.reliability().is_some_and(|p| p < STEADY_PERCENT)
    }

    /// Answer times, fastest first.
    pub fn pings(&self) -> Vec<u32> {
        let mut v: Vec<u32> = self.history.iter().filter_map(|s| if let Sample::Ping(ms) = s { Some(*ms) } else { None }).collect();
        v.sort_unstable();
        v
    }

    pub fn last_ping(&self) -> Option<u32> {
        if let Some(Sample::Ping(ms)) = self.history.last() { Some(*ms) } else { None }
    }

    pub fn push_sample(&mut self, s: Sample) {
        if self.history.len() >= HISTORY {
            self.history.remove(0);
        }
        self.history.push(s);
    }

    pub fn information(&self) -> String {
        let role = match (self.is_self, self.is_router) {
            (true, _) => "Your Computer",
            (_, true) => "Your Router",
            _ => "",
        };
        match (role.is_empty(), self.info.is_empty()) {
            (true, _) => self.info.clone(),
            (_, true) => role.to_owned(),
            _ => format!("{role} - {}", self.info),
        }
    }

    pub fn cell(&self, col: Col) -> String {
        match col {
            Col::Ip => net::ip_str(self.ip),
            Col::Name => self.name.clone(),
            Col::Mac => net::mac_str(&self.mac),
            Col::Company => net::vendor(&self.mac).to_owned(),
            Col::Info => self.information(),
            Col::User => self.user.clone(),
            Col::First => crate::win::format_time(self.first),
            Col::Last => crate::win::format_time(self.last),
            Col::Count => self.count.to_string(),
            Col::Active => if self.active { "Yes" } else { "No" }.to_owned(),
            Col::Ping => match self.history.last() {
                Some(Sample::Ping(0)) => "<1 ms".to_owned(),
                Some(Sample::Ping(ms)) => format!("{ms} ms"),
                // Not a plain "-": spreadsheets take that for a formula.
                Some(Sample::Here) => "\u{2013}".to_owned(),
                _ => String::new(),
            },
            Col::Reliability => self.reliability().map_or(String::new(), |p| format!("{p}%")),
            Col::History => self.history.iter().map(|s| if *s == Sample::Miss { '.' } else { '#' }).collect(),
        }
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Saved {
    mac: String,
    ip: String,
    name: String,
    info: String,
    user: String,
    first: u64,
    last: u64,
    count: u32,
    fresh: bool,
}

fn dir() -> Option<PathBuf> {
    static MOVED: std::sync::Once = std::sync::Once::new();
    let base = PathBuf::from(std::env::var_os("APPDATA")?);
    let d = base.join("NetScan");
    MOVED.call_once(|| adopt(&base.join("NetScanRust"), &d));
    Some(d)
}

/// Takes over the files saved under the program's earlier name; the originals stay.
fn adopt(old: &std::path::Path, new: &std::path::Path) {
    if new.exists() || !old.exists() || std::fs::create_dir_all(new).is_err() {
        return;
    }
    for name in ["settings.json", "devices.json"] {
        let _ = std::fs::copy(old.join(name), new.join(name));
    }
}

fn write(name: &str, text: String) -> std::io::Result<()> {
    let Some(d) = dir() else { return Ok(()) };
    std::fs::create_dir_all(&d)?;
    // Written next to it first, so a crash never leaves half a file.
    let tmp = d.join(format!("{name}.new"));
    std::fs::write(&tmp, text)?;
    std::fs::rename(tmp, d.join(name))
}

pub fn load_config() -> Config {
    let mut c: Config = dir()
        .and_then(|d| std::fs::read_to_string(d.join("settings.json")).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    // Every column exactly once, whatever the file says.
    let mut seen = Vec::new();
    c.columns.retain(|s| {
        let first = !seen.contains(&s.col);
        seen.push(s.col);
        first
    });
    for (i, d) in default_columns().into_iter().enumerate() {
        if !seen.contains(&d.col) {
            c.columns.insert(i.min(c.columns.len()), d);
        }
    }
    for s in &mut c.columns {
        // The old width had no room for the star.
        if s.col == Col::Ip && s.width == 118.0 {
            s.width = s.col.default_width();
        }
        s.width = if s.width.is_finite() { s.width.clamp(24.0, 1200.0) } else { s.col.default_width() };
    }
    if !c.columns.iter().any(|s| s.shown) {
        c.columns = default_columns();
    }
    let mut watch: Vec<String> = Vec::new();
    for w in c.watch.iter().filter_map(|w| watch_entry(w)) {
        if !watch.contains(&w) {
            watch.push(w);
        }
    }
    c.watch = watch;
    c.see_through = c.see_through.min(80);
    c.interval_secs = c.interval_secs.clamp(5, 86_400);
    for v in &mut c.window {
        *v = if v.is_finite() { v.clamp(300.0, 6000.0) } else { 800.0 };
    }
    c
}

pub fn save_config(c: &Config) -> std::io::Result<()> {
    write("settings.json", serde_json::to_string_pretty(c).unwrap_or_default())
}

pub fn load_devices() -> Vec<Device> {
    let list: Vec<Saved> = dir()
        .and_then(|d| std::fs::read_to_string(d.join("devices.json")).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    list.into_iter()
        .filter_map(|s| {
            Some(Device {
                mac: net::parse_mac(&s.mac)?,
                ip: net::parse_ip(&s.ip)?,
                name: s.name,
                info: s.info,
                user: s.user,
                first: s.first,
                last: s.last,
                count: s.count,
                active: false,
                seen: 0,
                asked: 0,
                fresh: s.fresh,
                is_self: false,
                is_router: false,
                rtt: None,
                missed: 0,
                history: Vec::new(),
            })
        })
        .collect()
}

pub fn save_devices(list: &[Device]) -> std::io::Result<()> {
    let v: Vec<Saved> = list
        .iter()
        .map(|d| Saved {
            mac: net::mac_str(&d.mac),
            ip: net::ip_str(d.ip),
            name: d.name.clone(),
            info: d.info.clone(),
            user: d.user.clone(),
            first: d.first,
            last: d.last,
            count: d.count,
            fresh: d.fresh,
        })
        .collect();
    write("devices.json", serde_json::to_string(&v).unwrap_or_default())
}
