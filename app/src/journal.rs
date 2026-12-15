//! The activity log: devices joining, leaving and moving, one text file a day.

use crate::net;
use crate::store::{self, Config, Device};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

const PREFIX: &str = "activity-";
const SUFFIX: &str = ".log";
/// Tabs between the fields, so a spreadsheet opens the file as columns.
const HEADER: &str = "Time\tEvent\tDevice\tIP address\tMAC address\tDetails\r\n";
const DATE_LEN: usize = "2026-12-08".len();
pub const MB: u64 = 1024 * 1024;
/// Days the settings may keep, where 0 is forever.
pub const DAYS: RangeInclusive<u32> = 0..=3650;
/// Megabytes the log may take before it stops.
pub const SIZES_MB: RangeInclusive<u32> = 1..=100_000;
const DAY_SECS: u64 = 86_400;

pub enum Event {
    Started,
    New,
    /// Here again; the time it was last seen, or 0.
    Online {
        last_seen: u64,
    },
    /// Silent for this many scans in a row.
    Offline {
        missed: u32,
    },
    /// The address it had before.
    Moved {
        from: u32,
    },
    /// Another adapter or range.
    Network(String),
    /// What an internet speed test measured.
    Speed(String),
    /// Why it could not measure.
    SpeedFailed(String),
}

impl Event {
    fn word(&self) -> &'static str {
        match self {
            Event::Started => "STARTED",
            Event::New => "NEW",
            Event::Online { .. } => "ONLINE",
            Event::Offline { .. } => "OFFLINE",
            Event::Moved { .. } => "IP CHANGED",
            Event::Network(_) => "NETWORK",
            Event::Speed(_) => "SPEED TEST",
            Event::SpeedFailed(_) => "SPEED TEST FAILED",
        }
    }

    fn detail(&self, now: u64) -> String {
        match self {
            Event::Started => format!("NetScan {} started", env!("CARGO_PKG_VERSION")),
            Event::New => "First time on this network".into(),
            Event::Online { last_seen } if (1..now).contains(last_seen) => {
                format!("Away {}", span(now - last_seen))
            }
            Event::Online { .. } => String::new(),
            Event::Offline { missed } => format!("No answer in {missed} scans"),
            Event::Moved { from } => format!("Was {}", net::ip_str(*from)),
            Event::Network(text) | Event::Speed(text) | Event::SpeedFailed(text) => clean(text),
        }
    }
}

pub fn folder() -> Option<PathBuf> {
    Some(store::dir()?.join("logs"))
}

/// Is this device's activity logged at all?
pub fn wants(cfg: &Config, d: &Device) -> bool {
    cfg.log_on
        && !tagged(&cfg.log_skip, d)
        && (cfg.log_all
            || (cfg.log_watched && store::watches(&cfg.watch, d))
            || (cfg.log_new && d.fresh)
            || tagged(&cfg.log_tags, d))
}

/// Does the device's own text or name have one of the words, given apart by commas or spaces?
fn tagged(words: &str, d: &Device) -> bool {
    let (user, name) = (d.user.to_lowercase(), d.name.to_lowercase());
    words
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .any(|w| user.contains(&w) || name.contains(&w))
}

#[derive(Default)]
pub struct Journal {
    /// Bytes the log files take, counted when first needed.
    used: Option<u64>,
    /// The day and the number of days kept when old files were last cleared away.
    tidied: Option<(String, u32)>,
    /// The size limit was reached and nothing more is written.
    pub full: bool,
}

impl Journal {
    pub fn note(&mut self, cfg: &Config, now: u64, ev: &Event, d: Option<&Device>) {
        if !cfg.log_on {
            return;
        }
        let (Some(dir), Some((date, time))) = (folder(), crate::win::stamp(now)) else {
            return;
        };
        let body = format!("{}\t{}\t{}", ev.word(), who(d), ev.detail(now));
        let cut = || cutoff(now, cfg.log_days);
        let _ = self.add(&dir, cfg, (&date, &time), &body, cut);
    }

