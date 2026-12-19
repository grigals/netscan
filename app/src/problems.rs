//! Problems on the network: two devices on one address, a router whose hardware changed,
//! risky ports left open, one device on several addresses, and devices that moved. Only
//! this session counts. Issues the user accepted for a device are left out.

use crate::net::{self, Mac};
use crate::store::{Device, HISTORY};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Scans a problem stays listed after it last happened.
const RECENT: u64 = HISTORY as u64;
/// Changes of owner in `RECENT` scans that make an address a conflict.
const CONFLICT_CHANGES: usize = 2;

/// The most serious first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Two devices take turns answering for one address.
    Conflict,
    /// The router answers with another hardware address than before.
    Router,
    /// The device takes connections on ports that let others log in or read data.
    Ports,
    /// One device answers for several addresses at once.
    Shared,
    /// The device changed its address.
    Moved,
}

impl Kind {
    pub fn title(self) -> &'static str {
        match self {
            Kind::Conflict => "Address conflict",
            Kind::Router => "Router changed",
            Kind::Ports => "Risky ports open",
            Kind::Shared => "Several addresses",
            Kind::Moved => "Address changed",
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Problem {
    pub kind: Kind,
    pub text: String,
}

/// An issue the user knows about and has accepted for one device, as kept in the settings.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Accepted {
    /// The device's MAC address, as the list shows it.
    pub mac: String,
    pub kind: Kind,
    /// For open ports: the ones that were open. Another port opening is news again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ports: Vec<u16>,
}

impl Accepted {
    pub fn of(d: &Device, kind: Kind) -> Self {
        Self {
            mac: net::mac_str(&d.mac),
            kind,
            ports: if kind == Kind::Ports {
                d.ports.clone()
            } else {
                Vec::new()
            },
        }
    }

    fn covers(&self, d: &Device, kind: Kind) -> bool {
        self.kind == kind
            && net::parse_mac(&self.mac) == Some(d.mac)
            && (kind != Kind::Ports || d.ports.iter().all(|p| self.ports.contains(p)))
    }
}

/// Takes away the problems that are accepted, leaving the rest as they are.
pub fn drop_accepted(list: &mut [Device], ok: &[Accepted]) {
    for d in list {
        if let Some(p) = &d.problem
            && ok.iter().any(|a| a.covers(d, p.kind))
        {
            d.problem = None;
        }
    }
}

/// Adds `a` to the list, in place of an older acceptance of the same issue.
pub fn accept(list: &mut Vec<Accepted>, a: Accepted) {
    list.retain(|o| !(o.mac == a.mac && o.kind == a.kind));
    list.push(a);
}

/// What happened in this session, as far as the checks need it.
#[derive(Default)]
pub struct Log {
    /// For each address, which device answered from which scan on; oldest first.
    owners: HashMap<u32, Vec<(u64, Mac)>>,
    /// For each device, its last move: from which address, to which, and in which scan.
    moves: HashMap<Mac, (u32, u32, u64)>,
    /// For each address, the scan of its latest answer and who gave it.
    heard: HashMap<u32, (u64, Mac)>,
    /// For each address, the last scan in which two devices answered for it.
    clashes: HashMap<u32, u64>,
}

impl Log {
    /// Notes that `mac` answered for `ip` in scan `n`.
    pub fn answered(&mut self, n: u64, ip: u32, mac: Mac) {
        if let Some((scan, last)) = self.heard.insert(ip, (n, mac))
            && last != mac
            && scan == n
        {
            // Nobody hands an address over within one scan: both devices hold it now.
            self.clashes.insert(ip, n);
        }
        let v = self.owners.entry(ip).or_default();
        if v.last().map(|(_, m)| *m) != Some(mac) {
            v.push((n, mac));
        }
        // The last change before the window stays: it says who held the address then.
        if let Some(old) = v.iter().rposition(|(s, _)| s + RECENT < n) {
            v.drain(..old);
        }
    }

    pub fn moved(&mut self, n: u64, mac: Mac, from: u32, to: u32) {
        self.moves.insert(mac, (from, to, n));
    }

    /// Who answered for `ip` lately, oldest first, and how often that changed.
    fn owners(&self, ip: u32, n: u64) -> (Vec<Mac>, usize) {
        let Some(v) = self.owners.get(&ip) else {
            return (Vec::new(), 0);
        };
        let changes = v.iter().skip(1).filter(|(s, _)| s + RECENT >= n).count();
        let mut who: Vec<Mac> = Vec::new();
        for (_, m) in v {
            if !who.contains(m) {
                who.push(*m);
            }
        }
        (who, changes)
    }

