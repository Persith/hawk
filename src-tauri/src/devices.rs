//! The microphone (Ctrl+Alt+M mutes / unmutes it, the notch shows "mudo") and the Bluetooth devices that are
//! connected (headphones, mice, keyboards) with their battery. In its own thread, like the music reader:
//!   every 1 s  - is the default microphone muted? (also changed elsewhere: Windows, the call app)
//!   every 6 s  - which Bluetooth devices are connected, and their battery
//! Events to the panel:
//!   "mic"          { muted }
//!   "bt-devices"   [ { id, name, kind: "fone" | "mouse" | "teclado" | "celular" | "outro", battery: 0-100 | null, buds } ]
//!   "bt-connected" one device, just connected      "bt-low"  one device, battery reached 20%
//!   "bt-show"      the list (Ctrl+Alt+B)
//! Names / kinds come from WinRT (Windows.Devices.Bluetooth). The battery is what Windows Settings shows: a
//! property ({104EA319-...} 2) on one of the device's nodes in Device Manager (same Bluetooth address).

use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::{GUID, HSTRING, PCWSTR};
use windows::Devices::Bluetooth::{BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_DevNode_PropertyW, CM_Get_Device_ID_ListW, CM_Get_Device_ID_List_SizeW, CM_Locate_DevNodeW,
    CM_GETIDLIST_FILTER_ENUMERATOR, CM_GETIDLIST_FILTER_PRESENT, CM_LOCATE_DEVNODE_NORMAL, CR_SUCCESS,
};
use windows::Win32::Devices::Properties::{DEVPROPKEY, DEVPROPTYPE};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eCapture, eCommunications, eConsole, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};

const LOW: u8 = 20; // warn at 20% ...
const RECHARGED: u8 = 25; // ... once, until it is charged above 25%

