//! Talking to the network: adapters, ARP probes, echo requests, device names and wake-up
//! packets.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpStream, UdpSocket};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use windows_sys::Win32::NetworkManagement::IpHelper::*;
use windows_sys::Win32::Networking::WinSock::*;

pub type Mac = [u8; 6];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Adapter {
    /// Stable id (the adapter's GUID), used in the settings.
    pub id: String,
    pub name: String,
    pub description: String,
    pub if_index: u32,
    pub mac: Mac,
    pub ip: u32,
    pub prefix: u8,
    pub gateway: Option<u32>,
    pub metric: u32,
}

impl Adapter {
    /// The address that reaches every device of the subnet.
    pub fn broadcast(&self) -> u32 {
        let (_, hi) = self.subnet();
        if self.prefix >= 31 { hi } else { hi + 1 }
    }

    /// First and last usable address of the adapter's subnet.
    pub fn subnet(&self) -> (u32, u32) {
        let mask = if self.prefix == 0 {
            0
        } else {
            u32::MAX << (32 - self.prefix)
        };
        let base = self.ip & mask;
        let top = base | !mask;
        if self.prefix >= 31 {
            (base, top)
        } else {
            (base + 1, top - 1)
        }
    }
}

/// # Safety
/// `p` is null or points to text that ends in a zero.
unsafe fn wide(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut n = 0;
    // SAFETY: the caller promises a closing zero; nothing past it is read.
    unsafe {
        while *p.add(n) != 0 {
            n += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
    }
}

/// # Safety
/// `sa` is null or points to a whole address of the family it names.
unsafe fn sockaddr_v4(sa: *const SOCKADDR) -> Option<u32> {
    if sa.is_null() {
        return None;
    }
    // SAFETY: not null, and an IPv4 address is longer than the eight bytes read.
    unsafe {
        if (*sa).sa_family as u32 != AF_INET as u32 {
            return None;
        }
        // Layout: family (2), port (2), address (4, network order).
        let b = std::slice::from_raw_parts((sa as *const u8).add(4), 4);
        Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
}

/// All connected adapters with an IPv4 address, best candidate first.
pub fn adapters() -> Vec<Adapter> {
    let mut size: u32 = 32 * 1024;
    let mut buf: Vec<u64> = Vec::new();
    let mut ok = false;
    for _ in 0..4 {
        buf.resize(size as usize / 8 + 1, 0);
        // SAFETY: Windows writes at most `size` bytes, and `buf` has that many.
        let rc = unsafe {
            GetAdaptersAddresses(
                AF_INET as _,
                GAA_FLAG_INCLUDE_GATEWAYS as _,
                std::ptr::null(),
                buf.as_mut_ptr().cast(),
                &mut size,
            )
        };
        match rc {
            0 => {
                ok = true;
                break;
            }
            111 => continue, // ERROR_BUFFER_OVERFLOW: size now holds what is needed
            _ => return Vec::new(),
        }
    }
    if !ok {
        return Vec::new();
    }
    let mut out = Vec::new();
    // SAFETY: Windows filled `buf` with linked lists that point into it and end in null.
    unsafe {
        let mut p = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while !p.is_null() {
            let a = &*p;
            p = a.Next;
            // Up, and not loopback (24) or tunnel (131).
            if a.OperStatus != 1
                || a.IfType == 24
                || a.IfType == 131
                || a.PhysicalAddressLength != 6
            {
                continue;
            }
            let mut mac = [0u8; 6];
            mac.copy_from_slice(&a.PhysicalAddress[..6]);
            let mut gateway = None;
            let mut g = a.FirstGatewayAddress as *const IP_ADAPTER_GATEWAY_ADDRESS_LH;
            while !g.is_null() && gateway.is_none() {
                gateway = sockaddr_v4((*g).Address.lpSockaddr as _);
                g = (*g).Next;
            }
            let mut addresses = Vec::new();
            let mut u = a.FirstUnicastAddress as *const IP_ADAPTER_UNICAST_ADDRESS_LH;
            while !u.is_null() {
                if let Some(ip) = sockaddr_v4((*u).Address.lpSockaddr as _) {
                    addresses.push((ip, (*u).OnLinkPrefixLength));
                }
                u = (*u).Next;
            }
            let base = Adapter {
                id: std::ffi::CStr::from_ptr(a.AdapterName as _)
                    .to_string_lossy()
                    .into_owned(),
                name: wide(a.FriendlyName),
                description: wide(a.Description),
                if_index: a.Anonymous1.Anonymous.IfIndex,
                mac,
                gateway,
                metric: a.Ipv4Metric,
                ..Default::default()
            };
            out.extend(per_address(&base, &addresses));
        }
    }
    out.sort_by_key(|a| (a.gateway.is_none(), is_self_assigned(a.ip), a.metric));
    out
}

/// Joins an adapter's id to the address it stands for, after the first address.
const ID_SEP: char = '@';

/// One entry per IPv4 address of an adapter, so a second network on the same cable can be
/// scanned too. The first keeps the plain id, which older settings saved.
fn per_address(base: &Adapter, addresses: &[(u32, u8)]) -> Vec<Adapter> {
    addresses
        .iter()
        .enumerate()
        .map(|(i, &(ip, prefix))| {
            let mut a = Adapter {
                ip,
                prefix,
                ..base.clone()
            };
            if i > 0 {
                a.id = format!("{}{ID_SEP}{}", base.id, ip_str(ip));
                // The router belongs to the network of the first address.
                let (lo, hi) = a.subnet();
                a.gateway = a.gateway.filter(|g| (lo..=hi).contains(g));
            }
            a
        })
        .collect()
}

/// The adapter a saved choice means. A second address that has gone falls back to its
/// adapter's first one; an empty or unknown choice means the best candidate.
pub fn pick<'a>(all: &'a [Adapter], chosen: &str) -> Option<&'a Adapter> {
    let card = chosen.split_once(ID_SEP).map_or(chosen, |(id, _)| id);
    let find = |id: &str| all.iter().find(|a| !id.is_empty() && a.id == id);
    find(chosen).or_else(|| find(card)).or(all.first())
}

