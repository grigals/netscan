//! Finding other networks: the ones this computer's router is also on, and the ones the
//! routing table sends through a router.

use crate::net::{self, Adapter};
use crate::store::NetworkSetup;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

/// Guessed router addresses are asked with a single hop, so only this computer's own router
/// can answer them: nothing is sent past it.
const ONE_HOP: u8 = 1;
const ASK_MS: u32 = 600;
/// Guesses asked at the same time; few, so the router isn't flooded.
const ASKERS: usize = 64;
/// The size a network is taken to be when only its router answered.
const ASSUMED_PREFIX: u8 = 24;
/// Smaller networks than this are single devices or links between routers.
const SMALLEST_PREFIX: u8 = 30;
/// More than this many networks in the settings means something went wrong.
pub const MOST_KEPT: usize = 64;

/// A network found beyond this computer's own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    pub base: u32,
    pub prefix: u8,
    /// The router that answered for it, or that the routing table names.
    pub router: u32,
    pub how: How,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum How {
    /// The routing table names it; its size is known.
    Route,
    /// The router answered at a usual router address in it; its size is assumed.
    RouterAnswered,
}

impl Found {
    fn last(&self) -> u32 {
        self.base | !mask(self.prefix)
    }

    fn overlaps(&self, lo: u32, hi: u32) -> bool {
        self.base <= hi && lo <= self.last()
    }
}

fn mask(prefix: u8) -> u32 {
    u32::MAX.checked_shl(32 - u32::from(prefix)).unwrap_or(0)
}

/// 10/8, 172.16/12 and 192.168/16: the ranges homes and offices use inside.
pub fn is_private(ip: u32) -> bool {
    ip >> 24 == 10 || ip >> 20 == 0xAC1 || ip >> 16 == 0xC0A8
}

/// The addresses routers usually take on private networks: 192.168.n.1 and .254, 10.n.0.1,
/// 10.0.n.1, and 172.16 to 172.31 with .0.1 and .1.1.
fn router_guesses() -> Vec<u32> {
    const NET_192: u32 = 0xC0A8_0000;
    const NET_10: u32 = 0x0A00_0000;
    const NET_172: u32 = 0xAC00_0000;
    let mut v = Vec::new();
    for n in 0..=255u32 {
        v.extend([
            NET_192 | n << 8 | 1,
            NET_192 | n << 8 | 254,
            NET_10 | n << 16 | 1,
            NET_10 | n << 8 | 1,
        ]);
    }
    for n in 16..=31u32 {
        v.extend([NET_172 | n << 16 | 1, NET_172 | n << 16 | 1 << 8 | 1]);
    }
    v.sort_unstable();
    v.dedup();
    v
}

/// What is worth offering: private, not tiny, not one of this computer's own networks,
/// and each address range once. What the routing table says wins over a guess.
fn tidy(mut found: Vec<Found>, own: &[(u32, u32)]) -> Vec<Found> {
    found.retain(|f| {
        is_private(f.base)
            && (8..=SMALLEST_PREFIX).contains(&f.prefix)
            && !own.iter().any(|&(lo, hi)| f.overlaps(lo, hi))
    });
    found.sort_by_key(|f| (f.how != How::Route, f.base, f.prefix));
    let mut kept: Vec<Found> = Vec::new();
    for f in found {
        if !kept.iter().any(|k| k.overlaps(f.base, f.last())) {
            kept.push(f);
        }
    }
    kept.sort_by_key(|f| f.base);
    kept
}

/// Every address of each of this computer's own networks.
fn own_ranges(adapters: &[Adapter]) -> Vec<(u32, u32)> {
    adapters
        .iter()
        .map(|a| {
            let base = a.ip & mask(a.prefix);
            (base, base | !mask(a.prefix))
        })
        .collect()
}

