//! Measures the internet connection against Cloudflare's speed test now and then, and writes
//! the result to the activity log.
// Without the feature only the settings remain; the measuring parts are left unused.
#![cfg_attr(not(feature = "speed-test"), allow(dead_code))]

use crate::engine::Shared;
use crate::journal::Event;
use std::ops::RangeInclusive;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Minutes allowed between tests: often enough to see a bad hour, rarely enough to spare data.
pub const MINUTES: RangeInclusive<u32> = 30..=1440;
/// Download sizes in bytes, tried in turn until one takes long enough to say something.
const DOWN_SIZES: [u64; 4] = [100_000, 1_000_000, 10_000_000, 25_000_000];
const UP_SIZES: [u64; 3] = [100_000, 1_000_000, 10_000_000];
/// A transfer this long measures the line well; larger ones would only use more data.
const ENOUGH: Duration = Duration::from_secs(2);
/// Smaller transfers are over before the connection reaches its speed, so they don't count.
const COUNTED_BYTES: u64 = 1_000_000;
/// Round trips timed for the latency.
const PINGS: usize = 8;
/// The first scheduled test waits until the program has settled.
const FIRST_WAIT_SECS: u64 = 60;
/// How often the scheduler looks whether a test is due.
const LOOK: Duration = Duration::from_secs(20);
/// Megabytes one test moves at most, both ways together.
pub const MOST_MB: u64 = 48;

/// What one test found.
#[derive(Clone, Debug, PartialEq)]
pub struct Speed {
    pub down_mbps: f64,
    pub up_mbps: f64,
    pub latency_ms: f64,
    pub jitter_ms: f64,
    /// Cloudflare's code for the data centre that answered, such as "FRA".
    pub place: String,
}

impl Speed {
    pub fn text(&self) -> String {
        let place = if self.place.is_empty() {
            String::new()
        } else {
            format!(", Cloudflare {}", self.place)
        };
        format!(
            "Down {:.1} Mbit/s, up {:.1} Mbit/s, latency {:.0} ms, jitter {:.1} ms{place}",
            self.down_mbps, self.up_mbps, self.latency_ms, self.jitter_ms
        )
    }
}

#[derive(Clone)]
pub enum Status {
    Idle,
    Testing,
    /// When it finished, and what it found.
    Done(u64, Speed),
    Failed(u64, String),
    /// Not tested, and why.
    Skipped(u64, String),
}

static STATUS: Mutex<Status> = Mutex::new(Status::Idle);
static BUSY: AtomicBool = AtomicBool::new(false);

