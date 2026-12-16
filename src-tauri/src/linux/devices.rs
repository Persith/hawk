//! Linux microphone mute (PulseAudio/PipeWire) and Bluetooth devices + batteries (BlueZ D-Bus + UPower + 2.4 GHz dongles).
//! Exposes the exact same API and events as Windows `devices.rs`:
//!   "mic" { muted }, "bt-devices" [...], "bt-connected", "bt-low", "bt-show".

use crate::linux::pulse::PulseClient;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use zbus::blocking::Connection;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value as ZValue};

const LOW: u8 = 20;
const RECHARGED: u8 = 25;

#[derive(Serialize, Clone, PartialEq, Debug)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub kind: &'static str,
    pub battery: Option<u8>,
    pub buds: bool,
}

static TX: Mutex<Option<Sender<&'static str>>> = Mutex::new(None);
static STATE: Mutex<(Option<bool>, Vec<Device>)> = Mutex::new((None, Vec::new()));

pub fn command(c: &'static str) {
    if let Some(tx) = TX.lock().unwrap().as_ref() {
        let _ = tx.send(c);
    }
}

pub fn resend() {
    let s = STATE.lock().unwrap();
    if let Some(m) = s.0 {
        crate::core::emit("mic", serde_json::json!({ "muted": m }));
    }
    crate::core::emit("bt-devices", s.1.clone());
}

pub fn start() {
    if TX.lock().unwrap().is_some() {
        return;
    }
    let (tx, rx) = channel::<&'static str>();
    *TX.lock().unwrap() = Some(tx);
    std::thread::spawn(move || {
        let mut pulse = PulseClient::connect();
        let mut last_bt: Option<Instant> = None;
        let mut known: Option<HashSet<String>> = None;
        let mut warned: HashSet<String> = HashSet::new();

        loop {
            let cmd = match rx.recv_timeout(Duration::from_secs(1)) {
                Ok(c) => Some(c),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            if pulse.is_none() || !pulse.as_ref().unwrap().is_ready() {
                pulse = PulseClient::connect();
            }
            if cmd == Some("mic") {
                if let Some(p) = pulse.as_mut() {
                    if let Some(next) = p.toggle_default_source_mute() {
                        update_mic(next);
                    }
                }
            }
            if let Some(p) = pulse.as_mut() {
                if let Some(muted) = p.default_source_muted() {
                    update_mic(muted);
                }
            }

            let show = cmd == Some("show");
            if show || last_bt.map_or(true, |t| t.elapsed() >= Duration::from_secs(6)) {
                last_bt = Some(Instant::now());
                let list = scan();
                let ids: HashSet<String> = list.iter().map(|d| d.id.clone()).collect();
                if let Some(prev) = &known {
                    for d in list.iter().filter(|d| !prev.contains(&d.id)) {
                        crate::core::emit("bt-connected", d.clone());
                    }
                }
                for d in &list {
                    match d.battery {
                        Some(b) if b <= LOW && !warned.contains(&d.id) => {
                            warned.insert(d.id.clone());
                            crate::core::emit("bt-low", d.clone());
                        }
                        Some(b) if b > RECHARGED => {
                            warned.remove(&d.id);
                        }
                        _ => {}
                    }
                }
                known = Some(ids);
                let changed = {
                    let mut s = STATE.lock().unwrap();
                    let c = s.1 != list;
                    s.1 = list.clone();
                    c
                };
                if changed {
                    crate::core::emit("bt-devices", list.clone());
                }
                if show {
                    crate::core::emit("bt-show", list);
                }
            }
        }
    });
}

pub fn stop() {
    TX.lock().unwrap().take();
    let mut s = STATE.lock().unwrap();
    s.0 = Some(false);
    s.1.clear();
    drop(s);
    crate::core::emit("mic", serde_json::json!({ "muted": false }));
    crate::core::emit("bt-devices", Vec::<Device>::new());
}

fn update_mic(muted: bool) {
    let mut s = STATE.lock().unwrap();
    if s.0 != Some(muted) {
        s.0 = Some(muted);
        crate::core::emit("mic", serde_json::json!({ "muted": muted }));
    }
}

fn kind_from_name(name: &str) -> &'static str {
    let n = name.to_lowercase();
    if ["iphone", "galaxy", "poco", "redmi", "pixel", "xiaomi", "moto g", "celular"]
        .iter()
        .any(|k| n.contains(k))
    {
        "celular"
    } else if n.contains("mouse") || n.contains("mx master") || n.contains("trackpad") {
        "mouse"
    } else if n.contains("keyboard") || n.contains("teclado") || n.contains("keys") || n.contains("kb") {
        "teclado"
    } else if ["buds", "fone", "head", "airpods", "ear", "audio", "sound", "jbl", "wh-", "wf-", "qc"]
        .iter()
        .any(|k| n.contains(k))
    {
        "fone"
    } else {
        "outro"
    }
}

fn kind_from_bluez(class: u32, icon: &str, name: &str) -> &'static str {
    match (class >> 8) & 0x1F {
        2 => return "celular",
        4 => return "fone",
        5 if class & 0x80 != 0 => return "mouse",
        5 if class & 0x40 != 0 => return "teclado",
        _ => {}
    }
    let ic = icon.to_ascii_lowercase();
    if ic.contains("phone") {
        "celular"
    } else if ic.contains("mouse") {
        "mouse"
    } else if ic.contains("keyboard") {
        "teclado"
    } else if ic.contains("audio") || ic.contains("headset") || ic.contains("headphone") {
        "fone"
    } else {
        kind_from_name(name)
    }
}

