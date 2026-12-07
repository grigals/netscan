//! Trace route: the routers on the way to an address, asked again every second, as MTR does.

use crate::net::{self, Adapter, HopAnswer};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// The farthest a route is followed.
pub const MAX_HOPS: u8 = 30;
const TIMEOUT_MS: u32 = 1000;
const ROUND: Duration = Duration::from_secs(1);

/// One router on the way, or the destination.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Hop {
    /// Who answered last; none while it never did.
    pub addr: Option<u32>,
    pub name: String,
    pub sent: u32,
    pub lost: u32,
    pub last: Option<u32>,
    pub best: Option<u32>,
    pub worst: Option<u32>,
    total_ms: u64,
    /// The address whose name was asked for.
    asked: Option<u32>,
}

impl Hop {
    /// Notes one answer, or that none came.
    pub fn record(&mut self, answer: Option<(u32, u32)>) {
        self.sent += 1;
        let Some((from, ms)) = answer else {
            self.lost += 1;
            self.last = None;
            return;
        };
        if self.addr != Some(from) {
            // Another router answers now: its name is not known yet.
            self.name.clear();
        }
        self.addr = Some(from);
        self.last = Some(ms);
        self.best = Some(self.best.map_or(ms, |b| b.min(ms)));
        self.worst = Some(self.worst.map_or(ms, |w| w.max(ms)));
        self.total_ms += ms as u64;
    }

    /// Lost answers, in percent.
    pub fn loss(&self) -> u32 {
        (self.lost * 100).checked_div(self.sent).unwrap_or(0)
    }

    pub fn average(&self) -> Option<u32> {
        let got = (self.sent - self.lost) as u64;
        (got > 0).then(|| (self.total_ms / got) as u32)
    }
}

#[derive(Default, Debug)]
pub struct Trace {
    pub hops: Vec<Hop>,
    /// The hop that is the destination, once it answered.
    pub reached: Option<usize>,
    pub rounds: u32,
}

impl Trace {
    /// How many hops the next round asks.
    pub fn depth(&self) -> u8 {
        self.reached.map_or(MAX_HOPS, |r| (r + 1) as u8)
    }

    /// Notes one round: what came back for each number of hops, nearest first.
    pub fn round(&mut self, answers: &[Option<HopAnswer>]) {
        self.rounds += 1;
        // Beyond the destination nothing is asked or kept.
        // A destination that stays silent once keeps its place.
        let hit = answers.iter().position(|a| a.is_some_and(|a| a.reached));
        if hit.is_some() {
            self.reached = hit;
        }
        let end = hit.map_or(answers.len(), |i| i + 1);
        self.hops
            .resize_with(end.max(self.hops.len()), Hop::default);
        self.hops.truncate(end);
        for (hop, a) in self.hops.iter_mut().zip(answers) {
            hop.record(a.map(|a| (a.from, a.ms)));
        }
    }

    /// The hops worth showing: up to the last one that ever answered.
    pub fn shown(&self) -> &[Hop] {
        let n = self
            .hops
            .iter()
            .rposition(|h| h.addr.is_some())
            .map_or(0, |i| i + 1);
        &self.hops[..n]
    }

    /// Made-up hops for pictures, on documentation addresses.
    pub fn demo() -> Self {
        let mut t = Trace::default();
        let route = [
            "192.168.1.1",
            "10.20.0.1",
            "",
            "198.51.100.17",
            "203.0.113.9",
        ];
        for round in 0..40u32 {
            let answers: Vec<Option<HopAnswer>> = route
                .iter()
                .enumerate()
                .map(|(i, ip)| {
                    let from = net::parse_ip(ip)?;
                    let i = i as u32;
                    let lost = (i == 1 && round % 9 == 4) || (i == 4 && round % 13 == 7);
                    (!lost).then_some(HopAnswer {
                        from,
                        ms: 1 + i * 6 + (round * 7 + i * 3) % (2 + i * 3),
                        reached: i == 4,
                    })
                })
                .collect();
            t.round(&answers);
        }
        t.hops[0].name = "router".into();
        t.hops[3].name = "edge.example.net".into();
        t.hops[4].name = "www.example.com".into();
        t
    }
}

/// A trace that runs on its own thread until it is dropped.
pub struct Tracer {
    pub dest: u32,
    trace: Arc<Mutex<Trace>>,
    stop: Arc<AtomicBool>,
}

impl Tracer {
    /// Starts asking; `changed` is called after every round.
    pub fn start(dest: u32, adapter: Adapter, changed: impl Fn() + Send + Sync + 'static) -> Self {
        let t = Tracer {
            dest,
            trace: Arc::default(),
            stop: Arc::default(),
        };
        let (trace, stop) = (t.trace.clone(), t.stop.clone());
        let changed = Arc::new(changed);
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                let start = Instant::now();
                let depth = lock(&trace).depth();
                let answers = ask(dest, &adapter, depth);
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                let unnamed: Vec<(usize, u32)> = {
                    let mut t = lock(&trace);
                    t.round(&answers);
                    t.hops
                        .iter_mut()
                        .enumerate()
                        .filter(|(_, h)| h.addr.is_some() && h.asked != h.addr)
                        .filter_map(|(i, h)| {
                            h.asked = h.addr;
                            Some((i, h.addr?))
                        })
                        .collect()
                };
                // Names come later, so a slow DNS server never holds up a round.
                name(&trace, unnamed, changed.clone());
                changed();
                std::thread::sleep(ROUND.saturating_sub(start.elapsed()));
            }
        });
        t
    }

    /// Made-up hops, nothing is sent.
    pub fn demo(dest: u32) -> Self {
        Tracer {
            dest,
            trace: Arc::new(Mutex::new(Trace::demo())),
            stop: Arc::new(AtomicBool::new(true)),
        }
    }

    pub fn trace(&self) -> MutexGuard<'_, Trace> {
        lock(&self.trace)
    }
}