pub fn status() -> Status {
    STATUS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn tell(s: &Shared, st: Status) {
    *STATUS.lock().unwrap_or_else(|e| e.into_inner()) = st;
    if let Some(c) = s.ctx.get() {
        c.request_repaint();
    }
}

/// Tests whenever the settings ask for it.
pub fn start(s: Arc<Shared>) {
    if !cfg!(feature = "speed-test") {
        return;
    }
    std::thread::spawn(move || {
        let mut last = crate::win::now();
        let mut waited_first = false;
        loop {
            std::thread::sleep(LOOK);
            let (on, minutes) = {
                let c = s.config();
                (c.log_on && c.speed_test, c.speed_minutes)
            };
            let now = crate::win::now();
            let wait = if waited_first {
                u64::from(minutes) * 60
            } else {
                FIRST_WAIT_SECS
            };
            if on && due(last, now, wait) {
                waited_first = true;
                last = now;
                run(&s, true);
            }
        }
    });
}

/// The button: tests at once, also on a metered connection, since someone asked.
pub fn test_now(s: Arc<Shared>) {
    std::thread::spawn(move || run(&s, false));
}

/// Is the time since the last test at least the wait? A clock set back counts as due.
fn due(last: u64, now: u64, wait_secs: u64) -> bool {
    now < last || now - last >= wait_secs
}

/// One test at a time; the result goes to the log.
fn run(s: &Shared, scheduled: bool) {
    if BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    if scheduled && metered() {
        let why = "the connection is metered".to_owned();
        tell(s, Status::Skipped(crate::win::now(), why));
        BUSY.store(false, Ordering::Release);
        return;
    }
    tell(s, Status::Testing);
    let st = match measure() {
        Ok(speed) => {
            s.note(&Event::Speed(speed.text()), None);
            Status::Done(crate::win::now(), speed)
        }
        Err(why) => {
            s.note(&Event::SpeedFailed(why.clone()), None);
            Status::Failed(crate::win::now(), why)
        }
    };
    tell(s, st);
    BUSY.store(false, Ordering::Release);
}

/// Megabits a second.
fn mbps(bytes: u64, took: Duration) -> f64 {
    let secs = took.as_secs_f64().max(1e-3);
    bytes as f64 * 8.0 / secs / 1e6
}

/// The fastest transfer large enough to count, or the largest one when none is.
fn speed(samples: &[(u64, Duration)]) -> Option<f64> {
    let counted = samples.iter().filter(|(b, _)| *b >= COUNTED_BYTES);
    let best = counted.map(|&(b, t)| mbps(b, t)).reduce(f64::max);
    best.or_else(|| {
        let &(b, t) = samples.iter().max_by_key(|(b, _)| *b)?;
        Some(mbps(b, t))
    })
}

/// Transfers growing sizes until one takes long enough, stopping at the first error.
fn ladder(
    sizes: &[u64],
    mut transfer: impl FnMut(u64) -> Result<Duration, String>,
) -> Result<Vec<(u64, Duration)>, String> {
    let mut done = Vec::new();
    for &size in sizes {
        let took = transfer(size)?;
        done.push((size, took));
        if took >= ENOUGH {
            break;
        }
    }
    Ok(done)
}

/// The middle round trip in milliseconds, and the mean change from one to the next.
fn latency_and_jitter(trips: &[Duration]) -> Option<(f64, f64)> {
    // Through nanoseconds, so whole milliseconds stay whole.
    let ms: Vec<f64> = trips.iter().map(|t| t.as_nanos() as f64 / 1e6).collect();
    let mut sorted = ms.clone();
    sorted.sort_by(f64::total_cmp);
    let mid = *sorted.get(sorted.len() / 2)?;
    let steps: Vec<f64> = ms.windows(2).map(|w| (w[1] - w[0]).abs()).collect();
    let jitter = if steps.is_empty() {
        0.0
    } else {
        steps.iter().sum::<f64>() / steps.len() as f64
    };
    Some((mid, jitter))
}

/// Windows says the connection costs by the byte, roams or nears its data limit.
#[cfg(feature = "speed-test")]
fn metered() -> bool {
    use windows::Win32::Networking::NetworkListManager::{
        INetworkCostManager, NLM_CONNECTION_COST_APPROACHINGDATALIMIT, NLM_CONNECTION_COST_FIXED,
        NLM_CONNECTION_COST_OVERDATALIMIT, NLM_CONNECTION_COST_ROAMING,
        NLM_CONNECTION_COST_VARIABLE, NetworkListManager,
    };
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
    };
    let costly = [
        NLM_CONNECTION_COST_FIXED,
        NLM_CONNECTION_COST_VARIABLE,
        NLM_CONNECTION_COST_ROAMING,
        NLM_CONNECTION_COST_OVERDATALIMIT,
        NLM_CONNECTION_COST_APPROACHINGDATALIMIT,
    ]
    .iter()
    .fold(0, |all, c| all | c.0 as u32);
    let mut cost = 0u32;
    // SAFETY: COM is set up for this thread before the object is made; a second call on the
    // same thread only adds a reference. `cost` outlives the call that writes it, and a null
    // address asks about the machine's internet connection as a whole.
    let asked = unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL)
            .and_then(|m: INetworkCostManager| m.GetCost(&mut cost, std::ptr::null()))
    };
    // When Windows can't say, testing is the better guess: the setting was turned on.
    asked.is_ok() && cost & costly != 0
}

#[cfg(not(feature = "speed-test"))]
fn metered() -> bool {
    false
}

#[cfg(not(feature = "speed-test"))]
fn measure() -> Result<Speed, String> {
    Err("this build has no speed test".into())
}

#[cfg(feature = "speed-test")]
const HOST: &str = "https://speed.cloudflare.com";

#[cfg(feature = "speed-test")]
fn agent() -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(true)
        .user_agent("NetScan-speedtest")
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .into()
}