/// 169.254.x.x: what a device gives itself when no DHCP server answers.
pub fn is_self_assigned(ip: u32) -> bool {
    ip >> 16 == 0xA9FE
}

fn inet(ip: u32) -> SOCKADDR_INET {
    // SAFETY: plain data; all zeroes is a valid value.
    let mut s: SOCKADDR_INET = unsafe { std::mem::zeroed() };
    // SAFETY: the structure is longer than eight bytes, and any bytes are valid in it.
    unsafe {
        let b = std::slice::from_raw_parts_mut(&mut s as *mut _ as *mut u8, 8);
        b[..2].copy_from_slice(&AF_INET.to_ne_bytes());
        b[4..8].copy_from_slice(&ip.to_be_bytes());
    }
    s
}

fn six(b: &[u8], len: u32) -> Option<Mac> {
    if len != 6 {
        return None;
    }
    let m: Mac = b[..6].try_into().ok()?;
    (m != [0; 6] && m != [0xff; 6]).then_some(m)
}

/// Fresh ARP question to one address. Drops a stale cached answer first, so a
/// device that left is never reported as still here.
pub fn arp(ip: u32, adapter: &Adapter) -> Option<Mac> {
    // SAFETY: plain data; all zeroes is a valid value.
    let mut row: MIB_IPNET_ROW2 = unsafe { std::mem::zeroed() };
    row.Address = inet(ip);
    row.InterfaceIndex = adapter.if_index;
    let src = inet(adapter.ip);
    // SAFETY: both structures live through the call.
    let rc = unsafe { ResolveIpNetEntry2(&mut row, &src) };
    if rc as u32 == 0 {
        six(&row.PhysicalAddress, row.PhysicalAddressLength)
    } else {
        None
    }
}

/// What came back for one echo request.
struct Reply {
    status: u32,
    from: u32,
    ms: u32,
}

/// One echo request; `ttl` limits how many routers it may pass.
fn icmp(ip: u32, adapter: &Adapter, ttl: Option<u8>, timeout_ms: u32) -> Option<Reply> {
    let options = ttl.map(|ttl| IP_OPTION_INFORMATION {
        Ttl: ttl,
        ..Default::default()
    });
    // SAFETY: the buffers and the options outlive the waiting call and their true sizes are
    // given; the reply is aligned, and all zeroes when there was none. The handle is closed once.
    unsafe {
        let h = IcmpCreateFile();
        if h as isize == -1 {
            return None;
        }
        let data = [0u8; 16];
        // u64s keep the reply structure aligned.
        let mut buf = [0u64; 32];
        let n = IcmpSendEcho2Ex(
            h,
            null_mut(),
            None,
            null(),
            adapter.ip.to_be(),
            ip.to_be(),
            data.as_ptr() as _,
            data.len() as u16,
            options.as_ref().map_or(null(), |o| o as *const _),
            buf.as_mut_ptr() as _,
            std::mem::size_of_val(&buf) as u32,
            timeout_ms,
        );
        let reply = &*(buf.as_ptr() as *const ICMP_ECHO_REPLY);
        let got = Reply {
            status: reply.Status,
            from: u32::from_be(reply.Address),
            ms: reply.RoundTripTime,
        };
        IcmpCloseHandle(h);
        (n > 0).then_some(got)
    }
}

/// Milliseconds an address takes to answer an echo request. Unlike `arp` it keeps the cached
/// hardware address, so it also reaches Wi-Fi devices that miss broadcasts.
pub fn echo(ip: u32, adapter: &Adapter, timeout_ms: u32) -> Option<u32> {
    let r = icmp(ip, adapter, None, timeout_ms)?;
    // "Unreachable" also counts as a reply, sent by this computer or a router.
    (r.status == IP_SUCCESS && r.from == ip).then_some(r.ms)
}

/// Who answered an echo request that may pass only so many routers.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct HopAnswer {
    pub from: u32,
    pub ms: u32,
    /// The destination itself answered.
    pub reached: bool,
}

/// Sends an echo request to `ip` that may pass `ttl - 1` routers; the router where it runs
/// out answers, or the destination when it is that close.
pub fn hop(ip: u32, adapter: &Adapter, ttl: u8, timeout_ms: u32) -> Option<HopAnswer> {
    let r = icmp(ip, adapter, Some(ttl), timeout_ms)?;
    let reached = r.status == IP_SUCCESS && r.from == ip;
    (reached || r.status == IP_TTL_EXPIRED_TRANSIT).then_some(HopAnswer {
        from: r.from,
        ms: r.ms,
        reached,
    })
}

