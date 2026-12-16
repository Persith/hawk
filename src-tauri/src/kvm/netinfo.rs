//! Active local IPv4 discovery with a 5s cache.
//! Prefers interfaces that have a default gateway and filters out virtual/tunnel adapters.

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::Serialize;

const CACHE_TTL: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalIpInfo {
    pub principal: Option<String>,
    pub porta: u16,
    pub outros: Vec<String>,
}

struct CachedIps {
    at: Instant,
    principal: Option<String>,
    outros: Vec<String>,
}

static IP_CACHE: OnceLock<Mutex<Option<CachedIps>>> = OnceLock::new();

fn cache_mutex() -> &'static Mutex<Option<CachedIps>> {
    IP_CACHE.get_or_init(|| Mutex::new(None))
}

pub fn local_ip_info() -> LocalIpInfo {
    let porta = crate::kvm::link::listening_port();
    {
        let guard = cache_mutex().lock().unwrap();
        if let Some(ref c) = *guard {
            if c.at.elapsed() < CACHE_TTL {
                return LocalIpInfo {
                    principal: c.principal.clone(),
                    porta,
                    outros: c.outros.clone(),
                };
            }
        }
    }

    let (principal, outros) = query_local_ips();
    {
        let mut guard = cache_mutex().lock().unwrap();
        *guard = Some(CachedIps {
            at: Instant::now(),
            principal: principal.clone(),
            outros: outros.clone(),
        });
    }

    LocalIpInfo {
        principal,
        porta,
        outros,
    }
}

#[cfg(target_os = "linux")]
fn query_local_ips() -> (Option<String>, Vec<String>) {
    let (principal, others) = crate::linux::net::discover_lan_ipv4s();
    (
        principal.map(|ip| ip.to_string()),
        others.into_iter().map(|ip| ip.to_string()).collect(),
    )
}

#[cfg(windows)]
const IF_TYPE_LOOPBACK: u32 = 24;
#[cfg(windows)]
const IF_TYPE_TUNNEL: u32 = 131;
#[cfg(windows)]
const IGNORED_ADAPTER_KEYWORDS: &[&str] = &[
    "vethernet",
    "hyper-v",
    "virtualbox",
    "vmware",
    "wsl",
    "docker",
    "tap-windows",
    "npcap",
    "bluetooth",
    "loopback",
];

#[cfg(windows)]
fn is_ignored_adapter(friendly: &str, desc: &str) -> bool {
    let f = friendly.to_ascii_lowercase();
    let d = desc.to_ascii_lowercase();
    IGNORED_ADAPTER_KEYWORDS
        .iter()
        .any(|kw| f.contains(kw) || d.contains(kw))
}

#[cfg(windows)]
fn is_private_lan(ip: std::net::Ipv4Addr) -> bool {
    let o = ip.octets();
    o[0] == 10
        || (o[0] == 172 && (16..=31).contains(&o[1]))
        || (o[0] == 192 && o[1] == 168)
}

#[cfg(windows)]
fn query_local_ips() -> (Option<String>, Vec<String>) {
    use std::collections::HashSet;
    use std::net::Ipv4Addr;
    use windows::Win32::Foundation::ERROR_BUFFER_OVERFLOW;
    use windows::Win32::NetworkManagement::IpHelper::{
        GetAdaptersAddresses, GAA_FLAG_INCLUDE_GATEWAYS, IP_ADAPTER_ADDRESSES_LH,
    };
    use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};
    let mut size: u32 = 16 * 1024;
    let mut buf = vec![0u8; size as usize];

    let rc = unsafe {
        GetAdaptersAddresses(
            AF_INET.0 as u32,
            GAA_FLAG_INCLUDE_GATEWAYS,
            None,
            Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
            &mut size,
        )
    };
    if rc == ERROR_BUFFER_OVERFLOW.0 {
        buf.resize(size as usize, 0);
        let rc2 = unsafe {
            GetAdaptersAddresses(
                AF_INET.0 as u32,
                GAA_FLAG_INCLUDE_GATEWAYS,
                None,
                Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
                &mut size,
            )
        };
        if rc2 != 0 {
            return (None, Vec::new());
        }
    } else if rc != 0 {
        return (None, Vec::new());
    }

    let mut gateway_ips: Vec<Ipv4Addr> = Vec::new();
    let mut other_ips: Vec<Ipv4Addr> = Vec::new();
    let mut seen: HashSet<Ipv4Addr> = HashSet::new();

    let mut ptr = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
    while !ptr.is_null() {
        let adapter = unsafe { &*ptr };
        if adapter.OperStatus == IfOperStatusUp
            && adapter.IfType != IF_TYPE_LOOPBACK
            && adapter.IfType != IF_TYPE_TUNNEL
        {
            let friendly = unsafe {
                if adapter.FriendlyName.is_null() {
                    String::new()
                } else {
                    adapter.FriendlyName.to_string().unwrap_or_default()
                }
            };
            let desc = unsafe {
                if adapter.Description.is_null() {
                    String::new()
                } else {
                    adapter.Description.to_string().unwrap_or_default()
                }
            };

            if !is_ignored_adapter(&friendly, &desc) {
                let has_gateway = !adapter.FirstGatewayAddress.is_null();
                let mut u = adapter.FirstUnicastAddress;
                while !u.is_null() {
                    let ua = unsafe { &*u };
                    let sa = ua.Address.lpSockaddr;
                    if !sa.is_null() && unsafe { (*sa).sa_family } == AF_INET {
                        let sin = unsafe { &*(sa as *const SOCKADDR_IN) };
                        let ip = Ipv4Addr::from(u32::from_be(unsafe { sin.sin_addr.S_un.S_addr }));
                        if !ip.is_loopback()
                            && !ip.is_unspecified()
                            && !ip.is_link_local()
                            && seen.insert(ip)
                        {
                            if has_gateway {
                                gateway_ips.push(ip);
                            } else {
                                other_ips.push(ip);
                            }
                        }
                    }
                    u = ua.Next;
                }
            }
        }
        ptr = adapter.Next;
    }

    // Prefer RFC1918 LAN addresses among gateway interfaces first.
    gateway_ips.sort_by_key(|ip| if is_private_lan(*ip) { 0u8 } else { 1u8 });
    other_ips.sort_by_key(|ip| if is_private_lan(*ip) { 0u8 } else { 1u8 });

    let mut all: Vec<Ipv4Addr> = Vec::with_capacity(gateway_ips.len() + other_ips.len());
    all.extend(gateway_ips);
    all.extend(other_ips);

    if let Some(first) = all.first().copied() {
        let outros = all.into_iter().skip(1).map(|ip| ip.to_string()).collect();
        (Some(first.to_string()), outros)
    } else {
        (None, Vec::new())
    }
}