    /// Adds one line, unless that would take the log past its size limit.
    fn add(
        &mut self,
        dir: &Path,
        cfg: &Config,
        (date, time): (&str, &str),
        body: &str,
        cutoff: impl FnOnce() -> Option<String>,
    ) -> std::io::Result<()> {
        let today = (date.to_owned(), cfg.log_days);
        if self.tidied.as_ref() != Some(&today) {
            if let Some(c) = cutoff() {
                remove_before(dir, &c);
            }
            self.tidied = Some(today);
            self.used = None;
        }
        let used = *self.used.get_or_insert_with(|| size(dir));
        let file = dir.join(format!("{PREFIX}{date}{SUFFIX}"));
        let head = if file.exists() { "" } else { HEADER };
        let mut text = format!("{head}{date} {time}\t{body}\r\n");
        let was_full = self.full;
        self.full = used + text.len() as u64 > cfg.log_max_mb as u64 * MB;
        if self.full {
            if was_full {
                return Ok(());
            }
            // One last line says why the log ends here; it may go a little over.
            let why = format!("Reached {} MB; logging stopped", cfg.log_max_mb);
            text = format!("{head}{date} {time}\tLOG FULL\t\t\t\t{why}\r\n");
        }
        fs::create_dir_all(dir)?;
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(&file)?
            .write_all(text.as_bytes())?;
        self.used = Some(used + text.len() as u64);
        Ok(())
    }

    /// Deletes every log file.
    pub fn clear(&mut self) {
        if let Some(dir) = folder() {
            for f in log_files(&dir) {
                let _ = fs::remove_file(f.0);
            }
        }
        *self = Self::default();
    }
}

/// The bytes all log files take together.
pub fn total() -> u64 {
    folder().map_or(0, |d| size(&d))
}

fn size(dir: &Path) -> u64 {
    log_files(dir).iter().map(|f| f.2).sum()
}

/// Path, date and size of each log file.
fn log_files(dir: &Path) -> Vec<(PathBuf, String, u64)> {
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    entries
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let date = name.strip_prefix(PREFIX)?.strip_suffix(SUFFIX)?;
            (date.len() == DATE_LEN).then_some(())?;
            Some((e.path(), date.to_owned(), e.metadata().ok()?.len()))
        })
        .collect()
}

/// The first day still kept, or none when everything is kept.
fn cutoff(now: u64, days: u32) -> Option<String> {
    let back = (days.checked_sub(1)? as u64) * DAY_SECS;
    Some(crate::win::stamp(now.saturating_sub(back))?.0)
}

/// Dates written as 2026-12-08 sort like the days they are.
fn remove_before(dir: &Path, first_kept: &str) {
    for (path, date, _) in log_files(dir) {
        if date.as_str() < first_kept {
            let _ = fs::remove_file(path);
        }
    }
}

/// Name, IP and MAC address, or three empty fields.
fn who(d: Option<&Device>) -> String {
    d.map_or("\t\t".into(), |d| {
        format!(
            "{}\t{}\t{}",
            clean(&d.label()),
            net::ip_str(d.ip),
            net::mac_str(&d.mac)
        )
    })
}

/// Names come from the network: a tab or line break in one must not start a new field or line.
fn clean(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_owned()
}

