//! Map Builder, live ping: asks the addresses on the map again and again while the user has it switched on.
//!
//! Runs on its own thread, with real echo requests (never `ping.exe`). A device counts as down only
//! after several answers in a row are missing, so one lost packet does not turn a card red.

use crate::net::{self, Adapter};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How long one echo request waits.
const WAIT_MS: u32 = 800;
/// Addresses asked at the same time.
const AT_ONCE: usize = 16;
/// The loop looks at the stop flag this often while it waits.
const SLICE: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum State {
    /// Not asked yet, or not enough answers to say.
    #[default]
    Unknown,
    Up(u32),
    Down,
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Track {
    pub state: State,
    misses: u32,
}

impl Track {
    /// Takes one answer (`None` for none). Down only after `need` misses in a row.
    pub fn record(&mut self, ms: Option<u32>, need: u32) {
        match ms {
            Some(ms) => {
                self.misses = 0;
                self.state = State::Up(ms);
            }
            None => {
                self.misses = self.misses.saturating_add(1);
                if self.misses >= need.max(1) {
                    self.state = State::Down;
                }
            }
        }
    }
}

#[derive(Default)]
struct Inner {
    targets: Mutex<Vec<u32>>,
    tracks: Mutex<HashMap<u32, Track>>,
    rounds: AtomicU32,
    stop: AtomicBool,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The running ping. Dropping it stops the thread.
pub struct Pinger {
    inner: Arc<Inner>,
}

impl Pinger {
    /// `adapter` says which network card to use, as it is now; `wake` is called when something changed.
    pub fn start(
        every: Duration,
        misses: u32,
        adapter: impl Fn() -> Option<Adapter> + Send + 'static,
        wake: impl Fn() + Send + 'static,
    ) -> Self {
        let inner = Arc::new(Inner::default());
        let me = inner.clone();
        std::thread::spawn(move || {
            while !me.stop.load(Ordering::Relaxed) {
                let started = Instant::now();
                let targets = lock(&me.targets).clone();
                let answers = adapter().map(|a| ask(&targets, &a, &me.stop));
                if me.stop.load(Ordering::Relaxed) {
                    return;
                }
                let mut changed = false;
                if let Some(answers) = answers {
                    let mut tracks = lock(&me.tracks);
                    for (ip, ms) in answers {
                        let t = tracks.entry(ip).or_default();
                        let before = t.state;
                        t.record(ms, misses);
                        // A new time is not a change worth a redraw; a new state is.
                        changed |=
                            std::mem::discriminant(&before) != std::mem::discriminant(&t.state);
                    }
                }
                me.rounds.fetch_add(1, Ordering::Relaxed);
                if changed {
                    wake();
                }
                while started.elapsed() < every && !me.stop.load(Ordering::Relaxed) {
                    std::thread::sleep(SLICE);
                }
            }
        });
        Self { inner }
    }

    /// The addresses to ask. Only what is on the screen.
    pub fn set_targets(&self, ips: Vec<u32>) {
        let mut targets = lock(&self.inner.targets);
        if *targets != ips {
            *targets = ips;
        }
    }

    pub fn state(&self, ip: u32) -> State {
        lock(&self.inner.tracks)
            .get(&ip)
            .map_or(State::Unknown, |t| t.state)
    }

    /// How many rounds have finished.
    pub fn rounds(&self) -> u32 {
        self.inner.rounds.load(Ordering::Relaxed)
    }
}

impl Drop for Pinger {
    fn drop(&mut self) {
        self.inner.stop.store(true, Ordering::Relaxed);
    }
}

/// One round: every address, a few at a time.
fn ask(targets: &[u32], adapter: &Adapter, stop: &AtomicBool) -> Vec<(u32, Option<u32>)> {
    let mut out = Vec::with_capacity(targets.len());
    for chunk in targets.chunks(AT_ONCE) {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        std::thread::scope(|s| {
            let jobs: Vec<_> = chunk
                .iter()
                .map(|&ip| s.spawn(move || (ip, net::echo(ip, adapter, WAIT_MS))))
                .collect();
            out.extend(jobs.into_iter().filter_map(|j| j.join().ok()));
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_is_down_only_after_several_misses_in_a_row() {
        let mut t = Track::default();
        assert_eq!(t.state, State::Unknown);
        t.record(None, 3);
        t.record(None, 3);
        assert_eq!(t.state, State::Unknown);
        t.record(None, 3);
        assert_eq!(t.state, State::Down);
    }

    #[test]
    fn one_answer_brings_a_device_back_and_clears_the_misses() {
        let mut t = Track::default();
        for _ in 0..5 {
            t.record(None, 3);
        }
        t.record(Some(4), 3);
        assert_eq!(t.state, State::Up(4));
        t.record(None, 3);
        t.record(None, 3);
        assert_eq!(t.state, State::Up(4));
    }

    #[test]
    fn a_limit_of_zero_still_needs_one_miss() {
        let mut t = Track::default();
        t.record(None, 0);
        assert_eq!(t.state, State::Down);
    }

    #[test]
    fn nothing_is_known_about_an_address_that_was_never_asked() {
        let p = Pinger::start(Duration::from_secs(60), 3, || None, || {});
        assert_eq!(p.state(1), State::Unknown);
        p.set_targets(vec![1, 2]);
        assert_eq!(p.state(2), State::Unknown);
    }
}
