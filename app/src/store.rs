//! Settings and the remembered devices.

use crate::net::{self, Mac};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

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
    Tags,
}

impl Col {
    /// In the order of the enum: a column's number is its place here.
    pub const ALL: [Col; 14] = [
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
        Col::Tags,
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
            Col::Tags => "Tags",
        }
    }

    pub fn default_width(self) -> f32 {
        match self {
            Col::Ip => 176.0,
            Col::Name => 140.0,
            Col::Mac => 160.0,
            Col::Company => 190.0,
            Col::Info => 130.0,
            Col::User => 90.0,
            Col::First | Col::Last => 134.0,
            Col::Count => 102.0,
            Col::Active => 56.0,
            Col::Ping => 64.0,
            Col::Reliability => 80.0,
            Col::History => 98.0,
            Col::Tags => 150.0,
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ColumnSetup {
    pub col: Col,
    pub shown: bool,
    pub width: f32,
}

/// Of the list, as it is at first and as it can be.
pub const TEXT_SIZE: f32 = 14.0;
pub const TEXT_SIZES: std::ops::RangeInclusive<f32> = 10.0..=20.0;

/// How large everything can be, in percent.
pub const SIZES: std::ops::RangeInclusive<u16> = 80..=150;

/// What shows through the window. Files of older versions hold true or false here.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Glass {
    Acrylic,
    Mica,
    Deep,
    Off,
}

/// Light or dark.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    System,
    Light,
    Dark,
}

/// A network found beyond this computer's own, as kept in the settings.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct NetworkSetup {
    /// Such as "192.168.40.0/24".
    pub network: String,
    /// The router that answered for it, or that the routing table names.
    pub router: String,
    /// The routing table names it; otherwise its size is a guess.
    pub from_routes: bool,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub adapter: String,
    pub custom_range: bool,
    pub range_from: String,
    pub range_to: String,
    /// Looks for networks beyond this computer's own.
    pub other_networks: bool,
    /// What the last look found.
    pub networks: Vec<NetworkSetup>,
    pub scan_on_start: bool,
    pub background: bool,
    pub interval_secs: u32,
    pub beep_new: bool,
    pub beep_gone: bool,
    pub balloon_new: bool,
    pub balloon_gone: bool,
    pub tray: bool,
    /// Opens hidden in the tray; needs `tray`.
    pub start_in_tray: bool,
    pub auto_update: bool,
    /// Also pre-releases.
    pub test_versions: bool,
    /// Sounds and tray messages only for the devices in `watch`.
    pub watch_only: bool,
    /// Only when a device joins that was never seen before. With `watch_only`, both kinds.
    pub new_only: bool,
    /// MAC or IP addresses.
    pub watch: Vec<String>,
    /// The user's own tags and the devices that carry them.
    pub tags: Vec<crate::tags::Tag>,
    /// Issues the user knows about and leaves as they are.
    pub accepted: Vec<crate::problems::Accepted>,
    /// The user name each device was last opened with over SSH.
    pub ssh_users: Vec<crate::ssh::SshUser>,
    pub command_new: String,
    pub command_gone: String,
    /// The activity log: written at all, and for which devices.
    pub log_on: bool,
    pub log_all: bool,
    pub log_watched: bool,
    /// Devices still listed as new.
    pub log_new: bool,
    /// Devices whose own text or name has one of these words, such as "#iot, printer".
    pub log_tags: String,
    /// Devices whose own text or name has one of these words are never logged.
    pub log_skip: String,
    /// Days kept; 0 keeps everything.
    pub log_days: u32,
    /// The log stops when its files take this much.
    pub log_max_mb: u32,
    /// Tests the internet speed for the log; off unless asked for, since it sends data out.
    pub speed_test: bool,
    pub speed_minutes: u32,
    /// Map Builder: seconds between pings of the devices in view, while Live is on.
    pub map_ping_secs: u32,
    /// Map Builder: seconds between pings of the others; 0 leaves them alone.
    pub map_ping_background_secs: u32,
    /// Map Builder: pings in a row that go unanswered before a device counts as down.
    pub map_ping_misses: u32,
    /// Map Builder: a switch with more devices than this starts out collapsed.
    pub map_collapse_over: u32,
    /// Map Builder: what a card shows besides its name (`map::CARD_FIELDS`).
    pub map_card_fields: Vec<String>,
    pub map_color_vlans: bool,
    pub map_group_vlans: bool,
    /// Map Builder: devices not seen right now stay on the map, greyed.
    pub map_show_unseen: bool,
    /// Map Builder: cards show the tags of their device.
    pub map_show_tags: bool,
    /// File name (without .json) of the site shown last.
    pub map_last_site: String,
    /// How the map was laid out last: `star`, `down` or `across`.
    pub map_view: String,
    pub grid_lines: bool,
    pub shade_rows: bool,
    pub only_active: bool,
    /// Low rows, so more of them fit.
    pub compact: bool,
    /// Of the list.
    pub text_size: f32,
    pub glass: Glass,
    /// 0 is the clearest glass, 100 nearly solid.
    pub tint: u8,
    /// Such as "#5B8CFF".
    pub accent: String,
    pub theme: Theme,
    /// Of everything in the window, in percent.
    pub size: u16,
    pub status_bar: bool,
    /// The side list shows only its icons.
    pub side_small: bool,
    /// The small window in a corner, and where it is.
    pub mini: bool,
    pub mini_at: Option<[f32; 2]>,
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
            other_networks: false,
            networks: Vec::new(),
            scan_on_start: true,
            background: true,
            interval_secs: 30,
            beep_new: false,
            beep_gone: false,
            balloon_new: false,
            balloon_gone: false,
            tray: false,
            start_in_tray: false,
            auto_update: true,
            test_versions: false,
            watch_only: false,
            new_only: false,
            watch: Vec::new(),
            tags: Vec::new(),
            accepted: Vec::new(),
            ssh_users: Vec::new(),
            command_new: String::new(),
            command_gone: String::new(),
            log_on: true,
            log_all: false,
            log_watched: true,
            log_new: true,
            log_tags: String::new(),
            log_skip: String::new(),
            log_days: 30,
            log_max_mb: 100,
            speed_test: false,
            speed_minutes: 60,
            map_ping_secs: crate::map::PING_SECS_USUAL,
            map_ping_background_secs: crate::map::PING_BACKGROUND_SECS_USUAL,
            map_ping_misses: crate::map::PING_MISSES_USUAL,
            map_collapse_over: crate::map::COLLAPSE_OVER_USUAL,
            map_card_fields: crate::map::card_fields_usual(),
            map_color_vlans: true,
            map_group_vlans: false,
            map_show_unseen: true,
            map_show_tags: true,
            map_last_site: String::new(),
            map_view: "star".to_owned(),
            grid_lines: false,
            shade_rows: false,
            only_active: false,
            compact: false,
            text_size: TEXT_SIZE,
            glass: Glass::Acrylic,
            tint: 42,
            accent: "#5B8CFF".to_owned(),
            theme: Theme::System,
            size: 100,
            status_bar: true,
            side_small: false,
            mini: false,
            mini_at: None,
            columns: default_columns(),
            sort: Col::Ip,
            sort_desc: false,
            window: [1320.0, 740.0],
        }
    }
}

