use std::net::{IpAddr, Ipv4Addr};
use std::time::{SystemTime, UNIX_EPOCH};

use rand::RngCore;
use serde::Serialize;

#[derive(Clone, Debug)]
pub struct SessionToken {
    pub token: String,
}

impl SessionToken {
    pub fn generate() -> Self {
        let mut bytes = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut bytes);
        let token = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
        Self { token }
    }

    pub fn matches(&self, candidate: &str) -> bool {
        constant_time_eq(self.token.as_bytes(), candidate.as_bytes())
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn discover_lan_ipv4() -> Option<Ipv4Addr> {
    discover_via_adapters().or_else(discover_via_udp_route)
}

pub fn is_private_lan_v4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    if ip.is_loopback() || ip.is_unspecified() || (o[0] == 169 && o[1] == 254) {
        return false;
    }
    (o[0] == 192 && o[1] == 168)
        || o[0] == 10
        || (o[0] == 172 && (16..=31).contains(&o[1]))
}

#[cfg(windows)]
fn is_virtual_adapter(text: &str) -> bool {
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
    ];
    VIRTUAL_KEYWORDS.iter().any(|k| lower.contains(k))
}

fn discover_via_adapters() -> Option<Ipv4Addr> {
    os_net::discover_via_adapters()
}