/// A length of time the way people say it.
fn span(secs: u64) -> String {
    let (d, h, m) = (secs / DAY_SECS, secs / 3600 % 24, secs / 60 % 60);
    match (d, h, m) {
        (0, 0, 0) => format!("{secs} s"),
        (0, 0, _) => format!("{m} min"),
        (0, _, 0) => format!("{h} h"),
        (0, _, _) => format!("{h} h {m} min"),
        (1, _, _) => format!("1 day {h} h"),
        _ => format!("{d} days {h} h"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("netscan-log-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn config(max_mb: u32) -> Config {
        Config {
            log_on: true,
            log_max_mb: max_mb,
            ..Default::default()
        }
    }

    #[test]
    fn each_day_gets_its_own_file_with_a_header() {
        let dir = temp("days");
        let mut j = Journal::default();
        let cfg = config(1);
        for date in ["2026-12-07", "2026-12-08", "2026-12-08"] {
            j.add(&dir, &cfg, (date, "10:00:00"), "NEW\ta\tb\tc\td", || None)
                .unwrap();
        }
        let text = fs::read_to_string(dir.join("activity-2026-12-08.log")).unwrap();
        assert_eq!(text.matches("Time\tEvent").count(), 1);
        assert_eq!(text.lines().count(), 3);
        assert_eq!(log_files(&dir).len(), 2);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn days_before_the_ones_kept_are_deleted() {
        let dir = temp("keep");
        let mut j = Journal::default();
        let cfg = config(1);
        for date in ["2026-11-01", "2026-12-01", "2026-12-08"] {
            j.add(&dir, &cfg, (date, "10:00:00"), "NEW", || None)
                .unwrap();
        }
        fs::write(dir.join("notes.txt"), "mine").unwrap();
        j.tidied = None;
        j.add(&dir, &cfg, ("2026-12-08", "11:00:00"), "NEW", || {
            Some("2026-12-01".into())
        })
        .unwrap();
        let mut left: Vec<String> = log_files(&dir).into_iter().map(|f| f.1).collect();
        left.sort();
        assert_eq!(left, ["2026-12-01", "2026-12-08"]);
        assert!(dir.join("notes.txt").exists(), "other files stay");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_full_log_says_so_once_and_stops() {
        let dir = temp("full");
        let mut j = Journal::default();
        let cfg = config(1);
        let long = "x".repeat(400 * 1024);
        for _ in 0..5 {
            j.add(&dir, &cfg, ("2026-12-08", "10:00:00"), &long, || None)
                .unwrap();
        }
        let text = fs::read_to_string(dir.join("activity-2026-12-08.log")).unwrap();
        assert_eq!(text.matches("LOG FULL").count(), 1);
        assert!(j.full && text.len() as u64 <= MB);
        // A higher limit lets it go on.
        j.add(&dir, &config(2), ("2026-12-08", "10:00:01"), "NEW", || None)
            .unwrap();
        assert!(!j.full);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn names_from_the_network_cannot_break_a_line() {
        assert_eq!(clean(" a\tb\r\nc "), "a b  c");
    }

    #[test]
    fn spans_read_the_way_people_say_them() {
        assert_eq!(span(42), "42 s");
        assert_eq!(span(35 * 60), "35 min");
        assert_eq!(span(2 * 3600), "2 h");
        assert_eq!(span(2 * 3600 + 5 * 60), "2 h 5 min");
        assert_eq!(span(DAY_SECS + 3 * 3600), "1 day 3 h");
        assert_eq!(span(3 * DAY_SECS), "3 days 0 h");
    }

    fn device(user: &str) -> Device {
        Device {
            mac: [1; 6],
            ip: 5,
            user: user.to_owned(),
            ..Default::default()
        }
    }

    #[test]
    fn new_devices_are_logged_until_they_are_seen() {
        let mut d = device("");
        d.fresh = true;
        let mut cfg = config(1);
        assert!(wants(&cfg, &d));
        cfg.log_new = false;
        assert!(!wants(&cfg, &d));
        cfg.log_new = true;
        d.fresh = false;
        assert!(!wants(&cfg, &d));
    }

    #[test]
    fn tagged_devices_are_logged_too() {
        let mut cfg = config(1);
        cfg.log_tags = "#iot, printer".into();
        assert!(wants(&cfg, &device("Kitchen plug #IoT")));
        assert!(wants(&cfg, &device("Office printer")));
        assert!(!wants(&cfg, &device("Laptop")));
    }

    #[test]
    fn a_skip_word_keeps_a_device_out_of_the_log_whatever_else_says() {
        let d = device("Guest phone #nolog");
        let mut cfg = config(1);
        cfg.log_all = true;
        cfg.watch = vec![net::mac_str(&d.mac)];
        cfg.log_skip = "#nolog".into();
        assert!(!wants(&cfg, &d));
        assert!(wants(&cfg, &device("Laptop")));
    }

    #[test]
    fn empty_tag_lists_match_nothing() {
        let mut cfg = config(1);
        cfg.log_tags = " , ".into();
        cfg.log_skip = ",".into();
        assert!(!wants(&cfg, &device("anything")));
        cfg.log_all = true;
        assert!(wants(&cfg, &device("anything")));
    }

    #[test]
    fn only_monitored_devices_are_logged_unless_all_are_asked_for() {
        let d = device("");
        let mut cfg = config(1);
        assert!(!wants(&cfg, &d));
        cfg.watch = vec![net::mac_str(&d.mac)];
        assert!(wants(&cfg, &d));
        cfg.log_watched = false;
        assert!(!wants(&cfg, &d));
        cfg.watch.clear();
        cfg.log_all = true;
        assert!(wants(&cfg, &d));
        cfg.log_on = false;
        assert!(!wants(&cfg, &d));
    }

    #[test]
    fn keeping_forever_deletes_nothing() {
        assert_eq!(cutoff(1_800_000_000, 0), None);
    }
}