impl Config {
    /// Is anything announced at all?
    pub fn alerts_on(&self) -> bool {
        self.beep_new || self.beep_gone || self.balloon_new || self.balloon_gone
    }
}

/// Moves column `from` so it stands before column `before`, or last without one.
pub fn move_column(cols: &mut Vec<ColumnSetup>, from: usize, before: Option<usize>) {
    if from >= cols.len() || before == Some(from) {
        return;
    }
    let c = cols.remove(from);
    let to = before
        .map_or(cols.len(), |b| if b > from { b - 1 } else { b })
        .min(cols.len());
    cols.insert(to, c);
}

/// Shows or hides a column, but never hides the last one shown.
pub fn show_column(cols: &mut [ColumnSetup], at: usize, on: bool) -> bool {
    if !on && cols.iter().filter(|c| c.shown).count() <= 1 {
        return false;
    }
    let was = cols[at].shown;
    cols[at].shown = on;
    was != on
}

pub fn default_columns() -> Vec<ColumnSetup> {
    let mut order = Col::ALL.to_vec();
    // The connection is shown right after the maker.
    let mut tail = order.split_off(Col::Ping as usize);
    // Tags belong next to the name.
    tail.retain(|c| *c != Col::Tags);
    order.insert(Col::Name as usize + 1, Col::Tags);
    let info = order
        .iter()
        .position(|c| *c == Col::Info)
        .unwrap_or(order.len());
    order.splice(info..info, tail);
    order
        .into_iter()
        .map(|col| ColumnSetup {
            col,
            shown: true,
            width: col.default_width(),
        })
        .collect()
}