/// An address, or a name to look up, as someone typed it.
pub fn resolve(text: &str) -> Option<u32> {
    use std::net::ToSocketAddrs;
    let t = text.trim();
    if let Some(ip) = parse_ip(t) {
        return Some(ip);
    }
    // Only names: no ports, paths or spaces.
    let plain = !t.is_empty()
        && t.len() <= 253
        && t.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.');
    if !plain {
        return None;
    }
    (t, 0).to_socket_addrs().ok()?.find_map(|a| match a {
        SocketAddr::V4(v4) => Some(u32::from(*v4.ip())),
        SocketAddr::V6(_) => None,
    })
}

/// Echo request to a device that was seen before; also says who answered.
pub fn ping(ip: u32, adapter: &Adapter, timeout_ms: u32) -> Option<(Mac, u32)> {
    let ms = echo(ip, adapter, timeout_ms)?;
    // SAFETY: plain data; all zeroes is a valid value.
    let mut row: MIB_IPNET_ROW2 = unsafe { std::mem::zeroed() };
    row.Address = inet(ip);
    row.InterfaceIndex = adapter.if_index;
    // SAFETY: `row` lives through the call.
    if unsafe { GetIpNetEntry2(&mut row) } as u32 != 0 {
        return None;
    }
    Some((six(&row.PhysicalAddress, row.PhysicalAddressLength)?, ms))
}

// ---------------------------------------------------------------- routes

/// A network Windows sends through a router, from its routing table.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Route {
    pub base: u32,
    pub prefix: u8,
    pub via: u32,
}

/// IPv4 routes that pass a router. Leaves out the default route and on-link networks.
pub fn routes() -> Vec<Route> {
    let mut table: *mut MIB_IPFORWARD_TABLE2 = null_mut();
    // SAFETY: Windows allocates the table and hands it over to be freed.
    if unsafe { GetIpForwardTable2(AF_INET, &mut table) } != 0 || table.is_null() {
        return Vec::new();
    }
    let mut out = Vec::new();
    // SAFETY: the table holds `NumEntries` rows and stays valid until it is freed, once.
    unsafe {
        let rows =
            std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        for r in rows {
            let dest = &r.DestinationPrefix;
            let base = sockaddr_v4(&dest.Prefix as *const _ as *const SOCKADDR);
            let via = sockaddr_v4(&r.NextHop as *const _ as *const SOCKADDR);
            if let (Some(base), Some(via)) = (base, via)
                && via != 0
                && dest.PrefixLength > 0
            {
                out.push(Route {
                    base,
                    prefix: dest.PrefixLength,
                    via,
                });
            }
        }
        FreeMibTable(table as _);
    }
    out
}

// ---------------------------------------------------------------- the link

/// A device Windows has lately heard on one adapter's link.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Neighbour {
    pub mac: Mac,
    /// Its IPv4 address, when Windows knows one; IPv6-only devices have none.
    pub ip: Option<u32>,
}

/// ff02::1, which every IPv6 device on the link answers.
const ALL_NODES: [u8; 16] = [0xff, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1];

/// Asks every IPv6 device on the adapter's link to answer, then lists what Windows knows
/// about the link. Nearly every device has IPv6, even one that got no IPv4 address, and
/// answering teaches Windows its hardware address. Takes about `wait_ms`.
pub fn link_neighbours(adapter: &Adapter, wait_ms: u32) -> Vec<Neighbour> {
    let start = Instant::now();
    all_nodes_echo(adapter.if_index, wait_ms);
    // The echo returns at the first answer; the others need a moment to arrive.
    let left = Duration::from_millis(wait_ms.into()).saturating_sub(start.elapsed());
    std::thread::sleep(left);
    pair_up(&neighbour_rows(adapter.if_index))
}

fn all_nodes_echo(if_index: u32, timeout_ms: u32) {
    let to = SOCKADDR_IN6 {
        sin6_family: AF_INET6,
        sin6_addr: IN6_ADDR {
            u: IN6_ADDR_0 { Byte: ALL_NODES },
        },
        // Link addresses mean nothing without saying which link.
        Anonymous: SOCKADDR_IN6_0 {
            sin6_scope_id: if_index,
        },
        ..Default::default()
    };
    // Unspecified: Windows picks this link's own address.
    let from = SOCKADDR_IN6 {
        sin6_family: AF_INET6,
        ..Default::default()
    };
    // SAFETY: the addresses and buffers outlive the waiting call and their true sizes are
    // given. The handle is closed once.
    unsafe {
        let h = Icmp6CreateFile();
        if h as isize == -1 {
            return;
        }
        let data = [0u8; 16];
        let mut buf = [0u64; 32];
        Icmp6SendEcho2(
            h,
            null_mut(),
            None,
            null(),
            &from,
            &to,
            data.as_ptr() as _,
            data.len() as u16,
            null(),
            buf.as_mut_ptr() as _,
            std::mem::size_of_val(&buf) as u32,
            timeout_ms,
        );
        IcmpCloseHandle(h);
    }
}

