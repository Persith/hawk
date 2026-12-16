//! Enumeration of monitors, virtual desktop coordinates, DPI scaling, and active edge geometry.

use crate::kvm::store::EdgeConfig;
use serde::{Deserialize, Serialize};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

#[cfg(windows)]
use windows::core::PCWSTR;
#[cfg(windows)]
use windows::Win32::Foundation::{BOOL, LPARAM, RECT};
#[cfg(windows)]
use windows::Win32::Graphics::Gdi::{
    EnumDisplayDevicesW, EnumDisplayMonitors, GetMonitorInfoW, DISPLAY_DEVICEW, HDC, HMONITOR,
    MONITORINFOEXW,
};
#[cfg(windows)]
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorInfo {
    pub id: String,
    pub device: String,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub primary: bool,
    pub scale: f64,
}

#[cfg(windows)]
unsafe extern "system" fn enum_monitors_proc(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _rc: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let out = &mut *(lparam.0 as *mut Vec<MonitorInfo>);
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    if !GetMonitorInfoW(hmonitor, &mut info as *mut MONITORINFOEXW as *mut _).as_bool() {
        return BOOL(1);
    }

    let rc = info.monitorInfo.rcMonitor;
    let width = (rc.right - rc.left).max(1);
    let height = (rc.bottom - rc.top).max(1);
    let primary = (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0;

    let dev_len = info
        .szDevice
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(info.szDevice.len());
    let device = String::from_utf16_lossy(&info.szDevice[..dev_len]);

    let friendly = query_friendly_monitor_name(&info.szDevice).unwrap_or_else(|| {
        let short = device.trim_start_matches("\\\\.\\");
        if primary {
            format!("{short} (Principal)")
        } else {
            short.to_string()
        }
    });

    let mut dpi_x: u32 = 96;
    let mut dpi_y: u32 = 96;
    if GetDpiForMonitor(hmonitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y).is_err() || dpi_x == 0 {
        dpi_x = 96;
    }
    let scale = ((dpi_x as f64 / 96.0) * 100.0).round() / 100.0;
    let id = format!("{}_{}x{}", device, width, height);

    out.push(MonitorInfo {
        id,
        device,
        name: friendly,
        x: rc.left,
        y: rc.top,
        width,
        height,
        primary,
        scale,
    });
    BOOL(1)
}

#[cfg(windows)]
unsafe fn query_friendly_monitor_name(sz_device: &[u16]) -> Option<String> {
    let mut dd = DISPLAY_DEVICEW::default();
    dd.cb = std::mem::size_of::<DISPLAY_DEVICEW>() as u32;
    if EnumDisplayDevicesW(PCWSTR(sz_device.as_ptr()), 0, &mut dd, 0).as_bool() {
        let len = dd
            .DeviceString
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(dd.DeviceString.len());
        let s = String::from_utf16_lossy(&dd.DeviceString[..len]).trim().to_string();
        if !s.is_empty() {
            return Some(s);
        }
    }
    None
}

/// The monitor list, re-read from Windows at most every `MONITOR_CACHE_TTL`: the KVM asks for it on every remote
/// mouse move and on every overlay repaint (2000+ times a second with a fast mouse), and enumerating the monitors each
/// time made the controlled PC fall behind the incoming moves (lag that grew, and stutters).
pub fn list_monitors() -> Vec<MonitorInfo> {
    static CACHE: OnceLock<Mutex<Option<(Instant, Vec<MonitorInfo>)>>> = OnceLock::new();
    let cell = CACHE.get_or_init(|| Mutex::new(None));
    let mut g = cell.lock().unwrap();
    if let Some((at, list)) = g.as_ref() {
        if at.elapsed() < MONITOR_CACHE_TTL {
            return list.clone();
        }
    }
    let fresh = list_monitors_fresh();
    *g = Some((Instant::now(), fresh.clone()));
    fresh
}

const MONITOR_CACHE_TTL: Duration = Duration::from_millis(1000);

#[cfg(windows)]
fn list_monitors_fresh() -> Vec<MonitorInfo> {
    let mut list: Vec<MonitorInfo> = Vec::new();
    unsafe {
        let ptr = &mut list as *mut Vec<MonitorInfo>;
        let _ = EnumDisplayMonitors(HDC::default(), None, Some(enum_monitors_proc), LPARAM(ptr as isize));
    }
    list.sort_by(|a, b| b.primary.cmp(&a.primary).then_with(|| a.x.cmp(&b.x)).then_with(|| a.y.cmp(&b.y)));
    if list.is_empty() {
        list.push(MonitorInfo {
            id: "\\\\.\\DISPLAY1_1920x1080".to_string(),
            device: "\\\\.\\DISPLAY1".to_string(),
            name: "Monitor Principal".to_string(),
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            primary: true,
            scale: 1.0,
        });
    }
    list
}

#[cfg(target_os = "linux")]
fn list_monitors_gdk() -> Vec<MonitorInfo> {
    use gtk::gdk;
    use gtk::prelude::*;

    if crate::core::APP.get().is_none() {
        return Vec::new();
    }
    crate::linux::window::on_main(|| {
        let Some(display) = gdk::Display::default() else {
            return Vec::new();
        };
        let n = display.n_monitors();
        let mut out = Vec::with_capacity(n as usize);
        for i in 0..n {
            if let Some(m) = display.monitor(i) {
                let g = m.geometry();
                let primary = m.is_primary();
                let dev = format!("Display-{}", i + 1);
                let friendly = m
                    .model()
                    .map(|s| s.to_string())
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| {
                        if primary {
                            format!("{dev} (Principal)")
                        } else {
                            dev.clone()
                        }
                    });
                let w = g.width().max(1);
                let h = g.height().max(1);
                out.push(MonitorInfo {
                    id: format!("{dev}_{w}x{h}"),
                    device: dev,
                    name: friendly,
                    x: g.x(),
                    y: g.y(),
                    width: w,
                    height: h,
                    primary,
                    scale: (m.scale_factor().max(1) as f64 * 100.0).round() / 100.0,
                });
            }
        }
        out
    })
    .unwrap_or_default()
}