/// The one way an address is written in the watch list.
pub fn watch_entry(s: &str) -> Option<String> {
    let s = s.trim();
    net::parse_ip(s)
        .map(net::ip_str)
        .or_else(|| net::parse_mac(&s.replace(':', "-")).map(|m| net::mac_str(&m)))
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

/// How many networks a device remembers.
const MOST_NETWORKS: usize = 32;

#[derive(Clone, Debug, Default)]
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
    /// The most serious problem found in this session, if any.
    pub problem: Option<crate::problems::Problem>,
    /// Risky ports found open in this session.
    pub ports: Vec<u16>,
    /// The port an SSH server answered on in this session.
    pub ssh: Option<u16>,
    /// The networks it was seen on; see `map::site::Network::key`.
    pub nets: Vec<String>,
    /// Names of its tags, filled in for the list from the settings.
    pub tags: Vec<String>,
}

impl Device {
    /// Was it seen on this network? Without a network to ask about, every device counts.
    pub fn on(&self, network: Option<&str>) -> bool {
        network.is_none_or(|k| self.nets.iter().any(|n| n == k))
    }

    pub fn join(&mut self, network: &str) {
        if !self.on(Some(network)) && self.nets.len() < MOST_NETWORKS {
            self.nets.push(network.to_owned());
        }
    }

    pub fn key(&self) -> (Mac, u32) {
        (self.mac, self.ip)
    }

    pub fn reliability(&self) -> Option<usize> {
        let n = self.history.len();
        (n > 0).then(|| self.history.iter().filter(|s| **s != Sample::Miss).count() * 100 / n)
    }

    /// Here, but it keeps missing scans.
    pub fn unstable(&self) -> bool {
        self.active
            && self.history.len() >= ENOUGH
            && self.reliability().is_some_and(|p| p < STEADY_PERCENT)
    }

    /// Answer times, fastest first.
    pub fn pings(&self) -> Vec<u32> {
        let mut v: Vec<u32> = self
            .history
            .iter()
            .filter_map(|s| {
                if let Sample::Ping(ms) = s {
                    Some(*ms)
                } else {
                    None
                }
            })
            .collect();
        v.sort_unstable();
        v
    }

    pub fn last_ping(&self) -> Option<u32> {
        if let Some(Sample::Ping(ms)) = self.history.last() {
            Some(*ms)
        } else {
            None
        }
    }

    pub fn push_sample(&mut self, s: Sample) {
        if self.history.len() >= HISTORY {
            self.history.remove(0);
        }
        self.history.push(s);
    }

    /// What the user calls it, else its own name, else its maker.
    pub fn label(&self) -> String {
        [
            self.user.as_str(),
            self.name.as_str(),
            net::vendor(&self.mac),
        ]
        .into_iter()
        .find(|t| !t.is_empty())
        .unwrap_or("Unknown device")
        .to_owned()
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
            Col::Reliability => self
                .reliability()
                .map_or(String::new(), |p| format!("{p}%")),
            Col::History => self
                .history
                .iter()
                .map(|s| if *s == Sample::Miss { '.' } else { '#' })
                .collect(),
            Col::Tags => self.tags.join(", "),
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    nets: Vec<String>,
}

pub fn dir() -> Option<PathBuf> {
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
    write_path(&d.join(name), &text)
}

/// Written next to it first, so a crash never leaves half a file.
fn write_path(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".new");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, text)?;
    std::fs::rename(tmp, path)
}

/// Where the maps of Map Builder are kept, one file for each site.
pub fn maps_dir() -> Option<PathBuf> {
    Some(dir()?.join("maps"))
}

/// A JSON file with what this program last read or wrote of it, so that changes
/// someone else made are brought in and never overwritten.
pub struct JsonFile {
    known: Mutex<Option<String>>,
}

impl JsonFile {
    pub const fn new() -> Self {
        Self {
            known: Mutex::new(None),
        }
    }

    fn known(&self) -> MutexGuard<'_, Option<String>> {
        self.known.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The text of the file, if there is one; it counts as known from now on.
    pub fn load(&self, path: &std::path::Path) -> Option<String> {
        let text = std::fs::read_to_string(path).ok();
        *self.known() = text.clone();
        text
    }

    /// What `parse` makes of the file, when someone else changed it since it was last read or written.
    pub fn edited<T>(
        &self,
        path: &std::path::Path,
        parse: impl Fn(&str) -> Option<T>,
    ) -> Option<T> {
        let text = std::fs::read_to_string(path).ok()?;
        let mut known = self.known();
        if known.as_ref() == Some(&text) {
            return None;
        }
        let parsed = parse(&text)?; // half-written files are looked at again later
        *known = Some(text);
        Some(parsed)
    }