    /// Did two devices answer for `ip` within one of the recent scans?
    fn clashed(&self, ip: u32, n: u64) -> bool {
        self.clashes.get(&ip).is_some_and(|s| s + RECENT >= n)
    }
}

/// Gives every device its most serious problem after scan `n` that isn't accepted, or none.
pub fn check(list: &mut [Device], log: &Log, n: u64, gateway: Option<u32>, ok: &[Accepted]) {
    let found: Vec<Option<Problem>> = list
        .iter()
        .map(|d| {
            find(list, log, n, gateway, d)
                .into_iter()
                .filter(|p| !ok.iter().any(|a| a.covers(d, p.kind)))
                .min_by_key(|p| p.kind)
        })
        .collect();
    for (d, p) in list.iter_mut().zip(found) {
        d.problem = p;
    }
}

/// Every problem of the device.
fn find(list: &[Device], log: &Log, n: u64, gateway: Option<u32>, d: &Device) -> Vec<Problem> {
    if d.seen == 0 {
        return Vec::new();
    }
    let mut all = Vec::new();
    let (owners, changes) = log.owners(d.ip, n);
    let others: Vec<String> = owners
        .iter()
        .filter(|m| **m != d.mac)
        .map(net::mac_str)
        .collect();
    let router = Some(d.ip) == gateway;
    let current = owners.last() == Some(&d.mac);
    let conflict = changes >= CONFLICT_CHANGES || log.clashed(d.ip, n);
    if conflict && owners.contains(&d.mac) {
        let mut text = format!(
            "{} is answered in turn by this device and {}.",
            net::ip_str(d.ip),
            others.join(", ")
        );
        text += if router {
            " Something may be pretending to be the router (ARP spoofing)."
        } else {
            " Two devices are probably set to the same address."
        };
        all.push(Problem {
            kind: Kind::Conflict,
            text,
        });
    } else if router && changes >= 1 && current {
        all.push(Problem {
            kind: Kind::Router,
            text: format!(
                "The router's hardware address changed from {}. Expected when the router was \
                 replaced; otherwise something may be pretending to be it.",
                others.join(", ")
            ),
        });
    }
    if !d.ports.is_empty() {
        all.push(Problem {
            kind: Kind::Ports,
            text: ports_text(&d.ports),
        });
    }
    let twins: Vec<String> = list
        .iter()
        .filter(|o| o.mac == d.mac && o.ip != d.ip && o.active && o.seen.abs_diff(d.seen) <= 1)
        .map(|o| net::ip_str(o.ip))
        .collect();
    if d.active && !twins.is_empty() {
        all.push(Problem {
            kind: Kind::Shared,
            text: format!(
                "The same hardware address also answers for {}. Normal for a server with \
                 several addresses; otherwise a sign of a proxy or of spoofing.",
                twins.join(", ")
            ),
        });
    }
    if let Some(&(from, to, when)) = log.moves.get(&d.mac)
        && to == d.ip
        && when + RECENT >= n
    {
        all.push(Problem {
            kind: Kind::Moved,
            text: format!(
                "Changed its address from {} in this session.",
                net::ip_str(from)
            ),
        });
    }
    all
}

fn ports_text(ports: &[u16]) -> String {
    let list: Vec<String> = ports
        .iter()
        .map(|p| format!("{} ({p})", net::port_service(*p)))
        .collect();
    format!(
        "Open to the network: {}. These let others log in or read data, often without a \
         password or encryption. Close them unless you use them.",
        list.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(mac: u8, ip: u32, seen: u64) -> Device {
        Device {
            mac: [2, 0, 0, 0, 0, mac],
            ip,
            seen,
            active: true,
            ..Device::default()
        }
    }

    fn kinds(list: &[Device]) -> Vec<Option<Kind>> {
        list.iter()
            .map(|d| d.problem.as_ref().map(|p| p.kind))
            .collect()
    }

    #[test]
    fn two_devices_taking_turns_on_one_address_are_a_conflict() {
        let mut log = Log::default();
        let mut list = [dev(1, 5, 3), dev(2, 5, 2)];
        for (n, mac) in [(1, 1), (2, 2), (3, 1)] {
            log.answered(n, 5, [2, 0, 0, 0, 0, mac]);
        }
        check(&mut list, &log, 3, None, &[]);
        assert_eq!(kinds(&list), [Some(Kind::Conflict); 2]);
        let text = &list[0].problem.as_ref().unwrap().text;
        assert!(text.contains("02-00-00-00-00-02") && text.contains("same address"));
    }

    #[test]
    fn a_device_with_risky_ports_open_names_them() {
        let mut list = [dev(1, 5, 1), dev(2, 6, 1)];
        list[0].ports = vec![23, 5900];
        check(&mut list, &Log::default(), 1, None, &[]);
        assert_eq!(kinds(&list), [Some(Kind::Ports), None]);
        let text = &list[0].problem.as_ref().unwrap().text;
        assert!(text.contains("Telnet (23)") && text.contains("VNC (5900)"));
    }

    #[test]
    fn an_accepted_issue_is_left_out() {
        let mut list = [dev(1, 5, 1)];
        list[0].ports = vec![23];
        let ok = [Accepted::of(&list[0], Kind::Ports)];
        check(&mut list, &Log::default(), 1, None, &ok);
        assert_eq!(kinds(&list), [None]);
    }

    #[test]
    fn another_port_opening_is_an_issue_again() {
        let mut list = [dev(1, 5, 1)];
        list[0].ports = vec![23];
        let ok = [Accepted::of(&list[0], Kind::Ports)];
        list[0].ports = vec![23, 5900];
        check(&mut list, &Log::default(), 1, None, &ok);
        assert_eq!(kinds(&list), [Some(Kind::Ports)]);
    }

    #[test]
    fn accepting_one_issue_shows_the_next_one() {
        let mut log = Log::default();
        let mut list = [dev(1, 5, 3), dev(2, 5, 2)];
        list[0].ports = vec![23];
        for (n, mac) in [(1, 1), (2, 2), (3, 1)] {
            log.answered(n, 5, [2, 0, 0, 0, 0, mac]);
        }
        let ok = [Accepted::of(&list[0], Kind::Conflict)];
        check(&mut list, &log, 3, None, &ok);
        assert_eq!(kinds(&list), [Some(Kind::Ports), Some(Kind::Conflict)]);
    }

    #[test]
    fn accepting_again_replaces_the_older_one() {
        let mut d = dev(1, 5, 1);
        d.ports = vec![23];
        let mut ok = Vec::new();
        accept(&mut ok, Accepted::of(&d, Kind::Ports));
        d.ports = vec![23, 5900];
        accept(&mut ok, Accepted::of(&d, Kind::Ports));
        assert_eq!(ok.len(), 1);
        assert_eq!(ok[0].ports, [23, 5900]);
    }

    #[test]
    fn accepted_issues_read_back_from_the_settings() {
        let a = Accepted::of(&dev(1, 5, 1), Kind::Moved);
        let text = serde_json::to_string(&a).unwrap();
        assert_eq!(text, r#"{"mac":"02-00-00-00-00-01","kind":"moved"}"#);
        assert_eq!(serde_json::from_str::<Accepted>(&text).unwrap(), a);
    }

    #[test]
    fn a_conflict_outranks_open_ports() {
        let mut log = Log::default();
        let mut list = [dev(1, 5, 3), dev(2, 5, 2)];
        list[0].ports = vec![23];
        for (n, mac) in [(1, 1), (2, 2), (3, 1)] {
            log.answered(n, 5, [2, 0, 0, 0, 0, mac]);
        }
        check(&mut list, &log, 3, None, &[]);
        assert_eq!(kinds(&list), [Some(Kind::Conflict); 2]);
    }

    #[test]
    fn two_devices_answering_in_one_scan_are_a_conflict_at_once() {
        let mut log = Log::default();
        let mut list = [dev(1, 5, 1), dev(2, 5, 1)];
        log.answered(1, 5, [2, 0, 0, 0, 0, 1]);
        log.answered(1, 5, [2, 0, 0, 0, 0, 2]);
        check(&mut list, &log, 1, None, &[]);
        assert_eq!(kinds(&list), [Some(Kind::Conflict); 2]);
    }

    #[test]
    fn a_router_answered_by_two_devices_in_one_scan_is_a_conflict() {
        let mut log = Log::default();
        let mut list = [dev(1, 1, 3), dev(9, 1, 3)];
        log.answered(1, 1, [2, 0, 0, 0, 0, 1]);
        log.answered(2, 1, [2, 0, 0, 0, 0, 1]);
        log.answered(3, 1, [2, 0, 0, 0, 0, 1]);
        log.answered(3, 1, [2, 0, 0, 0, 0, 9]);
        check(&mut list, &log, 3, Some(1), &[]);
        assert_eq!(kinds(&list), [Some(Kind::Conflict); 2]);
        assert!(list[1].problem.as_ref().unwrap().text.contains("spoofing"));
    }

    #[test]
    fn a_clash_in_one_scan_is_forgotten_after_a_while() {
        let mut log = Log::default();
        log.answered(1, 5, [2, 0, 0, 0, 0, 1]);
        log.answered(1, 5, [2, 0, 0, 0, 0, 2]);
        assert!(log.clashed(5, 1 + RECENT));
        assert!(!log.clashed(5, 2 + RECENT));
    }

    #[test]
    fn the_same_device_answering_twice_in_one_scan_is_no_clash() {
        let mut log = Log::default();
        log.answered(1, 5, [2, 0, 0, 0, 0, 1]);
        log.answered(1, 5, [2, 0, 0, 0, 0, 1]);
        assert!(!log.clashed(5, 1));
    }

    #[test]
    fn one_handover_is_not_a_conflict() {
        let mut log = Log::default();
        let mut list = [dev(1, 5, 1), dev(2, 5, 2)];
        log.answered(1, 5, [2, 0, 0, 0, 0, 1]);
        log.answered(2, 5, [2, 0, 0, 0, 0, 2]);
        check(&mut list, &log, 2, None, &[]);
        assert_eq!(kinds(&list), [None, None]);
    }

    #[test]
    fn a_new_router_is_noticed_once_and_then_forgotten() {
        let mut log = Log::default();
        let mut list = [dev(1, 1, 1), dev(2, 1, 2)];
        log.answered(1, 1, [2, 0, 0, 0, 0, 1]);
        log.answered(2, 1, [2, 0, 0, 0, 0, 2]);
        check(&mut list, &log, 2, Some(1), &[]);
        assert_eq!(kinds(&list), [None, Some(Kind::Router)]);
        let later = 2 + RECENT + 1;
        log.answered(later, 1, [2, 0, 0, 0, 0, 2]);
        list[1].seen = later;
        check(&mut list, &log, later, Some(1), &[]);
        assert_eq!(kinds(&list), [None, None]);
    }

    #[test]
    fn a_spoofed_router_is_a_conflict() {
        let mut log = Log::default();
        let mut list = [dev(1, 1, 4), dev(9, 1, 3)];
        for (n, mac) in [(1, 1), (2, 9), (3, 9), (4, 1)] {
            log.answered(n, 1, [2, 0, 0, 0, 0, mac]);
        }
        check(&mut list, &log, 4, Some(1), &[]);
        assert_eq!(kinds(&list), [Some(Kind::Conflict); 2]);
        assert!(list[0].problem.as_ref().unwrap().text.contains("spoofing"));
    }

    #[test]
    fn one_device_on_two_addresses_is_shown_on_both() {
        let mut list = [dev(1, 5, 2), dev(1, 6, 2), dev(2, 7, 2)];
        check(&mut list, &Log::default(), 2, None, &[]);
        assert_eq!(kinds(&list), [Some(Kind::Shared), Some(Kind::Shared), None]);
    }

    #[test]
    fn a_move_is_shown_for_a_while() {
        let mut log = Log::default();
        log.moved(2, [2, 0, 0, 0, 0, 1], 5, 6);
        let mut list = [dev(1, 6, 2)];
        check(&mut list, &log, 2, None, &[]);
        assert_eq!(kinds(&list), [Some(Kind::Moved)]);
        check(&mut list, &log, 3 + RECENT, None, &[]);
        assert_eq!(kinds(&list), [None]);
    }

    #[test]
    fn devices_not_seen_in_this_session_have_no_problems() {
        let mut list = [dev(1, 5, 0), dev(1, 6, 0)];
        check(&mut list, &Log::default(), 1, None, &[]);
        assert_eq!(kinds(&list), [None, None]);
    }

    #[test]
    fn the_log_keeps_who_held_an_address_before_the_window() {
        let mut log = Log::default();
        log.answered(1, 5, [2, 0, 0, 0, 0, 1]);
        log.answered(2, 5, [2, 0, 0, 0, 0, 2]);
        log.answered(100, 5, [2, 0, 0, 0, 0, 2]);
        let (who, changes) = log.owners(5, 100);
        assert_eq!((who.len(), changes), (1, 0));
    }
}