#[cfg(feature = "speed-test")]
fn measure() -> Result<Speed, String> {
    use std::time::Instant;
    let agent = agent();
    let fail = |e: ureq::Error| match e {
        ureq::Error::StatusCode(code) => format!("Cloudflare answered {code}"),
        ureq::Error::Timeout(_) => "Cloudflare did not answer in time".to_owned(),
        e => format!("no connection to Cloudflare ({e})"),
    };
    let down = |bytes: u64| format!("{HOST}/__down?bytes={bytes}");
    // Reading each answer to its end lets the next request use the same connection.
    let ask = |url: String| {
        let mut r = agent.get(url).call().map_err(fail)?;
        r.body_mut().read_to_vec().map_err(fail)?;
        Ok::<_, String>(r)
    };
    // The first request also opens the connection, so it is not timed.
    let first = ask(down(0))?;
    let place = first
        .headers()
        .get("cf-meta-colo")
        .and_then(|v| v.to_str().ok())
        .filter(|v| v.len() <= 8 && v.bytes().all(|b| b.is_ascii_alphanumeric()))
        .unwrap_or_default()
        .to_owned();
    let mut trips = Vec::with_capacity(PINGS);
    for _ in 0..PINGS {
        let start = Instant::now();
        ask(down(0))?;
        trips.push(start.elapsed());
    }
    let (latency_ms, jitter_ms) = latency_and_jitter(&trips).ok_or("no round trips")?;
    // From the first byte to the last, so the wait for the answer is not counted as transfer.
    let got = ladder(&DOWN_SIZES, |bytes| {
        let mut r = agent.get(down(bytes)).call().map_err(fail)?;
        let start = Instant::now();
        let mut body = r.body_mut().with_config().limit(bytes + 1).reader();
        let n = std::io::copy(&mut body, &mut std::io::sink()).map_err(|e| e.to_string())?;
        if n != bytes {
            return Err("the download was cut short".into());
        }
        Ok(start.elapsed())
    })?;
    let latency = Duration::from_secs_f64(latency_ms / 1e3);
    let sent = ladder(&UP_SIZES, |bytes| {
        let data = vec![0u8; bytes as usize];
        let start = Instant::now();
        let mut r = agent
            .post(format!("{HOST}/__up"))
            .send(&data[..])
            .map_err(fail)?;
        r.body_mut().read_to_vec().map_err(fail)?;
        // The answer only comes after the round trip, which is no part of the upload.
        Ok(start.elapsed().saturating_sub(latency))
    })?;
    Ok(Speed {
        down_mbps: speed(&got).ok_or("nothing was downloaded")?,
        up_mbps: speed(&sent).ok_or("nothing was uploaded")?,
        latency_ms,
        jitter_ms,
        place,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn close(a: Option<f64>, b: f64) -> bool {
        a.is_some_and(|a| (a - b).abs() < 1e-6)
    }

    #[test]
    fn ten_megabytes_in_a_second_is_eighty_megabits() {
        assert!(close(Some(mbps(10_000_000, ms(1000))), 80.0));
        assert!(mbps(1, Duration::ZERO).is_finite());
    }

    #[test]
    fn small_warm_up_transfers_do_not_count() {
        // The 100 kB one looks fastest, but it was over before the line was up to speed.
        let samples = [
            (100_000, ms(1)),
            (1_000_000, ms(100)),
            (10_000_000, ms(800)),
        ];
        assert!(close(speed(&samples), 100.0));
        assert!(close(speed(&[(100_000, ms(100))]), 8.0));
        assert_eq!(speed(&[]), None);
    }

    #[test]
    fn the_ladder_stops_once_a_transfer_takes_long_enough() {
        let mut asked = Vec::new();
        let done = ladder(&DOWN_SIZES, |b| {
            asked.push(b);
            Ok(if b >= 1_000_000 { ENOUGH } else { ms(10) })
        })
        .unwrap();
        assert_eq!(asked, [100_000, 1_000_000]);
        assert_eq!(done.len(), 2);
        let err = ladder(&UP_SIZES, |_| Err("down".into()));
        assert_eq!(err, Err("down".to_owned()));
    }

    #[test]
    fn latency_is_the_middle_trip_and_jitter_the_mean_step() {
        let (lat, jit) = latency_and_jitter(&[ms(10), ms(14), ms(12), ms(40), ms(12)]).unwrap();
        assert!(close(Some(lat), 12.0) && close(Some(jit), (4.0 + 2.0 + 28.0 + 28.0) / 4.0));
        assert_eq!(latency_and_jitter(&[]), None);
        assert_eq!(latency_and_jitter(&[ms(5)]), Some((5.0, 0.0)));
    }

    #[test]
    fn a_test_is_due_after_the_wait_or_when_the_clock_went_back() {
        assert!(!due(1000, 1000 + 1799, 1800));
        assert!(due(1000, 1000 + 1800, 1800));
        assert!(due(1000, 500, 1800));
    }

    #[test]
    fn a_result_reads_as_one_line() {
        let s = Speed {
            down_mbps: 245.26,
            up_mbps: 41.0,
            latency_ms: 12.4,
            jitter_ms: 1.42,
            place: "RIX".into(),
        };
        assert_eq!(
            s.text(),
            "Down 245.3 Mbit/s, up 41.0 Mbit/s, latency 12 ms, jitter 1.4 ms, Cloudflare RIX"
        );
    }

    #[test]
    fn the_largest_test_stays_under_the_stated_size() {
        let all: u64 = DOWN_SIZES.iter().chain(&UP_SIZES).sum();
        assert!(all <= MOST_MB * 1_000_000);
    }

    /// Needs the internet: cargo test -- --ignored
    #[test]
    #[ignore = "needs the internet"]
    #[cfg(feature = "speed-test")]
    fn cloudflare_measures_this_connection() {
        let s = measure().unwrap();
        println!("{}", s.text());
        assert!(s.down_mbps > 0.0 && s.up_mbps > 0.0 && s.latency_ms > 0.0);
        let _ = metered();
    }
}