fn norm_addr(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_hexdigit())
        .collect::<String>()
        .to_ascii_uppercase()
}

fn z_str(map: &HashMap<String, OwnedValue>, k: &str) -> Option<String> {
    match &**map.get(k)? {
        ZValue::Str(s) => Some(s.as_str().to_string()),
        _ => None,
    }
}

fn z_bool(map: &HashMap<String, OwnedValue>, k: &str) -> Option<bool> {
    match &**map.get(k)? {
        ZValue::Bool(b) => Some(*b),
        _ => None,
    }
}

fn z_u32(map: &HashMap<String, OwnedValue>, k: &str) -> Option<u32> {
    match &**map.get(k)? {
        ZValue::U32(n) => Some(*n),
        _ => None,
    }
}

fn z_u8(map: &HashMap<String, OwnedValue>, k: &str) -> Option<u8> {
    match &**map.get(k)? {
        ZValue::U8(n) => Some(*n),
        _ => None,
    }
}

struct UpowerEntry {
    serial_norm: String,
    native_norm: String,
    model: String,
    kind: &'static str,
    pct: u8,
}

fn upower_bt_batteries(conn: &Connection) -> Vec<UpowerEntry> {
    let Ok(reply) = conn.call_method(
        Some("org.freedesktop.UPower"),
        "/org/freedesktop/UPower",
        Some("org.freedesktop.UPower"),
        "EnumerateDevices",
        &(),
    ) else {
        return Vec::new();
    };
    let Ok(paths) = reply.body().deserialize::<Vec<OwnedObjectPath>>() else { return Vec::new() };
    let mut out = Vec::new();
    for path in paths {
        let Ok(msg) = conn.call_method(
            Some("org.freedesktop.UPower"),
            path.as_str(),
            Some("org.freedesktop.DBus.Properties"),
            "GetAll",
            &("org.freedesktop.UPower.Device",),
        ) else {
            continue;
        };
        let Ok(props) = msg.body().deserialize::<HashMap<String, OwnedValue>>() else { continue };
        if !z_bool(&props, "IsPresent").unwrap_or(false) {
            continue;
        }
        let typ = z_u32(&props, "Type").unwrap_or(0);
        let kind = match typ {
            5 => "mouse",
            6 => "teclado",
            17 | 19 => "fone",
            _ => continue,
        };
        let pct = match props.get("Percentage").map(|v| &**v) {
            Some(ZValue::F64(f)) if *f >= 0.0 && *f <= 100.0 => f.round() as u8,
            _ => continue,
        };
        let serial_norm = norm_addr(&z_str(&props, "Serial").unwrap_or_default());
        let native_norm = norm_addr(&z_str(&props, "NativePath").unwrap_or_default());
        let model = z_str(&props, "Model").unwrap_or_default();
        out.push(UpowerEntry { serial_norm, native_norm, model, kind, pct });
    }
    out
}

fn scan_bluetooth() -> Vec<Device> {
    let Ok(conn) = Connection::system() else { return Vec::new() };
    let Ok(reply) = conn.call_method(
        Some("org.bluez"),
        "/",
        Some("org.freedesktop.DBus.ObjectManager"),
        "GetManagedObjects",
        &(),
    ) else {
        return Vec::new();
    };
    let Ok(objs) = reply
        .body()
        .deserialize::<HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedValue>>>>()
    else {
        return Vec::new();
    };

    let mut upower_cache: Option<Vec<UpowerEntry>> = None;
    let mut out = Vec::new();
    let mut seen_addrs = HashSet::new();

    for (_path, ifaces) in objs {
        let Some(dev) = ifaces.get("org.bluez.Device1") else { continue };
        if !z_bool(dev, "Connected").unwrap_or(false) || !z_bool(dev, "Paired").unwrap_or(false) {
            continue;
        }
        let raw_addr = z_str(dev, "Address").unwrap_or_default();
        let addr12 = norm_addr(&raw_addr);
        if addr12.len() != 12 || !seen_addrs.insert(addr12.clone()) {
            continue;
        }
        let name = z_str(dev, "Alias")
            .or_else(|| z_str(dev, "Name"))
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Dispositivo Bluetooth".into());
        let icon = z_str(dev, "Icon").unwrap_or_default();
        let class = z_u32(dev, "Class").unwrap_or(0);
        let kind = kind_from_bluez(class, &icon, &name);

        let mut battery = ifaces
            .get("org.bluez.Battery1")
            .and_then(|b| z_u8(b, "Percentage"))
            .map(|p| p.min(100));

        if battery.is_none() {
            let up = upower_cache.get_or_insert_with(|| upower_bt_batteries(&conn));
            battery = up
                .iter()
                .find(|u| u.serial_norm == addr12 || u.native_norm.contains(&addr12))
                .or_else(|| {
                    up.iter()
                        .find(|u| u.kind == kind && !u.model.is_empty() && u.model.eq_ignore_ascii_case(&name))
                })
                .map(|u| u.pct);
        }

        out.push(Device {
            buds: name.to_ascii_lowercase().contains("buds"),
            id: addr12,
            name,
            kind,
            battery,
        });
    }
    out
}

fn scan() -> Vec<Device> {
    let mut list = scan_bluetooth();
    list.extend(crate::dongles::devices().into_iter().map(|f| Device {
        id: f.id,
        name: f.name,
        kind: f.kind,
        battery: f.battery,
        buds: false,
    }));
    list
}