fn discover_via_udp_route() -> Option<Ipv4Addr> {
    let sock = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("8.8.8.8:80").ok()?;
    match sock.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if is_private_lan_v4(ip) => Some(ip),
        _ => None,
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct PcNetInfo {
    pub kind: String,     // "wifi" | "ethernet" | "unknown"
    pub band: String,     // "2.4 GHz" | "5 GHz" | "6 GHz" | "Cabo" | ""
    #[serde(rename = "linkMbps")]
    pub link_mbps: u64,
}

pub fn query_pc_net_info() -> PcNetInfo {
    os_net::query_pc_net_info()
}

#[cfg(target_os = "linux")]
mod os_net {
    use super::PcNetInfo;
    use std::net::{IpAddr, Ipv4Addr};

    pub fn discover_via_adapters() -> Option<Ipv4Addr> {
        crate::linux::net::discover_best_private_lan_ipv4()
    }

    pub fn query_pc_net_info() -> PcNetInfo {
        let iface = crate::linux::net::default_route_iface().or_else(|| {
            if_addrs::get_if_addrs().ok().and_then(|list| {
                list.into_iter()
                    .find(|i| {
                        !i.is_loopback()
                            && !crate::linux::net::is_virtual_adapter(&i.name)
                            && matches!(i.addr.ip(), IpAddr::V4(ip) if crate::linux::net::is_private_lan_v4(ip))
                    })
                    .map(|i| i.name)
            })
        });
        let Some(name) = iface else {
            return PcNetInfo { kind: "unknown".into(), band: String::new(), link_mbps: 0 };
        };
        let is_wifi = std::path::Path::new(&format!("/sys/class/net/{name}/wireless")).is_dir();
        let link_mbps = std::fs::read_to_string(format!("/sys/class/net/{name}/speed"))
            .ok()
            .and_then(|s| s.trim().parse::<i64>().ok())
            .filter(|&v| v > 0)
            .unwrap_or(0) as u64;
        if is_wifi {
            PcNetInfo { kind: "wifi".into(), band: String::new(), link_mbps }
        } else {
            PcNetInfo { kind: "ethernet".into(), band: "Cabo".into(), link_mbps }
        }
    }
}

#[cfg(windows)]
mod os_net {
    use super::{is_private_lan_v4, is_virtual_adapter, PcNetInfo};
    use std::net::Ipv4Addr;
    use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, HANDLE, WIN32_ERROR};
    use windows::Win32::NetworkManagement::IpHelper::{
        GetAdaptersAddresses, GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_INCLUDE_PREFIX,
        IP_ADAPTER_ADDRESSES_LH,
    };
    use windows::Win32::NetworkManagement::Ndis::IF_OPER_STATUS;
    use windows::Win32::NetworkManagement::WiFi::{
        dot11_phy_type_erp, dot11_phy_type_hrdsss, dot11_phy_type_ofdm, dot11_phy_type_vht,
        wlan_interface_state_connected, wlan_intf_opcode_channel_number,
        wlan_intf_opcode_current_connection, WlanCloseHandle, WlanEnumInterfaces, WlanFreeMemory,
        WlanOpenHandle, WlanQueryInterface, WLAN_CONNECTION_ATTRIBUTES, WLAN_INTERFACE_INFO_LIST,
    };
    use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};

    unsafe fn pwstr_to_string(ptr: windows::core::PWSTR) -> String {
        if ptr.is_null() {
            return String::new();
        }
        ptr.to_string().unwrap_or_default()
    }

    pub fn discover_via_adapters() -> Option<Ipv4Addr> {
        unsafe {
            let flags = GAA_FLAG_INCLUDE_PREFIX | GAA_FLAG_INCLUDE_GATEWAYS;
            let mut size: u32 = 32 * 1024;
            let mut buf: Vec<u8> = vec![0u8; size as usize];

            let mut ret = GetAdaptersAddresses(
                AF_INET.0 as u32,
                flags,
                None,
                Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
                &mut size,
            );

            if WIN32_ERROR(ret) == ERROR_BUFFER_OVERFLOW {
                buf.resize(size as usize, 0);
                ret = GetAdaptersAddresses(
                    AF_INET.0 as u32,
                    flags,
                    None,
                    Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
                    &mut size,
                );
            }

            if ret != 0 {
                return None;
            }

            let mut best: Option<(i32, Ipv4Addr)> = None;
            let mut curr = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;

            while !curr.is_null() {
                let adapter = &*curr;
                curr = adapter.Next;

                if adapter.OperStatus != IF_OPER_STATUS(1)
                    || adapter.IfType == 24
                    || adapter.IfType == 131
                {
                    continue;
                }

                let friendly = pwstr_to_string(adapter.FriendlyName);
                let desc = pwstr_to_string(adapter.Description);
                if is_virtual_adapter(&friendly) || is_virtual_adapter(&desc) {
                    continue;
                }

                let has_gateway = !adapter.FirstGatewayAddress.is_null();
                let type_bonus = match adapter.IfType {
                    71 => 30,
                    6 => 25,
                    _ => 0,
                };
                let gw_bonus = if has_gateway { 100 } else { 0 };

                let mut uni = adapter.FirstUnicastAddress;
                while !uni.is_null() {
                    let u = &*uni;
                    uni = u.Next;

                    let sa = u.Address.lpSockaddr;
                    if sa.is_null() || (*sa).sa_family != AF_INET {
                        continue;
                    }
                    let sin = &*(sa as *const SOCKADDR_IN);
                    let ip = Ipv4Addr::from(u32::from_be(sin.sin_addr.S_un.S_addr));
                    if !is_private_lan_v4(ip) {
                        continue;
                    }

                    let oct = ip.octets();
                    let subnet_bonus = if oct[0] == 192 && oct[1] == 168 {
                        15
                    } else if oct[0] == 10 {
                        10
                    } else {
                        5
                    };

                    let score = gw_bonus + type_bonus + subnet_bonus;
                    if best.map_or(true, |(best_score, _)| score > best_score) {
                        best = Some((score, ip));
                    }
                }
            }

            best.map(|(_, ip)| ip)
        }
    }

    pub fn query_pc_net_info() -> PcNetInfo {
        let best_if_type = active_adapter_type_and_speed();
        if let Some((if_type, wired_mbps)) = best_if_type {
            if if_type == 6 {
                return PcNetInfo {
                    kind: "ethernet".to_string(),
                    band: "Cabo".to_string(),
                    link_mbps: wired_mbps,
                };
            }
        }

        if let Some(wlan) = query_wlan_info() {
            return wlan;
        }

        if let Some((if_type, mbps)) = best_if_type {
            if if_type == 6 {
                return PcNetInfo {
                    kind: "ethernet".to_string(),
                    band: "Cabo".to_string(),
                    link_mbps: mbps,
                };
            }
            if if_type == 71 {
                return PcNetInfo {
                    kind: "wifi".to_string(),
                    band: String::new(),
                    link_mbps: mbps,
                };
            }
        }

        PcNetInfo {
            kind: "unknown".to_string(),
            band: String::new(),
            link_mbps: 0,
        }
    }

    fn active_adapter_type_and_speed() -> Option<(u32, u64)> {
        unsafe {
            let flags = GAA_FLAG_INCLUDE_PREFIX | GAA_FLAG_INCLUDE_GATEWAYS;
            let mut size: u32 = 32 * 1024;
            let mut buf: Vec<u8> = vec![0u8; size as usize];

            let mut ret = GetAdaptersAddresses(
                AF_INET.0 as u32,
                flags,
                None,
                Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
                &mut size,
            );
            if WIN32_ERROR(ret) == ERROR_BUFFER_OVERFLOW {
                buf.resize(size as usize, 0);
                ret = GetAdaptersAddresses(
                    AF_INET.0 as u32,
                    flags,
                    None,
                    Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
                    &mut size,
                );
            }
            if ret != 0 {
                return None;
            }

            let mut best: Option<(i32, u32, u64)> = None;
            let mut curr = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
            while !curr.is_null() {
                let adapter = &*curr;
                curr = adapter.Next;

                if adapter.OperStatus != IF_OPER_STATUS(1)
                    || adapter.IfType == 24
                    || adapter.IfType == 131
                {
                    continue;
                }
                let friendly = pwstr_to_string(adapter.FriendlyName);
                let desc = pwstr_to_string(adapter.Description);
                if is_virtual_adapter(&friendly) || is_virtual_adapter(&desc) {
                    continue;
                }
                let has_gw = !adapter.FirstGatewayAddress.is_null();
                let mut has_private_v4 = false;
                let mut uni = adapter.FirstUnicastAddress;
                while !uni.is_null() {
                    let u = &*uni;
                    uni = u.Next;
                    let sa = u.Address.lpSockaddr;
                    if !sa.is_null() && (*sa).sa_family == AF_INET {
                        let sin = &*(sa as *const SOCKADDR_IN);
                        let ip = Ipv4Addr::from(u32::from_be(sin.sin_addr.S_un.S_addr));
                        if is_private_lan_v4(ip) {
                            has_private_v4 = true;
                            break;
                        }
                    }
                }
                if !has_private_v4 {
                    continue;
                }

                let score = (if has_gw { 100 } else { 0 })
                    + match adapter.IfType {
                        71 => 30,
                        6 => 25,
                        _ => 0,
                    };
                let mbps = adapter.TransmitLinkSpeed / 1_000_000;
                if best.map_or(true, |(bs, _, _)| score > bs) {
                    best = Some((score, adapter.IfType, mbps));
                }
            }
            best.map(|(_, t, m)| (t, m))
        }
    }

    fn query_wlan_info() -> Option<PcNetInfo> {
        unsafe {
            let mut negotiated = 0u32;
            let mut handle = HANDLE::default();
            if WlanOpenHandle(2, None, &mut negotiated, &mut handle) != 0 {
                return None;
            }

            let mut list_ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
            if WlanEnumInterfaces(handle, None, &mut list_ptr) != 0 || list_ptr.is_null() {
                let _ = WlanCloseHandle(handle, None);
                return None;
            }

            let mut out: Option<PcNetInfo> = None;
            let count = (*list_ptr).dwNumberOfItems as usize;
            let items = std::slice::from_raw_parts((*list_ptr).InterfaceInfo.as_ptr(), count);

            for iface in items {
                if iface.isState != wlan_interface_state_connected {
                    continue;
                }

                let mut conn_size = 0u32;
                let mut conn_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
                if WlanQueryInterface(
                    handle,
                    &iface.InterfaceGuid,
                    wlan_intf_opcode_current_connection,
                    None,
                    &mut conn_size,
                    &mut conn_ptr,
                    None,
                ) == 0
                    && !conn_ptr.is_null()
                {
                    let attrs = &*(conn_ptr as *const WLAN_CONNECTION_ATTRIBUTES);
                    let rx_kbps = attrs.wlanAssociationAttributes.ulRxRate;
                    let tx_kbps = attrs.wlanAssociationAttributes.ulTxRate;
                    let link_mbps = (rx_kbps.max(tx_kbps) / 1000) as u64;
                    let phy = attrs.wlanAssociationAttributes.dot11PhyType;
                    WlanFreeMemory(conn_ptr);

                    let mut band = String::new();
                    let mut ch_size = 0u32;
                    let mut ch_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
                    if WlanQueryInterface(
                        handle,
                        &iface.InterfaceGuid,
                        wlan_intf_opcode_channel_number,
                        None,
                        &mut ch_size,
                        &mut ch_ptr,
                        None,
                    ) == 0
                        && !ch_ptr.is_null()
                    {
                        let ch = *(ch_ptr as *const u32);
                        WlanFreeMemory(ch_ptr);
                        band = if (1..=14).contains(&ch) {
                            "2.4 GHz".to_string()
                        } else if (32..=177).contains(&ch) {
                            "5 GHz".to_string()
                        } else if ch > 0 {
                            "6 GHz".to_string()
                        } else {
                            String::new()
                        };
                    }

                    if band.is_empty() {
                        if phy == dot11_phy_type_erp || phy == dot11_phy_type_hrdsss {
                            band = "2.4 GHz".to_string();
                        } else if phy == dot11_phy_type_ofdm || phy == dot11_phy_type_vht {
                            band = "5 GHz".to_string();
                        }
                    }

                    out = Some(PcNetInfo {
                        kind: "wifi".to_string(),
                        band,
                        link_mbps,
                    });
                    break;
                }
            }

            WlanFreeMemory(list_ptr as *mut _);
            let _ = WlanCloseHandle(handle, None);
            out
        }
    }
}