/// Hardware addresses Windows holds for the link, each with its IPv4 address if the row
/// has one. Leaves out failed lookups and the fixed rows for multicast.
fn neighbour_rows(if_index: u32) -> Vec<(Option<u32>, Mac)> {
    let mut table: *mut MIB_IPNET_TABLE2 = null_mut();
    // SAFETY: Windows allocates the table and hands it over to be freed.
    if unsafe { GetIpNetTable2(AF_UNSPEC, &mut table) } != 0 || table.is_null() {
        return Vec::new();
    }
    let mut out = Vec::new();
    // SAFETY: the table holds `NumEntries` rows and stays valid until it is freed, once.
    unsafe {
        let rows =
            std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        for r in rows {
            let heard = HEARD.contains(&r.State);
            if r.InterfaceIndex != if_index || !heard {
                continue;
            }
            if let Some(mac) = six(&r.PhysicalAddress, r.PhysicalAddressLength)
                .filter(|m| m[0] & MULTICAST_BIT == 0)
            {
                let ip = sockaddr_v4(&r.Address as *const _ as *const SOCKADDR);
                out.push((ip, mac));
            }
        }
        FreeMibTable(table as _);
    }
    out
}

/// Neighbour rows for devices that answered lately; not failed lookups or fixed rows.
const HEARD: [NL_NEIGHBOR_STATE; 4] = [NlnsProbe, NlnsDelay, NlnsStale, NlnsReachable];

/// Set in the first byte of a group address; a single device never has it.
const MULTICAST_BIT: u8 = 0x01;

/// One entry per device and IPv4 address; a device known only by IPv6 gets one without.
fn pair_up(rows: &[(Option<u32>, Mac)]) -> Vec<Neighbour> {
    let mut out: Vec<Neighbour> = Vec::new();
    for &(ip, mac) in rows {
        if ip.is_some() {
            out.retain(|n| n.mac != mac || n.ip.is_some());
        } else if out.iter().any(|n| n.mac == mac) {
            continue;
        }
        let n = Neighbour { mac, ip };
        if !out.contains(&n) {
            out.push(n);
        }
    }
    out
}

pub fn ip_str(ip: u32) -> String {
    Ipv4Addr::from(ip).to_string()
}

pub fn parse_ip(s: &str) -> Option<u32> {
    s.trim().parse::<Ipv4Addr>().ok().map(u32::from)
}

pub fn mac_str(m: &Mac) -> String {
    format!(
        "{:02X}-{:02X}-{:02X}-{:02X}-{:02X}-{:02X}",
        m[0], m[1], m[2], m[3], m[4], m[5]
    )
}

pub fn parse_mac(s: &str) -> Option<Mac> {
    let mut m = [0u8; 6];
    let mut it = s.split('-');
    for b in &mut m {
        *b = u8::from_str_radix(it.next()?, 16).ok()?;
    }
    it.next().is_none().then_some(m)
}

// ---------------------------------------------------------------- open ports

/// Services that let others log in or read data, often without a password or encryption.
pub const RISKY_PORTS: [(u16, &str); 12] = [
    (21, "FTP"),
    (23, "Telnet"),
    (512, "rexec"),
    (513, "rlogin"),
    (514, "rsh"),
    (2323, "Telnet"),
    (3389, "Remote Desktop"),
    (5900, "VNC"),
    (6379, "Redis"),
    (9200, "Elasticsearch"),
    (11211, "Memcached"),
    (27017, "MongoDB"),
];
/// A port that stays silent this long is taken as closed; a LAN answers far sooner.
const PORT_MS: u64 = 400;
const PORT_STACK: usize = 64 * 1024;

/// Where SSH servers listen: the usual port first, then the common stand-in.
pub const SSH_PORTS: [u16; 2] = [22, 2222];
/// Time an SSH server gets to say hello once connected; some look up the caller's name first.
const BANNER_MS: u64 = 1500;
/// Every SSH server opens with this (RFC 4253, section 4.2).
const SSH_HELLO: &[u8] = b"SSH-";

/// Which of the risky ports at `ip` take a connection, in the order of `RISKY_PORTS`.
pub fn open_ports(ip: u32) -> Vec<u16> {
    let ports = RISKY_PORTS.map(|(port, _)| port);
    passing(ip, &ports, takes_connection)
}

/// The first port in `SSH_PORTS` where an SSH server answers, if any.
pub fn ssh_port(ip: u32) -> Option<u16> {
    passing(ip, &SSH_PORTS, speaks_ssh).first().copied()
}

/// The ports at `ip` that pass `test`, tried all at once, in the order given.
fn passing(ip: u32, ports: &[u16], test: fn(u32, u16) -> bool) -> Vec<u16> {
    std::thread::scope(|scope| {
        let tries: Vec<_> = ports
            .iter()
            .map(|&port| {
                let t = std::thread::Builder::new()
                    .stack_size(PORT_STACK)
                    .spawn_scoped(scope, move || test(ip, port));
                (port, t)
            })
            .collect();
        tries
            .into_iter()
            .filter_map(|(port, t)| {
                let open = match t {
                    Ok(h) => h.join().unwrap_or(false),
                    // No thread to spare: ask here instead.
                    Err(_) => test(ip, port),
                };
                open.then_some(port)
            })
            .collect()
    })
}

fn connect(ip: u32, port: u16) -> Option<TcpStream> {
    let to = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::from(ip), port));
    TcpStream::connect_timeout(&to, Duration::from_millis(PORT_MS)).ok()
}

fn takes_connection(ip: u32, port: u16) -> bool {
    connect(ip, port).is_some()
}

