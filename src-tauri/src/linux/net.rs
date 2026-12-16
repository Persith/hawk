//! Shared Linux LAN IPv4 discovery and `/proc/net/route` default-gateway scoring.
//! Used by both `phone::session` and `kvm::netinfo`.

use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr};

pub fn is_private_lan_v4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    if ip.is_loopback() || ip.is_unspecified() || (o[0] == 169 && o[1] == 254) {
        return false;
    }
    (o[0] == 192 && o[1] == 168)
        || o[0] == 10
        || (o[0] == 172 && (16..=31).contains(&o[1]))
}

pub fn is_virtual_adapter(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    const VIRTUAL_KEYWORDS: &[&str] = &[
        "vethernet",
        "hyper-v",
        "virtualbox",
        "vmware",
        "wsl",
        "tailscale",
        "zerotier",
        "wireguard",
        "tap-",
        "tun",
        "vpn",
        "loopback",
        "docker",
        "bluetooth",
        "npcap",
        "radmin",
        "hamachi",
        "br-",
        "virbr",
        "veth",
        "lxc",
        "lxd",
    ];
    VIRTUAL_KEYWORDS.iter().any(|k| lower.contains(k))
}

pub fn default_route_iface() -> Option<String> {
    let raw = std::fs::read_to_string("/proc/net/route").ok()?;
    parse_default_route_iface(&raw)
}

pub(crate) fn parse_default_route_iface(proc_net_route: &str) -> Option<String> {
    for line in proc_net_route.lines().skip(1) {
        let mut cols = line.split_whitespace();
        let iface = cols.next()?;
        let dest = cols.next()?;
        if dest == "00000000" {
            return Some(iface.to_string());
        }
    }
    None
}

fn score_ipv4(iface_name: &str, ip: Ipv4Addr, def_iface: Option<&str>) -> i32 {
    let mut score = 0;
    if def_iface == Some(iface_name) {
        score += 100;
    }
    if std::path::Path::new(&format!("/sys/class/net/{iface_name}/wireless")).is_dir() {
        score += 30;
    } else {
        score += 25;
    }
    let oct = ip.octets();
    score += if oct[0] == 192 && oct[1] == 168 {
        15
    } else if oct[0] == 10 {
        10
    } else if oct[0] == 172 && (16..=31).contains(&oct[1]) {
        5
    } else {
        0
    };
    score
}

/// Returns `(primary_ipv4, other_ipv4s)` sorted by default route, wireless/ethernet preference, and RFC1918 LAN priority.
pub fn discover_lan_ipv4s() -> (Option<Ipv4Addr>, Vec<Ipv4Addr>) {
    let Ok(ifaces) = if_addrs::get_if_addrs() else {
        return (None, Vec::new());
    };
    let def = default_route_iface();
    let mut ranked: Vec<(i32, Ipv4Addr)> = Vec::new();
    let mut seen: HashSet<Ipv4Addr> = HashSet::new();

    for iface in ifaces {
        if iface.is_loopback() || is_virtual_adapter(&iface.name) {
            continue;
        }
        let IpAddr::V4(ip) = iface.addr.ip() else {
            continue;
        };
        if ip.is_loopback() || ip.is_unspecified() || ip.is_link_local() {
            continue;
        }
        if !seen.insert(ip) {
            continue;
        }
        let s = score_ipv4(&iface.name, ip, def.as_deref());
        ranked.push((s, ip));
    }

    ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let mut iter = ranked.into_iter().map(|(_, ip)| ip);
    let primary = iter.next();
    let others: Vec<Ipv4Addr> = iter.collect();
    (primary, others)
}

/// Returns the best private RFC1918 LAN IPv4 address for outbound discovery/phone linking.
pub fn discover_best_private_lan_ipv4() -> Option<Ipv4Addr> {
    let (primary, others) = discover_lan_ipv4s();
    std::iter::once(primary)
        .flatten()
        .chain(others)
        .find(|ip| is_private_lan_v4(*ip))
}
