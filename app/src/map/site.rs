//! Which saved map belongs to the network the PC is on.

use super::{MOST_MATCHES, Site, match_key};
use crate::net::{self, Mac};

/// The network the PC is on, as far as a map cares.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Network {
    /// The router's address; none on a network without a router.
    pub router: Option<Mac>,
    /// Written like `192.168.1.0/24`.
    pub subnet: String,
}

impl Network {
    pub fn new(ip: u32, prefix: u8, router: Option<Mac>) -> Self {
        let mask = u32::MAX
            .checked_shl(32 - u32::from(prefix.min(32)))
            .unwrap_or(0);
        Self {
            router,
            subnet: format!("{}/{prefix}", net::ip_str(ip & mask)),
        }
    }

    /// What a new map of it is called until it is renamed: the router by the name it goes by,
    /// else by its maker, else the adapter; with the range, which tells two alike apart.
    pub fn default_name(&self, router_name: &str, adapter: &str) -> String {
        let maker = self.router.as_ref().map_or("", net::vendor);
        let what = if !router_name.trim().is_empty() {
            router_name.trim().to_owned()
        } else if !maker.is_empty() && !maker.starts_with('(') {
            format!("{maker} router")
        } else if !adapter.trim().is_empty() {
            adapter.trim().to_owned()
        } else {
            "Network".to_owned()
        };
        format!("{what} ({})", self.subnet)
    }

    /// How a device remembers having been here. A failover address needs the range beside it,
    /// and without a router there is only the range.
    pub fn key(&self) -> String {
        match (self.router_key(), self.router) {
            (Some(k), Some(m)) if shared_address(m) => format!("{k}@{}", self.subnet),
            (Some(k), _) => k,
            _ => self.subnet.clone(),
        }
    }

    fn router_key(&self) -> Option<String> {
        self.router.and_then(|m| match_key(&net::mac_str(&m)))
    }
}

#[derive(PartialEq, Eq, Debug)]
pub enum Choice {
    /// This map, without asking.
    Known(String),
    /// Probably this map, but the clue is too weak to act on.
    Ask(String),
    New,
}

/// Failover routers (VRRP, HSRP) use made-up addresses that repeat from place to place.
fn shared_address(m: Mac) -> bool {
    matches!(
        m,
        [0, 0, 0x5e, 0, 1 | 2, _]
            | [0, 0, 0x0c, 0x07, 0xac, _]
            | [0, 0, 0x0c, 0x9f, 0xf0..=0xff, _]
    )
}

/// The map for `network` among `sites` (file name and map). The first of equals wins.
pub fn choose(sites: &[(String, Site)], network: &Network) -> Choice {
    let lists = |s: &Site, key: &str| s.matches.iter().any(|m| m == key);
    let same_range: Vec<_> = sites
        .iter()
        .filter(|(_, s)| lists(s, &network.subnet))
        .collect();
    if let Some(key) = network.router_key() {
        let shared = network.router.is_some_and(shared_address);
        let same_router: Vec<_> = sites.iter().filter(|(_, s)| lists(s, &key)).collect();
        let both: Vec<_> = same_router
            .iter()
            .filter(|(_, s)| lists(s, &network.subnet))
            .collect();
        match (both.as_slice(), same_router.as_slice()) {
            ([one], _) => return Choice::Known(one.0.clone()),
            ([first, ..], _) => return Choice::Ask(first.0.clone()),
            ([], [one]) if !shared => return Choice::Known(one.0.clone()),
            ([], [first, ..]) if !shared => return Choice::Ask(first.0.clone()),
            _ => {}
        }
    }
    // A replaced router, no router at all, or a map saved before networks were noted.
    same_range
        .first()
        .copied()
        .or_else(|| sites.iter().find(|(_, s)| s.matches.is_empty()))
        .map_or(Choice::New, |(stem, _)| Choice::Ask(stem.clone()))
}