/// Is it an SSH server, not just any service on that port? It speaks first, so only
/// its greeting is read; nothing is sent.
fn speaks_ssh(ip: u32, port: u16) -> bool {
    let Some(mut s) = connect(ip, port) else {
        return false;
    };
    if s.set_read_timeout(Some(Duration::from_millis(BANNER_MS)))
        .is_err()
    {
        return false;
    }
    let mut got = [0u8; SSH_HELLO.len()];
    s.read_exact(&mut got).is_ok() && is_ssh_hello(&got)
}

fn is_ssh_hello(start: &[u8]) -> bool {
    start.starts_with(SSH_HELLO)
}

/// The service a risky port belongs to.
pub fn port_service(port: u16) -> &'static str {
    RISKY_PORTS
        .iter()
        .find(|(p, _)| *p == port)
        .map_or("unknown", |(_, name)| name)
}

// ---------------------------------------------------------------- wake-up

/// The port Wake-on-LAN packets usually go to ("discard").
const WAKE_PORT: u16 = 9;
const MAGIC_LEN: usize = 6 + 16 * 6;

/// The Wake-on-LAN "magic packet": six 0xFF bytes, then the hardware address sixteen times.
fn magic_packet(mac: &Mac) -> [u8; MAGIC_LEN] {
    let mut p = [0xff; MAGIC_LEN];
    for chunk in p[6..].as_chunks_mut::<6>().0 {
        chunk.copy_from_slice(mac);
    }
    p
}

/// Asks a sleeping device to wake up. Sent to the subnet's broadcast address and to
/// everyone, since routers and switches let through one or the other. True when one left.
pub fn wake(mac: &Mac, adapter: &Adapter) -> bool {
    let Ok(s) = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::from(adapter.ip), 0)) else {
        return false;
    };
    if s.set_broadcast(true).is_err() {
        return false;
    }
    let packet = magic_packet(mac);
    let mut sent = false;
    for to in [adapter.broadcast(), u32::MAX] {
        sent |= s
            .send_to(&packet, SocketAddrV4::new(Ipv4Addr::from(to), WAKE_PORT))
            .is_ok();
    }
    sent
}

// ---------------------------------------------------------------- makers

static OUI: &[u8] = include_bytes!("../assets/oui.bin");

/// Set by the device rather than the maker: phones and PCs make these up for privacy,
/// but virtual adapters and Docker use them too, so it is a strong hint, not proof.
pub fn is_random(m: &Mac) -> bool {
    const LOCALLY_ADMINISTERED: u8 = 0x02;
    m[0] & LOCALLY_ADMINISTERED != 0
}

/// Company that owns the first half of a hardware address (public IEEE list).
pub fn vendor(m: &Mac) -> &'static str {
    if is_random(m) {
        return "(randomized address)";
    }
    let u32_at =
        |o: usize| u32::from_le_bytes([OUI[o], OUI[o + 1], OUI[o + 2], OUI[o + 3]]) as usize;
    let (n, names) = (u32_at(0), u32_at(4));
    let keys = &OUI[8..8 + n * 3];
    let want = &m[..3];
    let (mut lo, mut hi) = (0, n);
    while lo < hi {
        let mid = (lo + hi) / 2;
        let k = &keys[mid * 3..mid * 3 + 3];
        match k.cmp(want) {
            std::cmp::Ordering::Less => lo = mid + 1,
            std::cmp::Ordering::Greater => hi = mid,
            std::cmp::Ordering::Equal => {
                let o = 8 + n * 3 + mid * 2;
                let idx = u16::from_le_bytes([OUI[o], OUI[o + 1]]) as usize;
                let offs = 8 + n * 5;
                let blob = offs + (names + 1) * 4;
                let (a, b) = (u32_at(offs + idx * 4), u32_at(offs + idx * 4 + 4));
                return match std::str::from_utf8(&OUI[blob + a..blob + b]).unwrap_or("") {
                    // Blocks split among small makers; the list doesn't say which one.
                    "IEEE Registration Authority" => "(small maker, not listed)",
                    name => name,
                };
            }
        }
    }
    ""
}

// ---------------------------------------------------------------- names

/// Text that came from the network: no control characters, sensible length.
fn clean(s: &str) -> String {
    let t: String = s
        .chars()
        .filter(|c| !c.is_control() && !matches!(*c, '\u{200e}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .take(64)
        .collect();
    t.trim().to_owned()
}

#[derive(Default, Debug)]
pub struct Identity {
    pub name: String,
    pub info: String,
}

/// A connected socket only accepts replies from that one device, so Windows never
/// has to ask about letting the app through the firewall.
fn connected(from: u32, to: u32, port: u16) -> Option<UdpSocket> {
    let s = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::from(from), 0)).ok()?;
    s.connect(SocketAddrV4::new(Ipv4Addr::from(to), port))
        .ok()?;
    s.set_nonblocking(true).ok()?;
    Some(s)
}

/// Asks one device who it is, four ways at once: NetBIOS, mDNS, UPnP and DNS.
pub fn identify(from: u32, ip: u32) -> Identity {
    std::thread::scope(|s| {
        let dns = s.spawn(|| dns_name(ip));
        let mut id = ask(from, ip);
        if id.name.is_empty() {
            id.name = dns.join().ok().flatten().unwrap_or_default();
        }
        id
    })
}