    /// Does not overwrite changes someone else made to the file; `edited` brings them in.
    /// A file `readable` can't make sense of is kept beside the new one.
    pub fn save(
        &self,
        path: &std::path::Path,
        text: String,
        readable: impl Fn(&str) -> bool,
    ) -> std::io::Result<()> {
        let mut known = self.known();
        if let Ok(now) = std::fs::read_to_string(path) {
            if now == text {
                *known = Some(text);
                return Ok(());
            }
            if known.as_ref() != Some(&now) {
                if readable(&now) {
                    return Ok(());
                }
                std::fs::rename(path, path.with_extension("damaged.json"))?;
            }
        }
        write_path(path, &text)?;
        *known = Some(text);
        Ok(())
    }
}

/// What settings.json holds as far as this program knows.
static SETTINGS: JsonFile = JsonFile::new();

pub fn settings_file() -> Option<PathBuf> {
    Some(dir()?.join("settings.json"))
}

pub fn load_config() -> Config {
    let text = settings_file().and_then(|f| SETTINGS.load(&f));
    let c = text.as_deref().and_then(parse_config).unwrap_or_default();
    tidy(c)
}

/// The settings, when someone else changed the file since it was last read or written.
pub fn edited_config() -> Option<Config> {
    SETTINGS.edited(&settings_file()?, parse_config).map(tidy)
}

/// Takes every value that makes sense and leaves the others as they are by default.
fn parse_config(text: &str) -> Option<Config> {
    let Ok(Value::Object(given)) = serde_json::from_str(text) else {
        return None;
    };
    let mut all = serde_json::to_value(Config::default()).ok()?;
    for (key, value) in given {
        let Some(slot) = all.get_mut(&key) else {
            continue;
        };
        let old = std::mem::replace(slot, value);
        if Config::deserialize(&all).is_err() {
            all[&key] = old;
        }
    }
    Config::deserialize(all).ok()
}

/// Brings everything into its allowed range.
fn tidy(mut c: Config) -> Config {
    // Networks that can't be read, or more of them than a look ever finds, were edited in.
    c.networks
        .retain(|n| crate::networks::parse_network(&n.network).is_some());
    c.networks.truncate(crate::networks::MOST_KEPT);
    // A name edited in by hand still has to be one the SSH client can't misread.
    c.ssh_users.retain(|u| {
        !u.user.is_empty() && crate::ssh::valid_user(&u.user) && net::parse_mac(&u.mac).is_some()
    });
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
        // The old widths had no room for the star and the icon.
        if s.col == Col::Ip && [118.0, 146.0].contains(&s.width) {
            s.width = s.col.default_width();
        }
        // Nor for the R label after a made-up MAC address.
        if s.col == Col::Mac && [128.0, 142.0].contains(&s.width) {
            s.width = s.col.default_width();
        }
        s.width = if s.width.is_finite() {
            s.width.clamp(24.0, 1200.0)
        } else {
            s.col.default_width()
        };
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
    crate::tags::tidy(&mut c.tags);
    c.tint = c.tint.min(100);
    c.size = c.size.clamp(*SIZES.start(), *SIZES.end());
    c.mini_at = c.mini_at.filter(|at| at.iter().all(|v| v.is_finite()));
    c.text_size = if c.text_size.is_finite() {
        c.text_size.clamp(*TEXT_SIZES.start(), *TEXT_SIZES.end())
    } else {
        TEXT_SIZE
    };
    c.interval_secs = c.interval_secs.clamp(5, 86_400);
    let (days, mb) = (crate::journal::DAYS, crate::journal::SIZES_MB);
    c.log_days = c.log_days.clamp(*days.start(), *days.end());
    c.log_max_mb = c.log_max_mb.clamp(*mb.start(), *mb.end());
    let minutes = crate::speedtest::MINUTES;
    c.speed_minutes = c.speed_minutes.clamp(*minutes.start(), *minutes.end());
    crate::map::tidy_settings(&mut c);
    for v in &mut c.window {
        *v = if v.is_finite() {
            v.clamp(300.0, 6000.0)
        } else {
            800.0
        };
    }
    c
}