#[cfg(target_os = "linux")]
fn list_monitors_x11() -> Vec<MonitorInfo> {
    use x11rb::connection::Connection as _;
    use x11rb::protocol::randr::ConnectionExt as _;

    let Ok((conn, screen_num)) = x11rb::rust_connection::RustConnection::connect(None) else {
        return Vec::new();
    };
    let screen = &conn.setup().roots[screen_num];
    let gdk_geos = crate::linux::capture::gdk_monitors_geometry();
    let Ok(res_cookie) = conn.randr_get_screen_resources_current(screen.root) else {
        return Vec::new();
    };
    let Ok(res) = res_cookie.reply() else {
        return Vec::new();
    };
    let primary_out = conn
        .randr_get_output_primary(screen.root)
        .ok()
        .and_then(|c| c.reply().ok())
        .map(|r| r.output)
        .unwrap_or(0);

    let mut out = Vec::new();
    for (idx, &crtc) in res.crtcs.iter().enumerate() {
        let Ok(ci_cookie) = conn.randr_get_crtc_info(crtc, res.config_timestamp) else {
            continue;
        };
        let Ok(ci) = ci_cookie.reply() else { continue };
        if ci.width == 0 || ci.height == 0 || ci.outputs.is_empty() {
            continue;
        }
        let first_out = ci.outputs[0];
        let primary = ci.outputs.contains(&primary_out) || (primary_out == 0 && idx == 0);
        let out_name = conn
            .randr_get_output_info(first_out, res.config_timestamp)
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|o| String::from_utf8_lossy(&o.name).trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("X11-{}", idx + 1));

        let scale = gdk_geos
            .iter()
            .find(|(_, _, gw, gh, _)| *gw > 0 && *gh > 0 && (*gw == ci.width as i32 || (ci.width as f32 / *gw as f32 - 2.0).abs() < 0.1))
            .map(|(_, _, gw, _, gs)| ((ci.width as f64 / (*gw).max(1) as f64).max(*gs as f64) * 100.0).round() / 100.0)
            .unwrap_or(1.0);
        let w = ci.width as i32;
        let h = ci.height as i32;
        out.push(MonitorInfo {
            id: format!("{out_name}_{w}x{h}"),
            device: out_name.clone(),
            name: if primary {
                format!("{out_name} (Principal)")
            } else {
                out_name
            },
            x: ci.x as i32,
            y: ci.y as i32,
            width: w,
            height: h,
            primary,
            scale,
        });
    }
    out
}

#[cfg(target_os = "linux")]
fn list_monitors_fresh() -> Vec<MonitorInfo> {
    let mut list = if crate::linux::env::uses_wayland_gtk() {
        list_monitors_gdk()
    } else {
        let x = list_monitors_x11();
        if x.is_empty() { list_monitors_gdk() } else { x }
    };
    list.sort_by(|a, b| b.primary.cmp(&a.primary).then_with(|| a.x.cmp(&b.x)).then_with(|| a.y.cmp(&b.y)));
    if list.is_empty() {
        list.push(MonitorInfo {
            id: "Display-1_1920x1080".to_string(),
            device: "Display-1".to_string(),
            name: "Monitor Principal".to_string(),
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            primary: true,
            scale: 1.0,
        });
    }
    list
}

pub fn resolve_edge_monitor(edge: &EdgeConfig) -> MonitorInfo {
    let list = list_monitors();
    if !edge.monitor_id.is_empty() {
        if let Some(m) = list.iter().find(|m| m.id == edge.monitor_id) {
            return m.clone();
        }
        // Fallback if resolution changed but device name still matches
        if let Some(dev) = edge.monitor_id.split('_').next() {
            if let Some(m) = list.iter().find(|m| m.device == dev) {
                return m.clone();
            }
        }
    }
    list.into_iter()
        .find(|m| m.primary)
        .unwrap_or_else(|| list_monitors().remove(0))
}


pub fn clamp_to_monitors(x: i32, y: i32) -> (i32, i32) {
    let list = list_monitors();
    clamp_to_monitors_in(&list, x, y)
}