fn ask(from: u32, ip: u32) -> Identity {
    let nb = connected(from, ip, 137);
    let md = connected(from, ip, 5353);
    let up = connected(from, ip, 1900);
    let mut id = Identity::default();
    let start = Instant::now();
    let mut location = None;
    let mut server = String::new();
    let mut sent = 0;
    while start.elapsed() < Duration::from_millis(1400) {
        if sent == 0 || (sent == 1 && start.elapsed() > Duration::from_millis(500)) {
            sent += 1;
            if let Some(s) = &nb {
                let _ = s.send(&netbios_query());
            }
            if let Some(s) = &md {
                let _ = s.send(&ptr_query(ip));
            }
            if let Some(s) = &up {
                let _ = s.send(ssdp_query(ip).as_bytes());
            }
        }
        let mut buf = [0u8; 2048];
        if id.name.is_empty()
            && let Some(n) = nb.as_ref().and_then(|s| s.recv(&mut buf).ok())
        {
            id.name = netbios_name(&buf[..n]).unwrap_or_default();
        }
        if id.name.is_empty()
            && let Some(n) = md.as_ref().and_then(|s| s.recv(&mut buf).ok())
        {
            id.name = ptr_answer(&buf[..n]).unwrap_or_default();
        }
        if location.is_none()
            && let Some(n) = up.as_ref().and_then(|s| s.recv(&mut buf).ok())
        {
            let text = String::from_utf8_lossy(&buf[..n]).into_owned();
            location = header(&text, "location");
            server = header(&text, "server")
                .map(|s| clean(&s))
                .unwrap_or_default();
        }
        if !id.name.is_empty() && location.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    if let Some(xml) = location.and_then(|l| fetch_description(&l, ip)) {
        let friendly = tag(&xml, "friendlyName");
        let model = tag(&xml, "modelName");
        id.info = match (
            friendly.is_empty(),
            model.is_empty() || friendly.contains(&model),
        ) {
            (true, _) => model,
            (false, true) => friendly,
            (false, false) => format!("{friendly} ({model})"),
        };
    }
    if id.info.is_empty() {
        id.info = server;
    }
    id
}

fn netbios_query() -> Vec<u8> {
    let mut q = vec![0x4e, 0x53, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0x20];
    q.extend(b"CK");
    q.extend([b'A'; 30]);
    q.extend([0, 0, 0x21, 0, 1]);
    q
}

fn netbios_name(b: &[u8]) -> Option<String> {
    // 12 header + 34 name + 2 type + 2 class + 4 ttl + 2 length, then the count.
    let n = *b.get(56)? as usize;
    for i in 0..n {
        let e = b.get(57 + i * 18..57 + i * 18 + 18)?;
        let group = e[16] & 0x80 != 0;
        if e[15] == 0 && !group {
            let s = clean(&String::from_utf8_lossy(&e[..15]));
            if !s.is_empty() {
                return Some(s);
            }
        }
    }
    None
}

fn ptr_query(ip: u32) -> Vec<u8> {
    let o = ip.to_be_bytes();
    let mut q = vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for part in [
        o[3].to_string(),
        o[2].to_string(),
        o[1].to_string(),
        o[0].to_string(),
        "in-addr".into(),
        "arpa".into(),
    ] {
        q.push(part.len() as u8);
        q.extend(part.as_bytes());
    }
    q.extend([0, 0, 12, 0x80, 1]); // PTR, unicast reply please
    q
}

/// Reads a DNS name at `pos`; returns it and the position after it.
fn dns_read(b: &[u8], mut pos: usize) -> Option<(String, usize)> {
    let mut out = String::new();
    let mut after = None;
    for _ in 0..64 {
        let l = *b.get(pos)? as usize;
        if l & 0xc0 == 0xc0 {
            after.get_or_insert(pos + 2);
            pos = (l & 0x3f) << 8 | *b.get(pos + 1)? as usize;
        } else if l == 0 {
            return Some((out, after.unwrap_or(pos + 1)));
        } else {
            if !out.is_empty() {
                out.push('.');
            }
            out.push_str(&String::from_utf8_lossy(b.get(pos + 1..pos + 1 + l)?));
            pos += 1 + l;
        }
    }
    None
}

fn ptr_answer(b: &[u8]) -> Option<String> {
    let be = |o: usize| Some(u16::from_be_bytes([*b.get(o)?, *b.get(o + 1)?]) as usize);
    let (qd, an) = (be(4)?, be(6)?);
    let mut pos = 12;
    for _ in 0..qd {
        pos = dns_read(b, pos)?.1 + 4;
    }
    for _ in 0..an {
        pos = dns_read(b, pos)?.1;
        let (kind, len) = (be(pos)?, be(pos + 8)?);
        pos += 10;
        if kind == 12 {
            let n = clean(&dns_read(b, pos)?.0);
            let n = n.trim_end_matches(".local").to_owned();
            return (!n.is_empty()).then_some(n);
        }
        pos += len;
    }
    None
}

fn ssdp_query(ip: u32) -> String {
    format!(
        "M-SEARCH * HTTP/1.1\r\nHOST: {}:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 1\r\nST: upnp:rootdevice\r\n\r\n",
        ip_str(ip)
    )
}

fn header(text: &str, name: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.trim()
            .eq_ignore_ascii_case(name)
            .then(|| v.trim().to_owned())
    })
}

