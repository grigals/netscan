//! The scanner. It runs beside the window, so the window never waits for it.

use crate::journal::{Event, Journal};
use crate::map::site::{self, Choice, Network};
use crate::map::{self, Edit, Loaded, Site, SiteFile};
use crate::net::{self, Adapter, Mac};
use crate::problems::{self, Log};
use crate::saved::{self, Saved, Viewing};
use crate::store::{self, Config, Device, Sample};
use crate::tags::Tag;
use crate::win::Change;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

/// How many addresses are asked at the same time.
const PARALLEL: usize = 1024;
/// The most addresses one scan covers.
pub const MAX_HOSTS: u32 = 8192;
/// How long a known device may take to answer an echo request.
const PING_MS: u32 = 1500;
/// How long IPv6 devices on the link get to answer; the sweep takes longer anyway.
const LINK_MS: u32 = 1000;
/// Finished scans in a row a device may miss before it counts as gone.
const GONE_AFTER: u32 = 4;
const NAME_WORKERS: usize = 64;

#[derive(Default)]
pub struct State {
    pub devices: Vec<Device>,
    pub adapter: Option<Adapter>,
    /// The network the PC is on; none until its router has answered.
    pub network: Option<Network>,
    /// The device keys of the site the PC is at; empty while the network is not identified.
    pub site: Vec<String>,
    /// What the network the PC is on is called, in the whole app; empty while it is not identified.
    pub site_name: String,
    /// A saved map that may be this network's: its file name and its name.
    pub site_maybe: Option<(String, String)>,
    /// The list shows this saved network instead of the one the PC is on.
    pub viewing: Option<Viewing>,
    /// The network the log of who answered belongs to.
    logged: Option<String>,
    pub range: (u32, u32),
    pub scanning: bool,
    pub done: usize,
    pub total: usize,
    pub scans: u64,
    pub last_ms: Option<u64>,
    pub error: String,
    pub next: Option<Instant>,
    /// Devices still being asked for their name.
    pub naming: usize,
    baseline: bool,
    /// Who answered for which address, for finding problems.
    log: Log,
}

pub enum Order {
    Scan,
    /// Settings changed: look at them again.
    Changed,
}

pub struct Shared {
    pub state: Mutex<State>,
    pub config: Mutex<Config>,
    /// Goes up whenever the list changed.
    pub generation: AtomicU64,
    pub stop: AtomicBool,
    pub ctx: OnceLock<eframe::egui::Context>,
    /// False for checks: nothing is saved, announced or run.
    pub live: bool,
    /// Made-up devices, no network: for pictures.
    pub demo: bool,
    orders: Mutex<Sender<Order>>,
    names: Mutex<Sender<(Mac, u32, u32)>>,
    pub journal: Mutex<Journal>,
}

impl State {
    /// Belongs to where the PC is now.
    pub fn on_site(&self, d: &Device) -> bool {
        self.site.is_empty() || d.nets.iter().any(|n| self.site.contains(n))
    }

    /// The network the PC is on is now known: what that means for the devices.
    fn arrive(&mut self, network: &Network) {
        let key = network.key();
        // A list saved before networks were noted belongs to the first one found.
        if self.devices.iter().all(|d| d.nets.is_empty()) {
            let (lo, hi) = self.range;
            for d in self
                .devices
                .iter_mut()
                .filter(|d| (lo..=hi).contains(&d.ip))
            {
                d.join(&key);
            }
        }
        // The first look at a network finds nothing "new".
        self.baseline = self.devices.iter().any(|d| d.on(Some(&key)));
        if self.logged.as_ref() != Some(&key) {
            // Another network's answers would look like a changed router.
            self.log = Log::default();
            self.logged = Some(key);
        }
    }
}

impl Shared {
    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn config(&self) -> MutexGuard<'_, Config> {
        self.config.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn order(&self, o: Order) {
        let _ = self
            .orders
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .send(o);
    }

    pub fn changed(&self) {
        self.generation.fetch_add(1, Ordering::Relaxed);
        if let Some(c) = self.ctx.get() {
            c.request_repaint();
        }
    }

    pub fn journal(&self) -> MutexGuard<'_, Journal> {
        self.journal.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Writes to the activity log when the settings ask for it; never in checks or pictures.
    /// Call it without holding the state, which the log never needs.
    pub fn note(&self, ev: &Event, d: Option<&Device>) {
        if !self.live {
            return;
        }
        let cfg = self.config();
        if d.is_none_or(|d| crate::journal::wants(&cfg, d)) {
            self.journal().note(&cfg, crate::win::now(), ev, d);
        }
    }

    pub fn save(&self) {
        if self.live {
            let cfg = self.config().clone();
            let list = self.state().devices.clone();
            let _ = store::save_config(&cfg);
            let _ = store::save_devices(&list);
        }
    }
}