/// Looks for other networks. Takes a few seconds; stops early when `stop` is set.
pub fn find(adapter: &Adapter, stop: &AtomicBool) -> Vec<Found> {
    let own = own_ranges(&net::adapters());
    let mut found: Vec<Found> = net::routes()
        .into_iter()
        .map(|r| Found {
            base: r.base & mask(r.prefix),
            prefix: r.prefix,
            router: r.via,
            how: How::Route,
        })
        .collect();
    let guesses: Vec<u32> = router_guesses()
        .into_iter()
        .filter(|ip| !own.iter().any(|&(lo, hi)| (lo..=hi).contains(ip)))
        .collect();
    found.extend(
        ask_router(adapter, &guesses, stop)
            .into_iter()
            .map(|ip| Found {
                base: ip & mask(ASSUMED_PREFIX),
                prefix: ASSUMED_PREFIX,
                router: ip,
                how: How::RouterAnswered,
            }),
    );
    tidy(found, &own)
}

/// The guessed addresses that the router itself answers on.
fn ask_router(adapter: &Adapter, guesses: &[u32], stop: &AtomicBool) -> Vec<u32> {
    let next = AtomicUsize::new(0);
    let answered = Mutex::new(Vec::new());
    let work = || {
        while !stop.load(Ordering::Relaxed) {
            let Some(&ip) = guesses.get(next.fetch_add(1, Ordering::Relaxed)) else {
                break;
            };
            if net::hop(ip, adapter, ONE_HOP, ASK_MS).is_some_and(|h| h.reached) {
                lock(&answered).push(ip);
            }
        }
    };
    std::thread::scope(|scope| {
        let mut helpers = 0;
        for _ in 0..guesses.len().min(ASKERS) {
            if std::thread::Builder::new()
                .stack_size(64 * 1024)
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
    });
    answered.into_inner().unwrap_or_else(|e| e.into_inner())
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// How found networks are kept in the settings.
pub fn remember(found: &[Found]) -> Vec<NetworkSetup> {
    found
        .iter()
        .take(MOST_KEPT)
        .map(|f| NetworkSetup {
            network: format!("{}/{}", net::ip_str(f.base), f.prefix),
            router: net::ip_str(f.router),
            from_routes: f.how == How::Route,
        })
        .collect()
}

/// A network as kept in the settings, when it makes sense.
pub fn parse_network(text: &str) -> Option<(u32, u8)> {
    let (ip, prefix) = text.trim().split_once('/')?;
    let prefix: u8 = prefix.parse().ok()?;
    let ip = net::parse_ip(ip)?;
    (prefix <= 32).then(|| (ip & mask(prefix), prefix))
}

/// A search that runs on its own thread until it is done or dropped.
pub struct Finder {
    result: Arc<Mutex<Option<Vec<Found>>>>,
    stop: Arc<AtomicBool>,
}

impl Finder {
    /// Starts looking; `done` is called once there is an answer.
    pub fn start(adapter: Adapter, done: impl Fn() + Send + 'static) -> Self {
        let f = Finder {
            result: Arc::default(),
            stop: Arc::default(),
        };
        let (result, stop) = (f.result.clone(), f.stop.clone());
        std::thread::spawn(move || {
            let found = find(&adapter, &stop);
            if !stop.load(Ordering::Relaxed) {
                *lock(&result) = Some(found);
                done();
            }
        });
        f
    }

    /// Made-up networks for pictures; nothing is sent.
    pub fn demo() -> Self {
        let made_up = |base: &str, prefix, router: &str, how| {
            Some(Found {
                base: net::parse_ip(base)?,
                prefix,
                router: net::parse_ip(router)?,
                how,
            })
        };
        let found = [
            made_up("10.20.0.0", 16, "192.168.1.2", How::Route),
            made_up("192.168.40.0", 24, "192.168.40.1", How::RouterAnswered),
        ];
        Finder {
            result: Arc::new(Mutex::new(Some(found.into_iter().flatten().collect()))),
            stop: Arc::new(AtomicBool::new(true)),
        }
    }

    /// What was found, once; none while still looking.
    pub fn take(&self) -> Option<Vec<Found>> {
        lock(&self.result).take()
    }
}

impl Drop for Finder {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> u32 {
        net::parse_ip(s).unwrap_or_default()
    }

    fn found(base: &str, prefix: u8, how: How) -> Found {
        Found {
            base: ip(base),
            prefix,
            router: ip(base) | 1,
            how,
        }
    }

    #[test]
    fn only_private_addresses_count_as_private() {
        for yes in ["10.1.2.3", "172.16.0.1", "172.31.255.1", "192.168.40.1"] {
            assert!(is_private(ip(yes)), "{yes}");
        }
        for no in [
            "172.32.0.1",
            "172.15.0.1",
            "8.8.8.8",
            "169.254.1.1",
            "192.169.0.1",
        ] {
            assert!(!is_private(ip(no)), "{no}");
        }
    }

    #[test]
    fn the_guesses_are_private_router_addresses_each_once() {
        let g = router_guesses();
        assert!(g.iter().all(|a| is_private(*a)));
        assert!(g.windows(2).all(|w| w[0] < w[1]));
        for want in [
            "192.168.40.1",
            "192.168.40.254",
            "10.5.0.1",
            "10.0.5.1",
            "172.20.1.1",
        ] {
            assert!(g.contains(&ip(want)), "{want}");
        }
        // 10.0.0.1 is both 10.n.0.1 and 10.0.n.1.
        assert_eq!(g.len(), 256 * 4 - 1 + 32);
    }

    #[test]
    fn this_computers_own_network_is_left_out() {
        let own = [(ip("192.168.0.0"), ip("192.168.3.255"))];
        let kept = tidy(
            vec![
                found("192.168.2.0", 24, How::RouterAnswered),
                found("192.168.40.0", 24, How::RouterAnswered),
            ],
            &own,
        );
        assert_eq!(kept, [found("192.168.40.0", 24, How::RouterAnswered)]);
    }

    #[test]
    fn the_routing_table_wins_over_a_guess_inside_it() {
        let kept = tidy(
            vec![
                found("10.20.5.0", 24, How::RouterAnswered),
                found("10.20.0.0", 16, How::Route),
            ],
            &[],
        );
        assert_eq!(kept, [found("10.20.0.0", 16, How::Route)]);
    }

    #[test]
    fn public_tiny_and_whole_internet_routes_are_not_offered() {
        let kept = tidy(
            vec![
                found("8.8.8.0", 24, How::Route),
                found("10.9.9.9", 32, How::Route),
                found("0.0.0.0", 1, How::Route),
                found("172.16.0.0", 12, How::Route),
            ],
            &[],
        );
        assert_eq!(kept, [found("172.16.0.0", 12, How::Route)]);
    }

    #[test]
    fn found_networks_are_kept_as_text_and_read_back() {
        let kept = remember(&[found("192.168.40.0", 24, How::RouterAnswered)]);
        assert_eq!(kept[0].network, "192.168.40.0/24");
        assert_eq!(kept[0].router, "192.168.40.1");
        assert!(!kept[0].from_routes);
        assert_eq!(
            parse_network(&kept[0].network),
            Some((ip("192.168.40.0"), 24))
        );
        assert_eq!(
            parse_network("192.168.40.7/24"),
            Some((ip("192.168.40.0"), 24))
        );
        for bad in [
            "",
            "192.168.40.0",
            "192.168.40.0/33",
            "x/24",
            "192.168.40.0/",
        ] {
            assert_eq!(parse_network(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_made_up_networks_are_ready_at_once() {
        let found = Finder::demo().take().unwrap_or_default();
        assert_eq!(found.len(), 2);
        assert!(found.iter().all(|f| is_private(f.base)));
    }

    #[test]
    #[ignore = "needs a router that is also on another network"]
    fn the_router_answers_for_its_other_networks() {
        let a = net::adapters()
            .into_iter()
            .find(|a| a.gateway.is_some())
            .unwrap_or_default();
        let found = find(&a, &AtomicBool::new(false));
        assert!(
            found.iter().any(|f| f.how == How::RouterAnswered),
            "{found:?}"
        );
    }
}
