//! The networks that have been seen: the saved maps, and the ones only the devices remember.

use crate::map::Site;
use crate::map::site;
use crate::net;
use crate::store::Device;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Saved {
    pub name: String,
    /// What devices remember it by; see `map::site::Network::key`.
    pub keys: Vec<String>,
    /// The file name of its map, when it has one.
    pub map: Option<String>,
    /// Its address ranges, or what its addresses look like; empty when nothing tells.
    pub range: String,
    pub devices: usize,
    /// When one of its devices was last seen; 0 = never.
    pub last: u64,
    /// The PC is on it.
    pub here: bool,
}

/// A saved network the list shows instead of the one the PC is on.
#[derive(Clone, Debug)]
pub struct Viewing {
    pub name: String,
    pub keys: Vec<String>,
}

/// Every network in the maps and the devices: the one the PC is on first, then the latest.
pub fn list(devices: &[Device], sites: &[(String, Site)], here: Option<&str>) -> Vec<Saved> {
    let mut all: Vec<Saved> = sites
        .iter()
        .map(|(stem, map)| Saved {
            name: map.name.clone(),
            keys: site::keys_of(map),
            map: Some(stem.clone()),
            range: map
                .matches
                .iter()
                .filter(|m| m.contains('/'))
                .cloned()
                .collect::<Vec<_>>()
                .join(", "),
            devices: 0,
            last: 0,
            here: false,
        })
        .collect();
    // What no map covers is a network of its own.
    for key in devices.iter().flat_map(|d| &d.nets) {
        if !all.iter().any(|n| n.keys.contains(key)) {
            all.push(Saved {
                name: unnamed(key),
                keys: vec![key.clone()],
                map: None,
                range: key_range(key).unwrap_or_default().to_owned(),
                devices: 0,
                last: 0,
                here: false,
            });
        }
    }
    for n in &mut all {
        let mut lowest = None;
        for d in devices
            .iter()
            .filter(|d| d.nets.iter().any(|k| n.keys.contains(k)))
        {
            n.devices += 1;
            n.last = n.last.max(d.last);
            lowest = Some(lowest.map_or(d.ip, |ip: u32| ip.min(d.ip)));
        }
        if n.range.is_empty()
            && let Some(ip) = lowest
        {
            let [a, b, c, _] = ip.to_be_bytes();
            n.range = format!("{a}.{b}.{c}.x");
        }
        n.here = here.is_some_and(|k| n.keys.iter().any(|own| own == k));
    }
    all.sort_by(|a, b| {
        (b.here, b.last)
            .cmp(&(a.here, a.last))
            .then_with(|| a.name.cmp(&b.name))
    });
    all
}

/// The range a device key names, if it names one.
fn key_range(key: &str) -> Option<&str> {
    let range = key.rsplit('@').next().unwrap_or(key);
    range.contains('/').then_some(range)
}

/// What a network without a map is called: the end of its router's address, or its range.
fn unnamed(key: &str) -> String {
    let router = key.split('@').next().unwrap_or(key);
    match net::parse_mac(router) {
        Some([.., a, b, c]) => format!("Router {a:02X}-{b:02X}-{c:02X}"),
        None => format!("Network ({key})"),
    }
}

/// What a new map lists so that it stands for these device keys.
pub fn matches_of(keys: &[String]) -> Vec<String> {
    let mut list: Vec<String> = Vec::new();
    for part in keys.iter().flat_map(|k| k.split('@')) {
        if !list.iter().any(|m| m == part) {
            list.push(part.to_owned());
        }
    }
    list
}

/// Takes a network out of what the devices remember; those seen nowhere else go.
pub fn forget(devices: &mut Vec<Device>, keys: &[String]) {
    devices.retain_mut(|d| {
        let before = d.nets.len();
        d.nets.retain(|n| !keys.contains(n));
        before == 0 || !d.nets.is_empty()
    });
}

/// Made-up networks for pictures.
pub fn demo() -> Vec<Saved> {
    let made = |name: &str, range: &str, devices, here| Saved {
        name: name.to_owned(),
        keys: vec![range.to_owned()],
        map: None,
        range: range.to_owned(),
        devices,
        last: crate::win::now() - if here { 0 } else { 86_400 * 3 },
        here,
    };
    vec![
        made("Home", "192.168.1.0/24", 12, true),
        made("Office", "10.0.0.0/24", 34, false),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: &str = "aa-bb-cc-00-00-01";
    const CAFE: &str = "aa-bb-cc-00-00-02";

    fn device(host: u8, nets: &[&str], last: u64) -> Device {
        Device {
            ip: u32::from_be_bytes([192, 168, 1, host]),
            nets: nets.iter().map(|n| (*n).to_owned()).collect(),
            last,
            ..Device::default()
        }
    }

    #[test]
    fn a_network_without_a_map_is_listed_from_its_devices() {
        let devices = [device(5, &[HOME], 10), device(2, &[HOME, CAFE], 20)];
        let all = list(&devices, &[], Some(HOME));
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].name, "Router 00-00-01");
        assert_eq!((all[0].devices, all[0].last, all[0].here), (2, 20, true));
        assert_eq!(all[0].range, "192.168.1.x");
    }

    #[test]
    fn a_saved_map_is_one_network_with_its_own_name() {
        let map = Site {
            name: "Home".into(),
            matches: vec![HOME.into(), "192.168.1.0/24".into()],
            ..Site::default()
        };
        let devices = [device(5, &[HOME], 10)];
        let all = list(&devices, &[("home".into(), map)], None);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].name, "Home");
        assert_eq!(all[0].range, "192.168.1.0/24");
        assert_eq!(all[0].devices, 1);
    }

    #[test]
    fn forgetting_a_network_keeps_devices_seen_elsewhere() {
        let mut devices = vec![
            device(1, &[HOME], 1),
            device(2, &[HOME, CAFE], 1),
            device(3, &[], 1),
        ];
        forget(&mut devices, &[HOME.to_owned()]);
        let hosts: Vec<u8> = devices.iter().map(|d| d.ip.to_be_bytes()[3]).collect();
        assert_eq!(hosts, [2, 3]);
        assert_eq!(devices[0].nets, [CAFE]);
    }

    #[test]
    fn a_new_map_lists_the_router_and_the_range_apart() {
        let keys = [format!("{HOME}@10.0.0.0/8"), HOME.to_owned()];
        assert_eq!(matches_of(&keys), [HOME, "10.0.0.0/8"]);
    }
}