impl Drop for Tracer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn lock(t: &Mutex<Trace>) -> MutexGuard<'_, Trace> {
    t.lock().unwrap_or_else(|e| e.into_inner())
}

/// One round: every number of hops at the same time.
fn ask(dest: u32, adapter: &Adapter, depth: u8) -> Vec<Option<HopAnswer>> {
    std::thread::scope(|s| {
        let asks: Vec<_> = (1..=depth)
            .map(|ttl| s.spawn(move || net::hop(dest, adapter, ttl, TIMEOUT_MS)))
            .collect();
        asks.into_iter().map(|a| a.join().ok().flatten()).collect()
    })
}

/// Looks up the names of routers, each on its own thread.
fn name(
    trace: &Arc<Mutex<Trace>>,
    hops: Vec<(usize, u32)>,
    changed: Arc<impl Fn() + Send + Sync + 'static>,
) {
    for (i, ip) in hops {
        let (trace, changed) = (trace.clone(), changed.clone());
        std::thread::spawn(move || {
            let found = net::dns_name(ip).unwrap_or_else(|| net::ip_str(ip));
            let mut t = lock(&trace);
            if let Some(h) = t.hops.get_mut(i).filter(|h| h.addr == Some(ip)) {
                h.name = found;
            }
            drop(t);
            changed();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(from: u32, ms: u32, reached: bool) -> Option<HopAnswer> {
        Some(HopAnswer { from, ms, reached })
    }

    #[test]
    fn a_hop_counts_losses_and_times() {
        let mut h = Hop::default();
        for a in [Some((1, 10)), None, Some((1, 30)), Some((1, 20))] {
            h.record(a);
        }
        assert_eq!(
            (h.sent, h.loss(), h.average(), h.best, h.worst, h.last),
            (4, 25, Some(20), Some(10), Some(30), Some(20))
        );
        assert_eq!(Hop::default().loss(), 0);
    }

    #[test]
    fn nothing_is_kept_beyond_the_destination() {
        let mut t = Trace::default();
        t.round(&[at(1, 1, false), None, at(9, 5, true), at(9, 5, true)]);
        assert_eq!((t.hops.len(), t.reached, t.depth()), (3, Some(2), 3));
        assert_eq!(t.hops[1].lost, 1);
        // Asked as deep as the destination, which answers at the last hop again.
        t.round(&[at(1, 1, false), at(2, 3, false), at(9, 4, true)]);
        assert_eq!(
            (t.hops.len(), t.reached, t.hops[1].addr),
            (3, Some(2), Some(2))
        );
    }

    #[test]
    fn a_destination_found_nearer_shortens_the_route() {
        let mut t = Trace::default();
        t.round(&[at(1, 1, false), None, at(9, 5, true)]);
        t.round(&[at(9, 1, true), None, None]);
        assert_eq!((t.hops.len(), t.reached), (1, Some(0)));
    }

    #[test]
    fn silent_hops_after_the_last_answer_are_not_shown() {
        let mut t = Trace::default();
        t.round(&[at(1, 1, false), None, at(3, 4, false), None, None]);
        assert_eq!((t.reached, t.shown().len()), (None, 3));
    }

    #[test]
    fn a_new_router_on_a_hop_is_named_again() {
        let mut h = Hop::default();
        h.record(Some((1, 1)));
        h.name = "one".into();
        h.record(Some((2, 1)));
        assert!(h.name.is_empty() && h.addr == Some(2));
    }

    #[test]
    fn the_made_up_route_reaches_its_end() {
        let t = Trace::demo();
        assert_eq!((t.reached, t.shown().len()), (Some(4), 5));
        assert!(t.hops[2].addr.is_none() && t.hops[2].loss() == 100);
    }

    #[test]
    #[ignore = "needs a network with a router"]
    fn the_router_is_the_first_hop() {
        let adapter = net::adapters()
            .into_iter()
            .find(|a| a.gateway.is_some())
            .unwrap();
        let gw = adapter.gateway.unwrap();
        let mut t = Trace::default();
        t.round(&ask(gw, &adapter, 3));
        assert_eq!((t.reached, t.hops[0].addr), (Some(0), Some(gw)));
    }

    #[test]
    fn typed_addresses_and_names_are_checked() {
        assert_eq!(net::resolve(" 10.0.0.1 "), net::parse_ip("10.0.0.1"));
        assert_eq!(net::resolve("localhost"), net::parse_ip("127.0.0.1"));
        assert_eq!(net::resolve("bad name; del"), None);
        assert_eq!(net::resolve(""), None);
    }
}