/// Starts the engine. With `looping` it keeps scanning on its own thread.
pub fn start(config: Config, live: bool, looping: bool) -> Arc<Shared> {
    let (orders, inbox) = mpsc::channel();
    let (names, name_jobs) = mpsc::channel();
    let mut st = State {
        devices: store::load_devices(),
        ..Default::default()
    };
    (st.adapter, st.range, st.error) = plan(&config);
    let (lo, hi) = st.range;
    st.baseline = st.devices.iter().any(|d| (lo..=hi).contains(&d.ip));
    let shared = Arc::new(Shared {
        state: Mutex::new(st),
        config: Mutex::new(config),
        generation: AtomicU64::new(1),
        stop: AtomicBool::new(false),
        ctx: OnceLock::new(),
        live,
        demo: false,
        orders: Mutex::new(orders),
        names: Mutex::new(names),
        journal: Mutex::default(),
    });
    let jobs = Arc::new(Mutex::new(name_jobs));
    for _ in 0..NAME_WORKERS {
        let (s, jobs) = (shared.clone(), jobs.clone());
        let _ = std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(move || name_worker(&s, &jobs));
    }
    shared.note(&Event::Started, None);
    if looping {
        let s = shared.clone();
        std::thread::spawn(move || run(&s, &inbox));
        if live {
            crate::speedtest::start(shared.clone());
        }
    }
    shared
}

/// A made-up network for pictures: nothing is scanned, loaded or saved.
pub fn start_demo() -> Arc<Shared> {
    start_demo_with(Config::default())
}