pub fn clamp_to_monitors_in(list: &[MonitorInfo], x: i32, y: i32) -> (i32, i32) {
    for m in list {
        if x >= m.x && x < m.x + m.width && y >= m.y && y < m.y + m.height {
            return (x, y);
        }
    }
    // Project onto the nearest monitor rectangle so cursor cannot get lost in dead space between differently sized monitors
    let mut best = (x, y);
    let mut best_dist = i64::MAX;
    for m in list {
        let cx = x.clamp(m.x, (m.x + m.width - 1).max(m.x));
        let cy = y.clamp(m.y, (m.y + m.height - 1).max(m.y));
        let dx = (x - cx) as i64;
        let dy = (y - cy) as i64;
        let dist = dx * dx + dy * dy;
        if dist < best_dist {
            best_dist = dist;
            best = (cx, cy);
        }
    }
    best
}

/// Checks if a point `(x, y)` moving by `(dx, dy)` just crossed the configured edge of `mon`.
/// Returns `Some(normalized_ratio_0_to_1)` along that edge when crossed outward.
pub fn check_edge_hit(mon: &MonitorInfo, side: &str, x: i32, y: i32, dx: i32, dy: i32) -> Option<f64> {
    let left = mon.x;
    let right = mon.x + mon.width - 1;
    let top = mon.y;
    let bottom = mon.y + mon.height - 1;
    let margin = 2;

    match side {
        "left" => {
            if dx < 0 && y >= top && y <= bottom && x <= left + margin {
                let ratio = ((y - top) as f64 / (mon.height.max(1) as f64)).clamp(0.0, 1.0);
                return Some(ratio);
            }
        }
        "right" => {
            if dx > 0 && y >= top && y <= bottom && x >= right - margin {
                let ratio = ((y - top) as f64 / (mon.height.max(1) as f64)).clamp(0.0, 1.0);
                return Some(ratio);
            }
        }
        "top" => {
            if dy < 0 && x >= left && x <= right && y <= top + margin {
                let ratio = ((x - left) as f64 / (mon.width.max(1) as f64)).clamp(0.0, 1.0);
                return Some(ratio);
            }
        }
        "bottom" => {
            if dy > 0 && x >= left && x <= right && y >= bottom - margin {
                let ratio = ((x - left) as f64 / (mon.width.max(1) as f64)).clamp(0.0, 1.0);
                return Some(ratio);
            }
        }
        _ => {}
    }
    None
}

/// Computes the entry point slightly inside (`inset` px) our configured edge for a proportional position `ratio` (`0.0..=1.0`).
pub fn entry_point_for_edge(mon: &MonitorInfo, side: &str, ratio: f64, inset: i32) -> (i32, i32) {
    let r = ratio.clamp(0.0, 1.0);
    let left = mon.x;
    let right = (mon.x + mon.width - 1).max(left);
    let top = mon.y;
    let bottom = (mon.y + mon.height - 1).max(top);
    let ins = inset.max(4);

    let along_y = (top + ((mon.height as f64) * r).round() as i32).clamp(top + 2, (bottom - 2).max(top));
    let along_x = (left + ((mon.width as f64) * r).round() as i32).clamp(left + 2, (right - 2).max(left));

    match side {
        "left" => ((left + ins).min(right), along_y),
        "right" => ((right - ins).max(left), along_y),
        "top" => (along_x, (top + ins).min(bottom)),
        "bottom" => (along_x, (bottom - ins).max(top)),
        _ => ((right - ins).max(left), along_y),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mon(id: &str, x: i32, y: i32, w: i32, h: i32, scale: f64, primary: bool) -> MonitorInfo {
        MonitorInfo {
            id: id.to_string(),
            device: id.to_string(),
            name: id.to_string(),
            x,
            y,
            width: w,
            height: h,
            primary,
            scale,
        }
    }

    #[test]
    fn mixed_scale_edge_hit_entry_and_clamp() {
        let mons = vec![
            mon("DP-1", 0, 0, 1920, 1080, 1.0, true),
            mon("HDMI-1", 1920, 200, 1280, 720, 1.5, false),
        ];

        // Right edge cross on primary 1x monitor at midpoint
        let ratio = check_edge_hit(&mons[0], "right", 1919, 540, 4, 0).expect("hit right edge");
        assert!((ratio - 0.5).abs() < 0.01);

        // Moving opposite direction does not trigger edge cross
        assert!(check_edge_hit(&mons[0], "right", 1919, 540, -3, 0).is_none());

        // Top edge cross on scaled secondary monitor preserves proportional ratio
        let top_r = check_edge_hit(&mons[1], "top", 1920 + 640, 200, 0, -2).expect("hit top edge");
        assert!((top_r - 0.5).abs() < 0.01);

        // Entry point lands inside monitor by at least inset px
        let (ex, ey) = entry_point_for_edge(&mons[1], "left", 0.5, 24);
        assert_eq!(ex, 1920 + 24);
        assert_eq!(ey, 200 + 360);

        // Dead space above HDMI-1 clamps cleanly to nearest monitor pixel
        assert_eq!(clamp_to_monitors_in(&mons, 2100, 50), (2100, 200));
    }
}