/// Reads a device's own description page. Only from that very device.
fn fetch_description(url: &str, ip: u32) -> Option<String> {
    let rest = url.strip_prefix("http://")?;
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let (h, port) = host.split_once(':').unwrap_or((host, "80"));
    if parse_ip(h)? != ip || path.chars().any(|c| c.is_control() || c == ' ') {
        return None;
    }
    let addr = SocketAddr::from((Ipv4Addr::from(ip), port.parse().ok()?));
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_millis(800)).ok()?;
    s.set_read_timeout(Some(Duration::from_millis(800))).ok()?;
    write!(
        s,
        "GET /{path} HTTP/1.0\r\nHost: {host}\r\nConnection: close\r\n\r\n"
    )
    .ok()?;
    let mut out = Vec::new();
    let mut buf = [0u8; 4096];
    let start = Instant::now();
    while out.len() < 64 * 1024 && start.elapsed() < Duration::from_secs(2) {
        match s.read(&mut buf) {
            Ok(n) if n > 0 => out.extend_from_slice(&buf[..n]),
            _ => break,
        }
    }
    Some(String::from_utf8_lossy(&out).into_owned())
}

fn tag(xml: &str, name: &str) -> String {
    let open = format!("<{name}>");
    let Some(a) = xml.find(&open) else {
        return String::new();
    };
    let rest = &xml[a + open.len()..];
    let Some(b) = rest.find("</") else {
        return String::new();
    };
    let t = rest[..b]
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&");
    clean(&t)
}