pub fn start_demo_with(config: Config) -> Arc<Shared> {
    let (orders, _) = mpsc::channel();
    let (names, _) = mpsc::channel();
    let base = net::parse_ip("192.168.1.0").unwrap_or_default();
    let now = crate::win::now();
    // Host, maker, name, information, own text, missed scans (one bit each).
    type Made = (u32, [u8; 3], &'static str, &'static str, &'static str, u32);
    let sample: [Made; 12] = [
        (1, [0xe4, 0x8d, 0x8c], "router", "", "", 0),
        (10, [0x00, 0x23, 0xae], "DESKTOP-01", "", "", 0),
        (12, [0x1c, 0x57, 0xdc], "MacBook", "", "", 0b1000),
        (20, [0xdc, 0xa6, 0x32], "raspberrypi", "", "Media server", 0),
        (
            21,
            [0x94, 0xdd, 0xf8],
            "PRINTER",
            "Laser printer",
            "Office printer",
            0,
        ),
        (
            30,
            [0x5c, 0x2f, 0xaf],
            "",
            "Energy meter",
            "Garage meter",
            0b0100_1001_0010_0110,
        ),
        (31, [0x5c, 0x2f, 0xaf], "", "Energy meter", "", 0),
        (40, [0x30, 0x76, 0xf5], "sensor-kitchen", "", "", 0b1),
        (
            41,
            [0x30, 0x76, 0xf5],
            "sensor-attic",
            "",
            "",
            0b0010_0100_0100,
        ),
        (50, [0xc4, 0x79, 0x05], "", "Camera", "Front door", 0),
        (55, [0xda, 0xa1, 0x19], "", "", "Guest phone", 0b10),
        (60, [0x00, 0x07, 0x68], "", "", "Heating", 0xfffff),
    ];
    let mut devices = Vec::new();
    for (n, (host, oui, name, info, user, misses)) in sample.into_iter().enumerate() {
        let gone = misses == 0xfffff;
        let mut d = Device {
            mac: [oui[0], oui[1], oui[2], 0, 0, host as u8],
            ip: base + host,
            name: name.into(),
            info: info.into(),
            user: user.into(),
            first: now - 86_400 * (9 + n as u64),
            last: now - if gone { 7200 } else { 4 },
            count: 400 + 13 * n as u32,
            active: !gone,
            seen: 1,
            asked: 1,
            fresh: host == 31,
            is_self: host == 10,
            is_router: host == 1,
            rtt: None,
            missed: 0,
            history: Vec::new(),
            problem: None,
            ports: Vec::new(),
            // The router and the little server take SSH, so the menu can be shown.
            ssh: matches!(host, 1 | 20).then_some(net::SSH_PORTS[0]),
            nets: Vec::new(),
            tags: Vec::new(),
            icon: None,
        };
        for k in 0..store::HISTORY as u32 {
            d.push_sample(if misses >> k & 1 == 1 {
                Sample::Miss
            } else {
                Sample::Ping(1 + (host * 7 + k * 5) % (4 + host))
            });
        }
        d.problem = demo_problem(host, base);
        devices.push(d);
    }
    let watch = devices
        .iter()
        .filter(|d| !d.user.is_empty())
        .take(2)
        .map(|d| net::mac_str(&d.mac))
        .collect();
    let sample_tags: Vec<Mac> = devices.iter().map(|d| d.mac).collect();
    let adapter = Adapter {
        name: "Ethernet".into(),
        ip: base + 10,
        prefix: 24,
        gateway: Some(base + 1),
        ..Default::default()
    };
    let range = adapter.subnet();
    let st = State {
        devices,
        adapter: Some(adapter),
        site_name: "Home".into(),
        range,
        scans: 20,
        total: 254,
        last_ms: Some(2100),
        ..Default::default()
    };
    Arc::new(Shared {
        state: Mutex::new(st),
        config: Mutex::new(Config {
            watch,
            tags: demo_tags(&sample_tags),
            ..config
        }),
        generation: AtomicU64::new(1),
        stop: AtomicBool::new(false),
        ctx: OnceLock::new(),
        live: false,
        demo: true,
        orders: Mutex::new(orders),
        names: Mutex::new(names),
        journal: Mutex::default(),
    })
}

/// Made-up tags for pictures, on the devices with these places in the sample.
fn demo_tags(macs: &[Mac]) -> Vec<Tag> {
    let made: [(&str, &str, &[usize]); 3] = [
        ("server", "#3CCB9B", &[0, 2]),
        ("iot", "#F2A65A", &[2, 5, 7]),
        ("family", "#9B7BFF", &[3, 4]),
    ];
    made.into_iter()
        .map(|(name, color, places)| {
            let mut tag = Tag {
                name: name.to_owned(),
                color: color.to_owned(),
                devices: Vec::new(),
            };
            let on: Vec<Mac> = places
                .iter()
                .filter_map(|i| macs.get(*i).copied())
                .collect();
            crate::tags::give(&mut tag, &on);
            tag
        })
        .collect()
}

/// Two made-up problems, so pictures of the list show some.
fn demo_problem(host: u32, base: u32) -> Option<problems::Problem> {
    let (kind, text) = match host {
        40 => (
            problems::Kind::Conflict,
            format!(
                "{} is answered in turn by this device and 02-5A-11-0C-7E-21. Two devices are probably set to the same address.",
                net::ip_str(base + host)
            ),
        ),
        55 => (
            problems::Kind::Moved,
            format!(
                "Changed its address from {} in this session.",
                net::ip_str(base + 54)
            ),
        ),
        _ => return None,
    };
    Some(problems::Problem { kind, text })
}

/// Which adapter and addresses the settings ask for, or what's wrong.
pub fn plan(cfg: &Config) -> (Option<Adapter>, (u32, u32), String) {
    let all = net::adapters();
    let picked = net::pick(&all, &cfg.adapter).cloned();
    let Some(a) = picked else {
        return (None, (1, 0), "No network connection was found.".into());
    };
    let (lo, hi) = a.subnet();
    if cfg.custom_range {
        let bad = |msg: String| (Some(a.clone()), (1, 0), msg);
        return match (net::parse_ip(&cfg.range_from), net::parse_ip(&cfg.range_to)) {
            (Some(f), Some(t)) if f > t => bad("The address range runs backwards.".into()),
            (Some(f), Some(t)) if f < lo || t > hi => bad(format!(
                "The address range must lie inside your network: {} to {}.",
                net::ip_str(lo),
                net::ip_str(hi)
            )),
            (Some(f), Some(t)) if t - f >= MAX_HOSTS => bad(format!(
                "The address range is too big (at most {MAX_HOSTS})."
            )),
            (Some(f), Some(t)) => (Some(a), (f, t), String::new()),
            _ => bad("The address range isn't valid.".into()),
        };
    }
    if hi - lo >= MAX_HOSTS {
        // Too big to sweep: the 1024 addresses around this computer.
        let base = a.ip & !1023;
        return (
            Some(a),
            (base.max(lo), (base + 1023).min(hi)),
            String::new(),
        );
    }
    (Some(a), (lo, hi), String::new())
}

fn run(s: &Arc<Shared>, inbox: &Receiver<Order>) {
    if s.config().scan_on_start {
        scan(s);
    }
    loop {
        let cfg = s.config().clone();
        let next = cfg
            .background
            .then(|| Instant::now() + Duration::from_secs(cfg.interval_secs as u64));
        s.state().next = next;
        let mut wanted = false;
        while !wanted {
            // Wakes up now and then to notice that the network itself changed.
            match inbox.recv_timeout(Duration::from_secs(2)) {
                Ok(Order::Scan) => wanted = true,
                Ok(Order::Changed) => {
                    wanted = look_again(s, true);
                    if !wanted {
                        break;
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    wanted = next.is_some_and(|n| Instant::now() >= n)
                        || (cfg.background && look_again(s, false));
                }
                Err(_) => return,
            }
        }
        // Orders that piled up meanwhile mean the same single scan.
        while inbox.try_recv().is_ok() {}
        if wanted {
            scan(s);
        }
    }
}

/// Reads the network setup again; true when there's something new to scan.
fn look_again(s: &Shared, always_tell: bool) -> bool {
    let cfg = s.config().clone();
    let (a, r, e) = plan(&cfg);
    let mut st = s.state();
    let moved = (a.as_ref().map(|a| (a.ip, &a.id)), r)
        != (st.adapter.as_ref().map(|a| (a.ip, &a.id)), st.range);
    let tell = moved || always_tell || e != st.error;
    (st.adapter, st.range, st.error) = (a, r, e);
    let ok = moved && st.error.is_empty();
    drop(st);
    if tell {
        s.changed();
    }
    ok
}

/// Looks for problems again without scanning, after the accepted ones changed.
pub fn recheck(s: &Shared) {
    let ok = s.config().accepted.clone();
    {
        let mut st = s.state();
        let st = &mut *st;
        if s.demo {
            // The made-up problems have no log behind them to check again.
            problems::drop_accepted(&mut st.devices, &ok);
        } else {
            let gateway = st.adapter.as_ref().and_then(|a| a.gateway);
            problems::check(&mut st.devices, &st.log, st.scans, gateway, &ok);
        }
    }
    s.changed();
}

/// Works out again which networks make up the site, after the maps changed.
pub fn refresh_site(s: &Shared) {
    let (network, adapter) = {
        let st = s.state();
        let adapter = st
            .adapter
            .as_ref()
            .map_or(String::new(), |a| a.name.clone());
        (st.network.clone(), adapter)
    };
    let (mut keys, mut name, mut maybe) = (Vec::new(), String::new(), None);
    if let Some(network) = network {
        let sites = map::sites();
        let named = |stem: &str| {
            let site = sites.iter().find(|(s, _)| s == stem);
            site.map_or(String::new(), |(_, site)| site.name.clone())
        };
        keys = site::members(&sites, &network);
        match site::choose(&sites, &network) {
            Choice::Known(stem) => name = named(&stem),
            Choice::Ask(stem) => maybe = Some((stem.clone(), named(&stem))),
            Choice::New => {}
        }
        if name.is_empty() {
            name = network.default_name(&adapter);
        }
    }
    let mut st = s.state();
    (st.site, st.site_name, st.site_maybe) = (keys, name, maybe);
    drop(st);
    s.changed();
}

/// The saved networks, the one the PC is on first.
pub fn saved_networks(s: &Shared) -> Vec<Saved> {
    if s.demo {
        return saved::demo();
    }
    let sites = map::sites();
    let st = s.state();
    let here = st.network.as_ref().map(Network::key);
    saved::list(&st.devices, &sites, here.as_deref())
}

/// Shows the devices of one saved network in the list.
pub fn view_network(s: &Shared, network: &Saved) {
    s.state().viewing = (!network.here).then(|| Viewing {
        name: network.name.clone(),
        keys: network.keys.clone(),
    });
    s.changed();
}

/// Names a saved network, saving its map if it has none yet. False when it could not.
pub fn rename_saved(s: &Shared, network: &Saved, name: &str) -> bool {
    if !s.live {
        return false;
    }
    if network.map.is_none() && network.here {
        return rename_network(s, name);
    }
    let (file, mut site) = match &network.map {
        Some(stem) => {
            let file = SiteFile::named(stem);
            let Some(Loaded::Site(site)) = file.as_ref().map(SiteFile::load) else {
                return false;
            };
            (file, site)
        }
        None => {
            let taken: Vec<String> = map::sites().into_iter().map(|(stem, _)| stem).collect();
            let stem = map::unique_stem(&map::file_stem(name), &taken);
            let site = Site {
                matches: saved::matches_of(&network.keys),
                ..Site::default()
            };
            (SiteFile::named(&stem), site)
        }
    };
    let edit = Edit::RenameSite {
        name: name.to_owned(),
    };
    if site.apply(edit).is_err() {
        return false;
    }
    let done = file.is_some_and(|f| f.save(&site).is_ok());
    refresh_site(s);
    done
}

/// Removes a saved network: its map, and the devices seen nowhere else. False when the map
/// could not be put away, and then nothing is removed.
pub fn forget_network(s: &Shared, network: &Saved) -> bool {
    if !s.live {
        return false;
    }
    if let Some(stem) = &network.map
        && !SiteFile::named(stem).is_some_and(|f| f.put_away().is_ok())
    {
        return false;
    }
    {
        let mut st = s.state();
        saved::forget(&mut st.devices, &network.keys);
        st.viewing = None;
    }
    refresh_site(s);
    s.save();
    true
}

/// Gives the network the PC is on a name, saving its map if it has none yet. False when it could not.
pub fn rename_network(s: &Shared, name: &str) -> bool {
    let Some(network) = s.state().network.clone() else {
        return false;
    };
    let sites = map::sites();
    let (file, mut site) = match site::choose(&sites, &network) {
        Choice::Known(stem) => {
            let file = SiteFile::named(&stem);
            // Read first: a file is only written over when its last text is known.
            let Some(Loaded::Site(site)) = file.as_ref().map(SiteFile::load) else {
                return false;
            };
            (file, site)
        }
        _ => {
            let taken: Vec<String> = sites.into_iter().map(|(stem, _)| stem).collect();
            let stem = map::unique_stem(&map::file_stem(name), &taken);
            (SiteFile::named(&stem), Site::default())
        }
    };
    let edit = Edit::RenameSite {
        name: name.to_owned(),
    };
    if site.apply(edit).is_err() {
        return false;
    }
    site::claim(&mut site, &network);
    let saved = file.is_some_and(|f| f.save(&site).is_ok());
    refresh_site(s);
    saved
}

/// Makes a saved map the one of the network the PC is on. False when it could not.
pub fn join_network(s: &Shared, stem: &str) -> bool {
    let Some(network) = s.state().network.clone() else {
        return false;
    };
    let mut sites = map::sites();
    let mut saved = true;
    for i in site::assign(&mut sites, stem, &network) {
        let (name, changed) = &sites[i];
        saved &= SiteFile::named(name)
            .is_some_and(|f| matches!(f.load(), Loaded::Site(_)) && f.save(changed).is_ok());
    }
    refresh_site(s);
    saved
}

/// One complete scan, on the calling thread.
pub fn scan(s: &Arc<Shared>) {
    let cfg = s.config().clone();
    let (adapter, (lo, hi), error) = plan(&cfg);
    s.stop.store(false, Ordering::Relaxed);
    let mut network = None;
    let (n, targets, known, adapter) = {
        let mut st = s.state();
        st.adapter = adapter.clone();
        if st.range != (lo, hi) {
            // On another network everything is unknown at first; that is not news.
            st.baseline = st.devices.iter().any(|d| (lo..=hi).contains(&d.ip));
            if let Some(a) = adapter.as_ref().filter(|_| lo <= hi) {
                network = Some(format!(
                    "{} to {} on {}",
                    net::ip_str(lo),
                    net::ip_str(hi),
                    a.name
                ));
            }
        }
        st.range = (lo, hi);
        st.error = error;
        let Some(adapter) = adapter.filter(|_| st.error.is_empty()) else {
            st.network = None;
            st.site.clear();
            st.site_name.clear();
            st.site_maybe = None;
            drop(st);
            s.changed();
            return;
        };
        st.scans += 1;
        st.scanning = true;
        st.next = None;
        st.done = 0;
        // Known devices first: they show up at once.
        let me = adapter.ip;
        let known: HashSet<u32> = st
            .devices
            .iter()
            .map(|d| d.ip)
            .filter(|ip| (lo..=hi).contains(ip) && *ip != me)
            .collect();
        let mut t: Vec<u32> = known.iter().copied().collect();
        t.extend((lo..=hi).filter(|ip| *ip != me && !known.contains(ip)));
        st.total = t.len();
        (st.scans, t, known, adapter)
    };
    if let Some(text) = network {
        s.note(&Event::Network(text), None);
    }
    // A router that has not answered yet is not an unknown network: wait for the next scan.
    let router = adapter.gateway.and_then(|g| net::arp(g, &adapter));
    let here = (adapter.gateway.is_none() || router.is_some())
        .then(|| Network::new(adapter.ip, adapter.prefix, router));
    {
        let mut st = s.state();
        if let Some(network) = &here {
            st.arrive(network);
        }
        st.network = here.clone();
    }
    refresh_site(s);
    let key = here.map(|n| n.key());
    s.changed();
    let start = Instant::now();
    if (lo..=hi).contains(&adapter.ip) {
        found(s, n, &adapter, adapter.ip, adapter.mac, None);
    }
    let near = std::thread::scope(|scope| {
        let asked = scope.spawn(|| net::link_neighbours(&adapter, LINK_MS));
        probe(s, n, &adapter, &targets, &known, true);
        asked.join().unwrap_or_default()
    });
    if !s.stop.load(Ordering::Relaxed) {
        // Every known device gets a second chance, and so does anyone Windows heard lately.
        let missing: Vec<u32> = {
            let st = s.state();
            let mut m: Vec<u32> = st
                .devices
                .iter()
                .filter(|d| d.seen != n && known.contains(&d.ip))
                .map(|d| d.ip)
                .collect();
            m.extend(unheard(&st.devices, &near, n, (lo, hi), adapter.ip));
            m.sort_unstable();
            m.dedup();
            m
        };
        probe(s, n, &adapter, &missing, &known, false);
    }
    let stopped = s.stop.load(Ordering::Relaxed);
    let mut gone = Vec::new();
    let mut notes = Vec::new();
    {
        let mut st = s.state();
        if !stopped {
            gone = left_watched_ip(&st.devices, n, &cfg.watch);
        }
        for (mac, from, to) in merge_moved(&mut st.devices, n) {
            st.log.moved(n, mac, from, to);
            if let Some(d) = st.devices.iter().find(|d| d.mac == mac && d.ip == to) {
                notes.push((Event::Moved { from }, d.clone()));
            }
        }
        if !stopped {
            record(
                &mut st.devices,
                n,
                (lo, hi),
                adapter.gateway,
                key.as_deref(),
            );
            for d in st.devices.iter_mut().filter(|d| d.active && d.seen != n) {
                let here = (lo..=hi).contains(&d.ip) && d.on(key.as_deref());
                // Phones doze and Wi-Fi drops packets: a few silent scans aren't a goodbye.
                if here && d.missed < GONE_AFTER {
                    continue;
                }
                d.active = false;
                if here {
                    gone.push(d.clone());
                    notes.push((Event::Offline { missed: d.missed }, d.clone()));
                }
            }
            st.baseline = true;
            st.last_ms = Some(start.elapsed().as_millis() as u64);
        }
        let st = &mut *st;
        problems::check(&mut st.devices, &st.log, n, adapter.gateway, &cfg.accepted);
        st.scanning = false;
    }
    for (ev, d) in &notes {
        s.note(ev, Some(d));
    }
    for d in gone {
        crate::win::announce(s, &d, Change::Gone);
    }
    s.save();
    s.changed();
}

/// Asks every address; answers go into the list the moment they arrive.
fn probe(
    s: &Arc<Shared>,
    n: u64,
    adapter: &Adapter,
    targets: &[u32],
    known: &HashSet<u32>,
    counts: bool,
) {
    let next = AtomicUsize::new(0);
    let work = || {
        while !s.stop.load(Ordering::Relaxed) {
            let Some(&ip) = targets.get(next.fetch_add(1, Ordering::Relaxed)) else {
                break;
            };
            let echo = if known.contains(&ip) {
                net::ping(ip, adapter, PING_MS)
            } else {
                None
            };
            if let Some((m, ms)) = echo {
                found(s, n, adapter, ip, m, Some(ms));
                // The echo used the hardware address Windows remembered, which hides a second
                // device on the address for minutes. Asking afresh shows it in this scan.
                if let Some(other) = net::arp(ip, adapter).filter(|o| *o != m) {
                    found(s, n, adapter, ip, other, None);
                }
            } else if let Some(m) = net::arp(ip, adapter) {
                found(s, n, adapter, ip, m, None);
            }
            if counts {
                s.state().done += 1;
            }
        }
    };
    std::thread::scope(|scope| {
        let mut helpers = 0;
        for _ in 0..targets.len().min(PARALLEL) {
            if std::thread::Builder::new()
                .stack_size(128 * 1024)
                .spawn_scoped(scope, work)
                .is_err()
            {
                break;
            }
            helpers += 1;
        }
        if helpers == 0 {
            work();
        }
        // Keeps the progress bar moving, without a redraw per address.
        while counts && !s.stop.load(Ordering::Relaxed) && s.state().done < targets.len() {
            std::thread::sleep(Duration::from_millis(50));
            if let Some(c) = s.ctx.get() {
                c.request_repaint();
            }
        }
    });
}

fn found(s: &Arc<Shared>, n: u64, adapter: &Adapter, ip: u32, mac: Mac, rtt: Option<u32>) {
    let now = crate::win::now();
    let mut new = None;
    let ask;
    let watch = s.config().watch.clone();
    {
        let mut st = s.state();
        // In the first scan everything remembered "returns"; that is not news.
        let back = n > 1 && st.baseline && came_back(&st.devices, &watch, mac, ip);
        // For the log every device counts, not only monitored ones.
        let was_away = n > 1 && st.baseline && !st.devices.iter().any(|d| d.mac == mac && d.active);
        let last_seen = st
            .devices
            .iter()
            .filter(|d| d.mac == mac)
            .map(|d| d.last)
            .max();
        let key = st.network.as_ref().map(Network::key);
        // New means new to this network.
        let here_before = st
            .devices
            .iter()
            .any(|d| d.mac == mac && d.on(key.as_deref()));
        let i = match st.devices.iter().position(|d| d.mac == mac && d.ip == ip) {
            Some(i) => i,
            None => {
                st.devices.push(Device {
                    mac,
                    ip,
                    name: String::new(),
                    info: String::new(),
                    user: String::new(),
                    first: now,
                    last: now,
                    count: 0,
                    active: true,
                    seen: 0,
                    asked: 0,
                    fresh: false,
                    is_self: false,
                    is_router: false,
                    rtt: None,
                    missed: 0,
                    history: Vec::new(),
                    problem: None,
                    ports: Vec::new(),
                    ssh: None,
                    nets: Vec::new(),
                    tags: Vec::new(),
                    icon: None,
                });
                st.devices.len() - 1
            }
        };
        if st.baseline && !here_before && mac != adapter.mac {
            st.devices[i].fresh = true;
            new = Some(i);
        }
        if let Some(key) = &key {
            st.devices[i].join(key);
        }
        st.log.answered(n, ip, mac);
        let d = &mut st.devices[i];
        if d.seen != n {
            d.count = d.count.saturating_add(1);
        }
        d.seen = n;
        d.rtt = rtt;
        d.missed = 0;
        d.last = now;
        d.active = true;
        d.is_self = mac == adapter.mac;
        d.is_router = Some(ip) == adapter.gateway;
        ask = d.asked == 0 || (d.name.is_empty() && n >= d.asked + 5);
        if ask {
            d.asked = n;
            st.naming += 1;
        }
        let change = if new.is_some() {
            Some(Change::New)
        } else if back {
            Some(Change::Back)
        } else {
            None
        };
        let note = match (new.is_some(), was_away, last_seen) {
            (true, _, _) => Some(Event::New),
            (false, true, Some(t)) => Some(Event::Online { last_seen: t }),
            _ => None,
        };
        let logged = note.map(|e| (e, st.devices[i].clone()));
        let snapshot = change.map(|c| (st.devices[i].clone(), c));
        drop(st);
        if let Some((e, d)) = logged {
            s.note(&e, Some(&d));
        }
        if let Some((d, c)) = snapshot {
            crate::win::announce(s, &d, c);
        }
    }
    if ask {
        let _ = s
            .names
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .send((mac, ip, adapter.ip));
    }
    s.changed();
}

/// Addresses in the range that Windows heard on the link lately, but this scan didn't.
fn unheard(
    list: &[Device],
    near: &[net::Neighbour],
    n: u64,
    (lo, hi): (u32, u32),
    me: u32,
) -> Vec<u32> {
    near.iter()
        .filter_map(|x| {
            let ip = x.ip.filter(|ip| (lo..=hi).contains(ip) && *ip != me)?;
            let heard = list
                .iter()
                .any(|d| d.seen == n && d.ip == ip && d.mac == x.mac);
            (!heard).then_some(ip)
        })
        .collect()
}

/// Notes how each device seen in this session did in a finished scan.
fn record(
    list: &mut [Device],
    n: u64,
    (lo, hi): (u32, u32),
    gateway: Option<u32>,
    network: Option<&str>,
) {
    // When even the router was silent the trouble is most likely here, so that scan
    // says nothing about the others. A router that stays away stops counting as active.
    let blind = list.iter().any(|d| {
        Some(d.ip) == gateway
            && d.on(network)
            && (lo..=hi).contains(&d.ip)
            && d.active
            && d.seen > 0
            && d.seen != n
    });
    for d in list
        .iter_mut()
        .filter(|d| d.seen > 0 && (lo..=hi).contains(&d.ip) && d.on(network))
    {
        let here = d.seen == n;
        if !here {
            d.missed = d.missed.saturating_add(1);
        }
        if !blind {
            d.push_sample(match (here, d.rtt) {
                (false, _) => Sample::Miss,
                (true, None) => Sample::Here,
                (true, Some(ms)) => Sample::Ping(ms),
            });
        }
    }
}

/// A watched device or address that nothing was active on until now.
fn came_back(list: &[Device], watch: &[String], mac: Mac, ip: u32) -> bool {
    (store::watches_mac(watch, &mac) && !list.iter().any(|d| d.mac == mac && d.active))
        || (store::watches_ip(watch, ip) && !list.iter().any(|d| d.ip == ip && d.active))
}

/// Devices that moved off a watched address to another one, leaving it empty.
fn left_watched_ip(list: &[Device], n: u64, watch: &[String]) -> Vec<Device> {
    list.iter()
        .filter(|d| {
            d.active
                && d.seen != n
                && store::watches_ip(watch, d.ip)
                && !store::watches_mac(watch, &d.mac)
        })
        .filter(|d| {
            list.iter().any(|o| o.mac == d.mac && o.seen == n)
                && !list.iter().any(|o| o.ip == d.ip && o.seen == n)
        })
        .cloned()
        .collect()
}

/// A device that came back under another address keeps its history and text.
/// Returns who moved: hardware address, old and new address.
fn merge_moved(list: &mut Vec<Device>, n: u64) -> Vec<(Mac, u32, u32)> {
    let mut moves = Vec::new();
    let mut i = 0;
    while i < list.len() {
        let old = &list[i];
        let target = if old.seen != n {
            // The same hardware on another network is not a move.
            list.iter().position(|d| {
                d.mac == old.mac
                    && d.seen == n
                    && (old.nets.is_empty() || old.nets.iter().any(|k| d.on(Some(k))))
            })
        } else {
            None
        };
        let Some(t) = target else {
            i += 1;
            continue;
        };
        let old = list.remove(i);
        let d = &mut list[if t > i { t - 1 } else { t }];
        moves.push((d.mac, old.ip, d.ip));
        d.first = d.first.min(old.first);
        for k in &old.nets {
            d.join(k);
        }
        d.fresh |= old.fresh;
        d.count = d.count.saturating_add(old.count);
        if d.history.is_empty() {
            d.history = old.history;
        }
        if d.user.is_empty() {
            d.user = old.user;
        }
        if d.name.is_empty() {
            d.name = old.name;
        }
        if d.info.is_empty() {
            d.info = old.info;
        }
    }
    moves
}

fn name_worker(s: &Shared, jobs: &Mutex<Receiver<(Mac, u32, u32)>>) {
    loop {
        let job = jobs.lock().unwrap_or_else(|e| e.into_inner()).recv();
        let Ok((mac, ip, from)) = job else { return };
        let mut id = net::identify(from, ip);
        if from == ip && id.name.is_empty() {
            id.name = std::env::var("COMPUTERNAME").unwrap_or_default();
        }
        let ports = net::open_ports(ip);
        let ssh = net::ssh_port(ip);
        {
            let mut st = s.state();
            st.naming = st.naming.saturating_sub(1);
            if let Some(d) = st.devices.iter_mut().find(|d| d.mac == mac && d.ip == ip) {
                if !id.name.is_empty() {
                    d.name = id.name;
                }
                if !id.info.is_empty() {
                    d.info = id.info;
                }
                d.ports = ports;
                d.ssh = ssh;
            }
        }
        s.changed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_neighbours_this_scan_missed_inside_the_range_get_a_second_chance() {
        let heard = Device {
            mac: [1; 6],
            ip: 20,
            seen: 7,
            ..Default::default()
        };
        let near = |ip| net::Neighbour { mac: [1; 6], ip };
        let near = [
            near(Some(20)), // answered this scan
            near(Some(21)), // missed
            near(Some(10)), // this computer
            near(Some(99)), // outside the range
            near(None),     // IPv6 only
        ];
        assert_eq!(unheard(&[heard], &near, 7, (1, 50), 10), [21]);
    }

    fn dev(ip: u32, seen: u64, count: u32, user: &str) -> Device {
        Device {
            mac: [1; 6],
            ip,
            name: String::new(),
            info: String::new(),
            user: user.into(),
            tags: Vec::new(),
            icon: None,
            first: 10 + ip as u64,
            last: 20,
            count,
            active: true,
            seen,
            asked: 1,
            fresh: false,
            is_self: false,
            is_router: false,
            rtt: None,
            missed: 0,
            history: Vec::new(),
            problem: None,
            ports: Vec::new(),
            ssh: None,
            nets: Vec::new(),
        }
    }

    #[test]
    fn moved_device_keeps_history() {
        let mut v = vec![dev(1, 1, 5, "Tablet"), dev(2, 2, 1, "")];
        assert_eq!(merge_moved(&mut v, 2), [([1; 6], 1, 2)]);
        assert_eq!(v.len(), 1);
        assert_eq!(
            (v[0].ip, v[0].count, v[0].user.as_str(), v[0].first),
            (2, 6, "Tablet", 11)
        );
    }

    #[test]
    fn a_new_device_stays_new_when_it_moves() {
        let mut v = vec![dev(1, 1, 5, ""), dev(2, 2, 1, "")];
        v[0].fresh = true;
        merge_moved(&mut v, 2);
        assert!(v.len() == 1 && v[0].fresh);
    }

    #[test]
    fn two_addresses_at_once_stay_two_rows() {
        let mut v = vec![dev(1, 2, 5, ""), dev(2, 2, 1, "")];
        merge_moved(&mut v, 2);
        assert_eq!(v.len(), 2);
    }

    #[test]
    fn a_device_that_misses_scans_turns_amber() {
        let mut v = vec![dev(1, 1, 1, ""), dev(2, 1, 1, "")];
        for n in 1..=10 {
            v[0].seen = n;
            v[0].rtt = Some(7);
            if n % 2 == 1 {
                v[1].seen = n;
                v[1].missed = 0;
            }
            record(&mut v, n, (1, 9), None, None);
            assert_eq!(v[1].unstable(), n >= 5);
        }
        assert_eq!(
            (v[0].reliability(), v[0].unstable(), v[0].last_ping()),
            (Some(100), false, Some(7))
        );
        assert_eq!(
            (v[1].reliability(), v[1].missed, v[1].last_ping()),
            (Some(50), 1, None)
        );
        for n in 11..=60 {
            record(&mut v, n, (1, 9), None, None);
        }
        assert_eq!(
            (v[1].history.len(), v[1].reliability(), v[1].missed),
            (store::HISTORY, Some(0), 51)
        );
    }

    #[test]
    fn scans_without_the_router_do_not_count() {
        let mut v = vec![dev(1, 1, 1, ""), dev(2, 1, 1, "")];
        record(&mut v, 2, (1, 9), Some(1), None);
        assert!(v.iter().all(|d| d.history.is_empty() && d.missed == 1));
        v[0].active = false; // gone for good: the others count again
        record(&mut v, 3, (1, 9), Some(1), None);
        assert_eq!(v[1].history, [Sample::Miss]);
        // Not seen in this session: no score at all.
        let mut old = [dev(3, 0, 1, "")];
        record(&mut old, 3, (1, 9), None, None);
        assert_eq!(old[0].reliability(), None);
    }

    #[test]
    fn new_columns_sit_after_the_maker() {
        let c: Vec<_> = store::default_columns().iter().map(|c| c.col).collect();
        assert_eq!(
            c[4..8],
            [
                store::Col::Company,
                store::Col::Ping,
                store::Col::Reliability,
                store::Col::History
            ]
        );
        assert!(
            store::Col::ALL
                .iter()
                .enumerate()
                .all(|(i, c)| *c as usize == i)
        );
    }

    #[test]
    fn watched_devices_come_back_once() {
        let mac = vec!["01-01-01-01-01-01".to_owned()];
        let ip = vec![net::ip_str(1)];
        let mut off = dev(1, 1, 1, "");
        off.active = false;
        assert!(came_back(&[off.clone()], &mac, [1; 6], 1));
        assert!(came_back(&[off.clone()], &mac, [1; 6], 9)); // under a new address
        assert!(came_back(&[off.clone()], &ip, [1; 6], 1));
        assert!(!came_back(&[off], &[], [1; 6], 1)); // not watched
        assert!(!came_back(&[dev(1, 1, 1, "")], &mac, [1; 6], 2)); // only moved
    }

    #[test]
    fn leaving_a_watched_address_is_noticed() {
        let list = [dev(1, 1, 1, ""), dev(2, 2, 1, "")];
        assert_eq!(left_watched_ip(&list, 2, &[net::ip_str(1)]).len(), 1);
        assert!(left_watched_ip(&list, 2, &[net::ip_str(2)]).is_empty());
        assert!(left_watched_ip(&list, 2, &["01-01-01-01-01-01".to_owned()]).is_empty());
    }

    #[test]
    fn watch_entries_are_written_one_way() {
        assert_eq!(
            store::watch_entry(" 192.168.0.9 ").as_deref(),
            Some("192.168.0.9")
        );
        assert_eq!(
            store::watch_entry("aa:bb:cc:dd:ee:ff"),
            store::watch_entry("AA-BB-CC-DD-EE-FF")
        );
        assert_eq!(store::watch_entry("printer"), None);
    }

    #[test]
    fn bad_ranges_are_refused() {
        let c = Config {
            custom_range: true,
            range_from: "x".into(),
            ..Default::default()
        };
        let (_, (lo, hi), e) = plan(&c);
        assert!(lo > hi && !e.is_empty());
    }

    #[test]
    fn the_same_device_on_another_network_is_not_a_move() {
        let at = |ip: u32, seen: u64, net: &str| {
            let mut d = start_demo().state().devices[1].clone();
            (d.ip, d.seen) = (ip, seen);
            d.nets = vec![net.to_owned()];
            d
        };
        let mut list = vec![at(1, 0, "home"), at(2, 3, "cafe")];
        assert!(merge_moved(&mut list, 3).is_empty());
        assert_eq!(list.len(), 2);
        record(&mut list, 4, (0, 9), None, Some("cafe"));
        assert_eq!((list[0].missed, list[1].missed), (0, 1));
    }

    #[test]
    fn a_list_saved_before_networks_joins_the_first_one_found() {
        let s = start_demo();
        let mut st = s.state();
        let network = Network::new(st.devices[0].ip, 24, None);
        st.arrive(&network);
        let key = network.key();
        assert!(st.devices.iter().all(|d| d.on(Some(&key))));
        let other = Network::new(0x0a00_0001, 8, None);
        st.arrive(&other);
        assert!(!st.baseline);
    }
}