/// The device keys that belong to the site `network` is part of.
pub fn members(sites: &[(String, Site)], network: &Network) -> Vec<String> {
    let mut keys = match choose(sites, network) {
        Choice::Known(stem) => sites
            .iter()
            .find(|(s, _)| *s == stem)
            .map(|(_, site)| keys_of(site))
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    let own = network.key();
    if !keys.contains(&own) {
        keys.push(own);
    }
    keys
}

/// The device keys a map stands for. A range listed beside a router says nothing on its own.
pub fn keys_of(site: &Site) -> Vec<String> {
    let (ranges, routers): (Vec<&String>, Vec<&String>) =
        site.matches.iter().partition(|m| m.contains('/'));
    if routers.is_empty() {
        return ranges.into_iter().cloned().collect();
    }
    let mut keys = Vec::new();
    for router in routers {
        keys.push(router.clone());
        keys.extend(ranges.iter().map(|r| format!("{router}@{r}")));
    }
    keys
}

/// Notes that `site` is the map of `network`.
pub fn claim(site: &mut Site, network: &Network) {
    for key in network
        .router_key()
        .into_iter()
        .chain([network.subnet.clone()])
    {
        if !site.matches.contains(&key) && site.matches.len() < MOST_MATCHES {
            site.matches.push(key);
        }
    }
}

/// Makes `stem` the one map of `network`. Gives the places in `sites` that changed.
pub fn assign(sites: &mut [(String, Site)], stem: &str, network: &Network) -> Vec<usize> {
    // The range alone repeats from place to place, so other maps only lose it without a router.
    let key = network
        .router_key()
        .unwrap_or_else(|| network.subnet.clone());
    let mut changed = Vec::new();
    for (i, (name, site)) in sites.iter_mut().enumerate() {
        let before = site.matches.clone();
        if name == stem {
            claim(site, network);
        } else {
            site.matches.retain(|m| *m != key);
        }
        if site.matches != before {
            changed.push(i);
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: Mac = [0xaa, 0xbb, 0xcc, 0, 0, 1];
    const OTHER: Mac = [0xaa, 0xbb, 0xcc, 0, 0, 2];
    const VRRP: Mac = [0, 0, 0x5e, 0, 1, 7];

    fn at(third: u8, router: Option<Mac>) -> Network {
        Network::new(u32::from_be_bytes([192, 168, third, 20]), 24, router)
    }

    fn saved(stem: &str, networks: &[Network]) -> (String, Site) {
        let mut site = Site::default();
        for n in networks {
            claim(&mut site, n);
        }
        (stem.to_owned(), site)
    }

    #[test]
    fn a_known_router_selects_its_map_even_on_a_new_range() {
        let sites = [saved("home", &[at(1, Some(HOME))])];
        let known = Choice::Known("home".into());
        assert_eq!(choose(&sites, &at(1, Some(HOME))), known);
        assert_eq!(choose(&sites, &at(7, Some(HOME))), known);
    }

    #[test]
    fn two_networks_with_the_same_range_do_not_share_a_map() {
        let sites = [
            saved("home", &[at(1, Some(HOME))]),
            saved("cafe", &[at(1, Some(OTHER))]),
        ];
        assert_eq!(
            choose(&sites, &at(1, Some(OTHER))),
            Choice::Known("cafe".into())
        );
    }

    #[test]
    fn the_same_range_alone_only_asks() {
        let sites = [saved("home", &[at(1, Some(HOME))])];
        let ask = Choice::Ask("home".into());
        assert_eq!(choose(&sites, &at(1, Some(OTHER))), ask);
        assert_eq!(choose(&sites, &at(1, None)), ask);
        assert_eq!(choose(&sites, &at(9, Some(OTHER))), Choice::New);
    }

    #[test]
    fn a_failover_address_needs_the_range_to_match_too() {
        let sites = [saved("office", &[at(1, Some(VRRP))])];
        assert_eq!(
            choose(&sites, &at(1, Some(VRRP))),
            Choice::Known("office".into())
        );
        assert_eq!(choose(&sites, &at(9, Some(VRRP))), Choice::New);
    }

    #[test]
    fn a_map_that_names_no_network_is_asked_about() {
        let sites = [saved("home", &[])];
        assert_eq!(
            choose(&sites, &at(1, Some(HOME))),
            Choice::Ask("home".into())
        );
    }

    #[test]
    fn a_site_takes_the_devices_of_its_own_networks_only() {
        let sites = [
            saved("home", &[at(1, Some(HOME)), at(5, Some(OTHER))]),
            saved("cafe", &[at(1, Some(VRRP))]),
        ];
        let home = members(&sites, &at(1, Some(HOME)));
        assert!(home.contains(&at(5, Some(OTHER)).key()));
        assert!(!home.contains(&at(1, Some(VRRP)).key()));
        assert!(!home.contains(&at(1, None).key()));
    }

    #[test]
    fn a_network_can_be_moved_to_another_map() {
        let network = at(1, Some(HOME));
        let mut sites = [
            saved("home", std::slice::from_ref(&network)),
            saved("office", &[at(9, Some(OTHER))]),
        ];
        assert_eq!(assign(&mut sites, "office", &network), [0, 1]);
        assert_eq!(choose(&sites, &network), Choice::Known("office".into()));
    }

    #[test]
    fn a_new_map_is_named_after_the_router_or_else_the_adapter() {
        let routed = at(1, Some([0x02, 0, 0, 0, 0, 1]));
        assert_eq!(
            routed.default_name("gateway.lan", "Wi-Fi"),
            "gateway.lan (192.168.1.0/24)"
        );
        assert_eq!(routed.default_name("", "Wi-Fi"), "Wi-Fi (192.168.1.0/24)");
        assert_eq!(
            at(1, None).default_name(" ", ""),
            "Network (192.168.1.0/24)"
        );
    }

    #[test]
    fn a_network_is_written_as_its_first_address_and_noted_once() {
        let mut site = Site::default();
        claim(&mut site, &at(1, Some(HOME)));
        claim(&mut site, &at(1, Some(HOME)));
        assert_eq!(site.matches, ["aa-bb-cc-00-00-01", "192.168.1.0/24"]);
    }
}