/// Name from the network's DNS server (Windows also tries LLMNR here).
pub fn dns_name(ip: u32) -> Option<String> {
    let sa = inet(ip);
    let mut host = [0u16; 256];
    // SAFETY: the address and the buffer live through the call, with their true sizes.
    let rc = unsafe {
        GetNameInfoW(
            &sa as *const _ as *const SOCKADDR,
            std::mem::size_of::<SOCKADDR_IN>() as _,
            host.as_mut_ptr(),
            host.len() as u32,
            std::ptr::null_mut(),
            0,
            NI_NAMEREQD as _,
        )
    };
    if rc != 0 {
        return None;
    }
    let n = host.iter().position(|c| *c == 0).unwrap_or(0);
    let s = clean(&String::from_utf16_lossy(&host[..n]));
    (!s.is_empty()).then_some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOOPBACK: u32 = 0x7f00_0001;

    #[test]
    fn a_listening_port_takes_a_connection_and_a_closed_one_does_not() {
        let open = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = open.local_addr().unwrap().port();
        assert!(takes_connection(LOOPBACK, port));
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let shut = closed.local_addr().unwrap().port();
        drop(closed);
        assert!(!takes_connection(LOOPBACK, shut));
    }

    #[test]
    fn every_risky_port_has_a_service_name() {
        for (port, name) in RISKY_PORTS {
            assert_eq!(port_service(port), name);
        }
        assert_eq!(port_service(1), "unknown");
    }

    #[test]
    fn only_an_ssh_greeting_counts_as_ssh() {
        assert!(is_ssh_hello(b"SSH-"));
        assert!(is_ssh_hello(b"SSH-2.0-OpenSSH_9.6"));
        assert!(!is_ssh_hello(b"HTTP"));
        assert!(!is_ssh_hello(b"SSH"));
        assert!(!is_ssh_hello(b""));
    }

    #[test]
    fn no_ssh_port_is_also_a_risky_one() {
        // SSH is how devices should be reached; it must not raise an issue.
        assert!(
            SSH_PORTS
                .iter()
                .all(|p| !RISKY_PORTS.iter().any(|(r, _)| r == p))
        );
    }

    #[test]
    fn a_magic_packet_repeats_the_address_sixteen_times() {
        let mac = [0x30, 0x76, 0xf5, 1, 2, 3];
        let p = magic_packet(&mac);
        assert_eq!(p[..6], [0xff; 6]);
        assert!(p[6..].chunks(6).all(|c| c == mac));
        assert_eq!(p[6..].chunks(6).count(), 16);
    }

    #[test]
    fn the_broadcast_address_ends_the_subnet() {
        let a = |prefix| Adapter {
            ip: parse_ip("192.168.1.10").unwrap_or_default(),
            prefix,
            ..Default::default()
        };
        assert_eq!(ip_str(a(24).broadcast()), "192.168.1.255");
        assert_eq!(ip_str(a(22).broadcast()), "192.168.3.255");
        assert_eq!(ip_str(a(31).broadcast()), "192.168.1.11");
    }

    #[test]
    fn mac_roundtrip() {
        let m = [0x28, 0x6f, 0xb9, 1, 2, 3];
        assert_eq!(parse_mac(&mac_str(&m)), Some(m));
        assert!(vendor(&m).starts_with("Nokia Shanghai Bell"));
        assert!(vendor(&[0x02, 0, 0, 0, 0, 0]).contains("randomized"));
    }

    #[test]
    fn a_made_up_address_is_told_from_a_makers_one() {
        let random = [
            "DA-A1-19-00-00-01",
            "06-00-00-00-00-01",
            "AE-00-00-00-00-01",
            "7E-00-00-00-00-01",
        ];
        let real = [
            "28-6F-B9-01-02-03",
            "00-15-5D-00-00-01",
            "FC-00-00-00-00-01",
        ];
        assert!(random.iter().all(|s| is_random(&parse_mac(s).unwrap())));
        assert!(real.iter().all(|s| !is_random(&parse_mac(s).unwrap())));
    }

    #[test]
    fn subnet_range() {
        let a = Adapter {
            ip: parse_ip("192.168.1.77").unwrap(),
            prefix: 24,
            ..Default::default()
        };
        let (lo, hi) = a.subnet();
        assert_eq!(
            (ip_str(lo), ip_str(hi)),
            ("192.168.1.1".into(), "192.168.1.254".into())
        );
    }

    fn ip(s: &str) -> u32 {
        parse_ip(s).unwrap_or_default()
    }

    fn wifi() -> Adapter {
        Adapter {
            id: "{wifi}".into(),
            gateway: Some(ip("192.168.0.1")),
            ..Default::default()
        }
    }

    #[test]
    fn a_second_address_on_an_adapter_gets_its_own_entry() {
        let both = per_address(
            &wifi(),
            &[(ip("192.168.0.113"), 22), (ip("192.168.40.7"), 24)],
        );
        let ids: Vec<&str> = both.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, ["{wifi}", "{wifi}@192.168.40.7"]);
        assert_eq!(both[1].ip, ip("192.168.40.7"));
        assert_eq!(both[1].prefix, 24);
    }

    #[test]
    fn the_router_stays_with_the_address_whose_network_it_is_in() {
        let both = per_address(
            &wifi(),
            &[(ip("192.168.0.113"), 22), (ip("192.168.40.7"), 24)],
        );
        assert_eq!(both[0].gateway, Some(ip("192.168.0.1")));
        assert_eq!(both[1].gateway, None);
    }

    #[test]
    fn a_saved_second_address_that_has_gone_falls_back_to_its_adapter() {
        let all = [
            Adapter {
                id: "{wired}".into(),
                ..Default::default()
            },
            wifi(),
        ];
        let pick_id = |chosen| pick(&all, chosen).map(|a| a.id.as_str());
        assert_eq!(pick_id("{wifi}@192.168.40.7"), Some("{wifi}"));
        assert_eq!(pick_id("{wifi}"), Some("{wifi}"));
        assert_eq!(pick_id("{gone}"), Some("{wired}"));
        assert_eq!(pick_id(""), Some("{wired}"));
        assert_eq!(pick(&[], "{wifi}"), None);
    }

    #[test]
    fn self_assigned_addresses_are_told_apart() {
        assert!(is_self_assigned(ip("169.254.129.33")));
        assert!(!is_self_assigned(ip("192.168.0.113")));
    }

    #[test]
    fn a_neighbour_known_by_both_ipv4_and_ipv6_is_listed_by_its_ipv4_address() {
        let (a, b) = ([0x28, 0x6f, 0xb9, 1, 2, 3], [0x28, 0x6f, 0xb9, 4, 5, 6]);
        let rows = [
            (None, a),
            (Some(ip("192.168.0.20")), a),
            (None, a),
            (None, b),
            (Some(ip("192.168.0.20")), a),
        ];
        assert_eq!(
            pair_up(&rows),
            [
                Neighbour {
                    mac: a,
                    ip: Some(ip("192.168.0.20"))
                },
                Neighbour { mac: b, ip: None },
            ]
        );
    }

    #[test]
    fn a_device_with_two_ipv4_addresses_is_listed_twice() {
        let a = [0x28, 0x6f, 0xb9, 1, 2, 3];
        let rows = [(Some(ip("192.168.0.20")), a), (Some(ip("169.254.9.9")), a)];
        assert_eq!(pair_up(&rows).len(), 2);
    }

    #[test]
    #[ignore = "needs a network with IPv6 devices"]
    fn ipv6_devices_on_the_link_answer_the_all_nodes_address() {
        let a = adapters()
            .into_iter()
            .find(|a| a.gateway.is_some())
            .unwrap_or_default();
        assert!(!link_neighbours(&a, 1000).is_empty());
    }

    #[test]
    fn mdns_answer() {
        let mut b = ptr_query(parse_ip("10.0.0.9").unwrap());
        b[7] = 1; // one answer
        b.extend([0xc0, 12, 0, 12, 0, 1, 0, 0, 0, 9, 0, 13, 5]);
        b.extend(b"phone");
        b.push(5);
        b.extend(b"local");
        b.push(0);
        assert_eq!(ptr_answer(&b).as_deref(), Some("phone"));
        assert!(ptr_answer(&b[..20]).is_none());
        // A name that points at itself must not hang.
        assert!(dns_read(&[0xc0, 0], 0).is_none());
    }

    #[test]
    fn netbios_answer() {
        let mut b = vec![0u8; 56];
        b.push(1);
        b.extend(b"MYPC           \0");
        b.extend([4, 0]);
        assert_eq!(netbios_name(&b).as_deref(), Some("MYPC"));
        assert!(netbios_name(&b[..60]).is_none());
    }

    #[test]
    fn description_stays_on_device() {
        assert!(fetch_description("http://example.com/x", 0x0a000001).is_none());
        assert_eq!(
            tag(
                "<a><friendlyName>TV &amp; Box</friendlyName></a>",
                "friendlyName"
            ),
            "TV & Box"
        );
    }
}