/// Does not overwrite changes someone else made to the file; `edited_config` brings them in.
pub fn save_config(c: &Config) -> std::io::Result<()> {
    let Some(file) = settings_file() else {
        return Ok(());
    };
    let text = serde_json::to_string_pretty(c).unwrap_or_default();
    SETTINGS.save(&file, text, |t| parse_config(t).is_some())
}

/// Is it a day since the last update check? Notes that one is made now.
pub fn update_check_due() -> bool {
    const DAY: u64 = 86_400;
    const FILE: &str = "last-update-check";
    let now = crate::win::now();
    let last = dir()
        .and_then(|d| std::fs::read_to_string(d.join(FILE)).ok())
        .and_then(|t| t.trim().parse().ok());
    // A time in the future is wrong.
    if last.is_some_and(|t: u64| t <= now && now - t < DAY) {
        return false;
    }
    write(FILE, now.to_string()).is_ok()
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
                problem: None,
                ports: Vec::new(),
                ssh: None,
                nets: s.nets,
                tags: Vec::new(),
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
            nets: d.nets.clone(),
        })
        .collect();
    write(
        "devices.json",
        serde_json::to_string(&v).unwrap_or_default(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_damaged_value_leaves_the_others_alone() {
        let c = parse_config(
            r#"{"grid_lines": true, "interval_secs": "soon", "theme": "dark", "unknown": 1}"#,
        )
        .unwrap();
        assert!(c.grid_lines && c.theme == Theme::Dark);
        assert_eq!(c.interval_secs, Config::default().interval_secs);
        assert!(parse_config("{\"grid_lines\": fal").is_none());
    }

    #[test]
    fn found_networks_that_cannot_be_read_are_dropped() {
        let c = tidy(
            parse_config(
                r#"{"other_networks": true, "networks": [
                    {"network": "192.168.40.0/24", "router": "192.168.40.1"},
                    {"network": "the office"},
                    {"network": "10.20.0.0/16", "from_routes": true}
                ]}"#,
            )
            .unwrap_or_default(),
        );
        let kept: Vec<&str> = c.networks.iter().map(|n| n.network.as_str()).collect();
        assert!(c.other_networks);
        assert_eq!(kept, ["192.168.40.0/24", "10.20.0.0/16"]);
        assert!(c.networks[1].from_routes);
    }

    #[test]
    fn settings_of_version_0_3_still_load() {
        let c = parse_config(
            r#"{"auto_update": false, "watch": ["192.168.1.2"], "tint": 200, "glass": true}"#,
        )
        .unwrap();
        let c = tidy(c);
        assert!(!c.auto_update && c.glass == Glass::Acrylic && c.mini_at.is_none());
        assert_eq!((c.watch.len(), c.tint), (1, 100));
        assert!(c.size == 100 && c.status_bar && !c.test_versions);
    }

    #[test]
    fn a_saved_update_address_is_ignored() {
        let c =
            parse_config(r#"{"repository": "someone/netscan", "test_versions": true}"#).unwrap();
        let saved = serde_json::to_string(&c).unwrap();
        assert!(c.test_versions && !saved.contains("someone"));
    }

    #[test]
    fn values_out_of_range_are_brought_back() {
        let c = tidy(parse_config(r#"{"size": 900, "speed_minutes": 1}"#).unwrap());
        assert_eq!(
            (c.size, c.speed_minutes),
            (*SIZES.end(), *crate::speedtest::MINUTES.start())
        );
    }

    #[test]
    fn a_column_moves_before_another_or_to_the_end() {
        let order = |c: &[ColumnSetup]| c.iter().map(|c| c.col).collect::<Vec<_>>();
        let mut c = default_columns();
        let (a, b, last) = (c[0].col, c[1].col, c[c.len() - 1].col);
        move_column(&mut c, 0, Some(2));
        assert_eq!(order(&c)[..2], [b, a]);
        move_column(&mut c, 1, Some(0));
        assert_eq!(order(&c)[..2], [a, b]);
        move_column(&mut c, 0, None);
        assert_eq!(order(&c)[c.len() - 2..], [last, a]);
        let before = order(&c);
        move_column(&mut c, 3, Some(3));
        move_column(&mut c, 99, None);
        assert_eq!(order(&c), before);
    }

    #[test]
    fn the_last_column_shown_cannot_be_hidden() {
        let mut c = default_columns();
        for k in 1..c.len() {
            assert!(show_column(&mut c, k, false));
        }
        assert!(!show_column(&mut c, 0, false));
        assert!(c[0].shown);
        assert!(show_column(&mut c, 1, true));
    }
}