#[derive(Serialize, Clone, PartialEq)]
pub struct Device { id: String, name: String, kind: &'static str, battery: Option<u8>, buds: bool }

static TX: Mutex<Option<Sender<&'static str>>> = Mutex::new(None);
static STATE: Mutex<(Option<bool>, Vec<Device>)> = Mutex::new((None, Vec::new()));

/// Ctrl+Alt+M ("mic") and Ctrl+Alt+B ("show")
pub fn command(c: &'static str) {
    if let Some(tx) = TX.lock().unwrap().as_ref() { let _ = tx.send(c); }
}
/// the panel (re)loaded: send it what it shows
pub fn resend() {
    let s = STATE.lock().unwrap();
    if let Some(m) = s.0 { crate::core::emit("mic", serde_json::json!({ "muted": m })); }
    crate::core::emit("bt-devices", s.1.clone());
}

pub fn start() {
    if TX.lock().unwrap().is_some() { return; }
    let (tx, rx) = channel::<&'static str>();
    *TX.lock().unwrap() = Some(tx);
    std::thread::spawn(move || {
        unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
        let mut last_bt: Option<Instant> = None;
        let mut known: Option<HashSet<String>> = None; // None: the first scan (no "connected" for those)
        let mut warned: HashSet<String> = HashSet::new();
        loop {
            let cmd = match rx.recv_timeout(Duration::from_secs(1)) {
                Ok(c) => Some(c),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            if cmd == Some("mic") { toggle_mic(); }
            check_mic();
            let show = cmd == Some("show");
            if show || last_bt.map_or(true, |t| t.elapsed() >= Duration::from_secs(6)) {
                last_bt = Some(Instant::now());
                let list = scan();
                let ids: HashSet<String> = list.iter().map(|d| d.id.clone()).collect();
                if let Some(prev) = &known {
                    for d in list.iter().filter(|d| !prev.contains(&d.id)) { crate::core::emit("bt-connected", d.clone()); }
                }
                for d in &list {
                    match d.battery {
                        Some(b) if b <= LOW && !warned.contains(&d.id) => { warned.insert(d.id.clone()); crate::core::emit("bt-low", d.clone()); }
                        Some(b) if b > RECHARGED => { warned.remove(&d.id); }
                        _ => {}
                    }
                }
                known = Some(ids);
                let changed = { let mut s = STATE.lock().unwrap(); let c = s.1 != list; s.1 = list.clone(); c };
                if changed { crate::core::emit("bt-devices", list.clone()); }
                if show { crate::core::emit("bt-show", list); }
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

// ---------------------------------------------------------------- microphone

/// the default microphone for calls and for everything else (often the same one)
fn mics() -> Vec<IAudioEndpointVolume> {
    let mut out = Vec::new();
    unsafe {
        let Ok(en) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else { return out };
        let mut seen = HashSet::new();
        for role in [eConsole, eCommunications] {
            let Ok(dev) = en.GetDefaultAudioEndpoint(eCapture, role) else { continue };
            let id = dev.GetId().ok().and_then(|p| p.to_string().ok()).unwrap_or_default();
            if !seen.insert(id) { continue; }
            if let Ok(v) = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) { out.push(v); }
        }
    }
    out
}
fn toggle_mic() {
    let m = mics();
    let Some(first) = m.first() else { return };
    let muted = unsafe { first.GetMute().map(|b| b.as_bool()).unwrap_or(false) };
    for v in &m { unsafe { let _ = v.SetMute(!muted, &GUID::zeroed()); } }
}
fn check_mic() {
    let muted = mics().first().and_then(|v| unsafe { v.GetMute().ok() }).map(|b| b.as_bool()).unwrap_or(false);
    let mut s = STATE.lock().unwrap();
    if s.0 != Some(muted) {
        s.0 = Some(muted);
        crate::core::emit("mic", serde_json::json!({ "muted": muted }));
    }
}

// ---------------------------------------------------------------- Bluetooth

fn kind_from_name(name: &str) -> &'static str {
    let n = name.to_lowercase();
    if ["iphone", "galaxy", "poco", "redmi", "pixel", "xiaomi", "moto g", "celular"].iter().any(|k| n.contains(k)) { "celular" }
    else if n.contains("mouse") || n.contains("mx master") || n.contains("trackpad") { "mouse" }
    else if n.contains("keyboard") || n.contains("teclado") || n.contains("keys") || n.contains("kb") { "teclado" }
    else if ["buds", "fone", "head", "airpods", "ear", "audio", "sound", "jbl", "wh-", "wf-", "qc"].iter().any(|k| n.contains(k)) { "fone" }
    else { "outro" }
}

/// the device ids an AQS selector finds
fn connected(selector: windows::core::Result<HSTRING>) -> Vec<String> {
    let Ok(sel) = selector else { return Vec::new() };
    let Ok(list) = DeviceInformation::FindAllAsyncAqsFilter(&sel).and_then(|op| op.get()) else { return Vec::new() };
    list.into_iter().filter_map(|d| d.Id().ok().map(|h| h.to_string())).collect()
}

/// connected devices: (address as 12 hex digits, name, kind); a dual-mode device shows up once
fn connected_devices() -> Vec<(String, String, &'static str)> {
    let mut out: Vec<(String, String, &'static str)> = Vec::new();
    // only the ones paired with this PC (a phone nearby can show up "connected" without being paired)
    let paired: HashSet<String> = connected(BluetoothDevice::GetDeviceSelectorFromPairingState(true)).into_iter()
        .chain(connected(BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)))
        .collect();
    for id in connected(BluetoothDevice::GetDeviceSelectorFromConnectionStatus(BluetoothConnectionStatus::Connected)) {
        if !paired.contains(&id) { continue; }
        let Ok(d) = BluetoothDevice::FromIdAsync(&HSTRING::from(id)).and_then(|op| op.get()) else { continue };
        let name = d.Name().map(|h| h.to_string()).unwrap_or_default();
        let addr = format!("{:012X}", d.BluetoothAddress().unwrap_or(0));
        // class of device: major 2 = phone, 4 = audio / video, 5 = peripheral (bit 0x40 keyboard, 0x80 pointing)
        let raw = d.ClassOfDevice().and_then(|c| c.RawValue()).unwrap_or(0);
        let kind = match (raw >> 8) & 0x1F {
            2 => "celular",
            4 => "fone",
            5 if raw & 0x80 != 0 => "mouse",
            5 if raw & 0x40 != 0 => "teclado",
            _ => kind_from_name(&name),
        };
        out.push((addr, name, kind));
    }
    for id in connected(BluetoothLEDevice::GetDeviceSelectorFromConnectionStatus(BluetoothConnectionStatus::Connected)) {
        if !paired.contains(&id) { continue; }
        let Ok(d) = BluetoothLEDevice::FromIdAsync(&HSTRING::from(id)).and_then(|op| op.get()) else { continue };
        let name = d.Name().map(|h| h.to_string()).unwrap_or_default();
        let addr = format!("{:012X}", d.BluetoothAddress().unwrap_or(0));
        if out.iter().any(|(a, n, _)| *a == addr || (!name.is_empty() && *n == name)) { continue; }
        // appearance: category 1 = phone, 15 = HID (sub 1 keyboard, 2 mouse); 33..=37 audio (earbuds, headsets)
        let raw = d.Appearance().and_then(|a| a.RawValue()).unwrap_or(0);
        let kind = match (raw >> 6, raw & 0x3F) {
            (1, _) => "celular",
            (15, 1) => "teclado",
            (15, 2) => "mouse",
            (33..=37, _) => "fone",
            _ => kind_from_name(&name),
        };
        out.push((addr, name, kind));
    }
    out
}

/// every present Bluetooth node's instance id (classic, LE and LE services)
fn bt_nodes() -> Vec<String> {
    let mut ids = Vec::new();
    for e in ["BTHENUM", "BTHLE", "BTHLEDEVICE"] {
        let filter = HSTRING::from(e);
        let flags = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
        unsafe {
            let mut len = 0u32;
            if CM_Get_Device_ID_List_SizeW(&mut len, PCWSTR(filter.as_ptr()), flags) != CR_SUCCESS || len == 0 { continue; }
            let mut buf = vec![0u16; len as usize];
            if CM_Get_Device_ID_ListW(PCWSTR(filter.as_ptr()), &mut buf, flags) != CR_SUCCESS { continue; }
            ids.extend(String::from_utf16_lossy(&buf).split('\0').filter(|s| !s.is_empty()).map(String::from));
        }
    }
    ids
}

const BATTERY: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x104EA319_6EE2_4701_BD47_8DDBF425BBE5),
    pid: 2,
};
fn battery_of(id: &str) -> Option<u8> {
    unsafe {
        let wide = HSTRING::from(id);
        let mut inst = 0u32;
        if CM_Locate_DevNodeW(&mut inst, PCWSTR(wide.as_ptr()), CM_LOCATE_DEVNODE_NORMAL) != CR_SUCCESS { return None; }
        let mut ty = DEVPROPTYPE(0);
        let mut buf = [0u8; 8];
        let mut size = buf.len() as u32;
        if CM_Get_DevNode_PropertyW(inst, &BATTERY, &mut ty, Some(buf.as_mut_ptr()), &mut size, 0) != CR_SUCCESS || size == 0 { return None; }
        Some(buf[0].min(100))
    }
}

/// devices on a 2.4 GHz dongle (dongles.rs), shown like the Bluetooth ones
fn dongle_devices() -> Vec<Device> {
    crate::dongles::devices().into_iter()
        .map(|f| Device { id: f.id, name: f.name, kind: f.kind, battery: f.battery, buds: false })
        .collect()
}

fn scan() -> Vec<Device> {
    let mut list = scan_bluetooth();
    list.extend(dongle_devices());
    list
}

fn scan_bluetooth() -> Vec<Device> {
    let devices = connected_devices();
    if devices.is_empty() { return Vec::new(); }
    let nodes = bt_nodes();
    let mut battery: HashMap<String, u8> = HashMap::new();
    for n in &nodes {
        let up = n.to_uppercase();
        for (addr, _, _) in &devices {
            if battery.contains_key(addr) || !up.contains(addr.as_str()) { continue; }
            if let Some(b) = battery_of(n) { battery.insert(addr.clone(), b); }
        }
    }
    devices.into_iter().map(|(addr, name, kind)| Device {
        battery: battery.get(&addr).copied(),
        // Samsung Galaxy Buds: the list shows a settings button for them (buds.rs)
        buds: name.to_lowercase().contains("buds"),
        id: addr,
        name: if name.is_empty() { "Dispositivo Bluetooth".into() } else { name },
        kind,
    }).collect()
}
