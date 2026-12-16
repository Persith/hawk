//! Wireless devices on a 2.4 GHz USB dongle (not Bluetooth), with their real battery: Logitech (mice / keyboards
//! on a LIGHTSPEED, Unifying or Bolt receiver, and the G series headsets on their own dongle), the Attack Shark
//! mice and the JBL Quantum 610 headset (below, each in its own section).
//! They show up with the Bluetooth ones (devices.rs: the Ctrl+Alt+B list, "connected", low battery).
//!
//! Logitech's HID++ 2.0, as HaloBattery reads it (github.com/HeyOkay/HaloBattery, MIT; this is our own Rust
//! version of the part Hawk needs). Output / input reports on the dongle's vendor collections:
//!   receiver: usage page 0xFF00, usage 2 ("long", 20-byte reports), devices in slots 1..=6
//!   headset:  usage page 0xFF43, usage 0x0202, slot 0xFF
//!   request:  11 <slot> <feature index> <function << 4 | sw id> <params...>
//!   root feature (index 0) function 0: the index of a feature id; an index of 0 = the device does not have it
//!   errors:   11 <slot> FF <index> ... <code> (HID++ 2.0), 10 <slot> 8F ... (HID++ 1.0: empty slot, device off)
//! Battery, the first feature the device has:
//!   0x1004 unified battery (function 1): percent, _, status (1..=4 = charging)
//!   0x1000 battery status  (function 0): percent, _, status (1..=4 = charging)
//!   0x1001 battery voltage (function 0): millivolts (big endian), flags (bit 7 = charging)
//!   0x1F20 headset ADC     (function 0): millivolts (big endian), flags (bit 0 = headset on, bit 1 = charging)
//! Millivolts -> percent with the usual Li-ion curve (Solaar's). Name and kind: feature 0x0005.
//! Other programs (G HUB) may talk on the same collections: a reply counts only if its slot, feature index
//! and Hawk's software id (0xB) match. A device that stops answering (asleep, out of range) stays listed with
//! its last battery for 5 minutes, so a sleeping mouse does not bounce in and out of the list.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_Device_Interface_ListW, CM_Get_Device_Interface_List_SizeW, CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CR_SUCCESS,
};
use windows::Win32::Devices::HumanInterfaceDevice::{HidD_FreePreparsedData, HidD_GetFeature, HidD_GetHidGuid, HidD_GetPreparsedData, HidP_GetCaps, HIDP_CAPS, PHIDP_PREPARSED_DATA};
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{CreateFileW, ReadFile, WriteFile, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

const VID: &str = "vid_046d";
const SWID: u8 = 0x0B;
const TIMEOUT: Duration = Duration::from_millis(700);
const KEEP_ASLEEP: Duration = Duration::from_secs(300);

/// one device behind a dongle, as the Bluetooth list shows it
#[derive(Clone)]
pub struct Found { pub id: String, pub name: String, pub kind: &'static str, pub battery: Option<u8> }

static SEEN: Mutex<Vec<(Found, Instant)>> = Mutex::new(Vec::new());

/// what devices.rs adds to the Bluetooth list: devices seen in the last 5 minutes
pub fn devices() -> Vec<Found> {
    SEEN.lock().unwrap().iter().filter(|(_, t)| t.elapsed() < KEEP_ASLEEP).map(|(f, _)| f.clone()).collect()
}

fn seen(f: Found) {
    let mut s = SEEN.lock().unwrap();
    match s.iter_mut().find(|(x, _)| x.id == f.id) { Some(x) => *x = (f, Instant::now()), None => s.push((f, Instant::now())) }
}

static GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn start() {
    let gen = GEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    std::thread::spawn(move || attack_shark_watch(gen));
    std::thread::spawn(move || {
        let mut cache: HashMap<String, Info> = HashMap::new();
        while GEN.load(std::sync::atomic::Ordering::SeqCst) == gen {
            let now = scan(&mut cache);
            for f in now.into_iter().chain(jbl_scan()) { seen(f); }
            SEEN.lock().unwrap().retain(|(_, t)| t.elapsed() < KEEP_ASLEEP);
            for _ in 0..30 {
                if GEN.load(std::sync::atomic::Ordering::SeqCst) != gen { return; }
                std::thread::sleep(Duration::from_secs(1));
            }
        }
    });
}

pub fn stop() {
    GEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    SEEN.lock().unwrap().clear();
}

// ---------------------------------------------------------------- Attack Shark (Beken / Xenta dongle, VID 1D57)
// As the MIT projects daeoxide/attackshark-battery-windows, Johanlr/Attack-Shark-Battery-KDE and
// blak0p/attack-shark-linux read it: the dongle's collection with usage page 0x000A (usage 0, 5-byte input
// reports) pushes a frame every ~2 s by itself; nothing is sent to the mouse (opened read-only).
//   03 MM 40 ST NN   MM model / firmware, 40 = battery frame (01 = link blink: ignored), ST 01 on battery,
//                    02 on power not charging, 03 charging; NN the level, 0..100 (on firmwares that send
//                    MM = 0x10 the level is in tenths: 0x0A = 100%)
// The "2.4G 8K HS Receiver" (LXDDZ, 1D57:FA65) sends the same frame (03 08 40 ST NN, 40 or 41 = battery) on
// its collection with usage page 0xFF00, usage 1 (seen by scripts/scan-dongles: 03 08 40 01 64 = 100%, on
// battery, as the Attack Shark app showed).
// On every (re)connect the mouse sends one "100%" frame first: a level counts once it came twice in a row.
// Silence = mouse off or asleep, never 0%: it stays listed with its last level (KEEP_ASLEEP).
const SHARK_VID: &str = "vid_1d57";

fn attack_shark_watch(gen: u64) {
    let reading: std::sync::Arc<Mutex<std::collections::HashSet<String>>> = Default::default();
    while GEN.load(std::sync::atomic::Ordering::SeqCst) == gen {
        for path in collections_of(SHARK_VID) {
            if reading.lock().unwrap().contains(&path) { continue; }
            let Some((dev, page, usage)) = open_read(&path) else { continue };
            let channel = (page == 0x000A && usage == 0) || (page == 0xFF00 && usage == 1);
            if !channel || dev.in_len < 5 { continue; }
            reading.lock().unwrap().insert(path.clone());
            let r = reading.clone();
            std::thread::spawn(move || { attack_shark_read(dev, &path, gen); r.lock().unwrap().remove(&path); });
        }
        for _ in 0..30 {
            if GEN.load(std::sync::atomic::Ordering::SeqCst) != gen { return; }
            std::thread::sleep(Duration::from_secs(1));
        }
    }
}

fn attack_shark_read(dev: Dev, path: &str, gen: u64) {
    let id = format!("as-{}", pid_of(path));
    let mut last: Option<(u8, u8)> = None; // the previous (state, level), to skip the spurious 100% frame
    let mut logged = false;
    while GEN.load(std::sync::atomic::Ordering::SeqCst) == gen {
        let mut r = vec![0u8; dev.in_len.max(5)];
        if !io(&dev, &mut r, false, 10_000) {
            // no frame for 10 s: maybe unplugged; still there -> keep listening
            if !collections_of(SHARK_VID).iter().any(|p| p == path) { return; }
            continue;
        }
        if r[0] != 0x03 || !matches!(r[2], 0x40 | 0x41) { continue; }
        if !logged { crate::core::log_launch(&format!("attack shark: first frame {:02x} {:02x} {:02x} {:02x} {:02x}", r[0], r[1], r[2], r[3], r[4])); logged = true; }
        let level = if r[1] == 0x10 && r[4] <= 10 { r[4].saturating_mul(10) } else { r[4] };
        if level > 100 { continue; }
        let now = (r[3], level);
        let confirmed = last == Some(now);
        last = Some(now);
        if !confirmed { continue; }
        seen(Found { id: id.clone(), name: "Mouse Attack Shark".into(), kind: "mouse", battery: Some(level) });
    }
}

// ---------------------------------------------------------------- JBL Quantum 610 Wireless (dongle 0ECB:205C)
// Found by scripts/scan-dongles (scan-dongles-resultado.txt): the dongle's collection with usage page 0xFF13,
// usage 1 (17-byte feature reports) answers GET FEATURE report 0x49 with 49 PP ..., PP = the battery in percent
// (85, 80, 75 as the JBL app showed; steps of 5). The headset never sends it by itself: it is asked every POLL.
// The reply counts only if its byte 0 is 0x49 (an id the headset lacks gives another report's data). Charging is
// not in this report.
const JBL_VID: &str = "vid_0ecb";

fn jbl_scan() -> Vec<Found> {
    let mut out = Vec::new();
    for path in collections_of(JBL_VID) {
        if pid_of(&path) != "205C" { continue; }
        let Some((dev, page, usage)) = open(&path).or_else(|| open_read(&path)) else { continue };
        if page != 0xFF13 || usage != 1 { continue; }
        let mut buf = [0u8; 17];
        buf[0] = 0x49;
        let ok = unsafe { HidD_GetFeature(dev.h, buf.as_mut_ptr() as *mut _, buf.len() as u32).as_bool() };
        if !ok || buf[0] != 0x49 || buf[1] > 100 { continue; }
        out.push(Found { id: "jbl-205C".into(), name: "Fone JBL Quantum 610".into(), kind: "fone", battery: Some(buf[1]) });
    }
    out
}

// ---------------------------------------------------------------- HID

struct Dev { h: HANDLE, out_len: usize, in_len: usize }
// a file handle may move to the thread that reads it (only that thread uses it from then on)
unsafe impl Send for Dev {}
impl Drop for Dev { fn drop(&mut self) { unsafe { let _ = CloseHandle(self.h); } } }

/// every present HID collection of Logitech
fn collections() -> Vec<String> { collections_of(VID) }

/// a read-only handle (the Attack Shark battery channel is push-only; no write is ever made to it)
fn open_read(path: &str) -> Option<(Dev, u16, u16)> {
    unsafe {
        let h = CreateFileW(&HSTRING::from(path), 0x8000_0000, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, HANDLE::default()).ok()?;
        let mut pp = PHIDP_PREPARSED_DATA::default();
        if !HidD_GetPreparsedData(h, &mut pp).as_bool() { let _ = CloseHandle(h); return None; }
        let mut caps = HIDP_CAPS::default();
        let _ = HidP_GetCaps(pp, &mut caps);
        let _ = HidD_FreePreparsedData(pp);
        Some((Dev { h, out_len: caps.OutputReportByteLength as usize, in_len: caps.InputReportByteLength as usize }, caps.UsagePage, caps.Usage))
    }
}

/// every present HID collection whose path has this vendor id ("vid_xxxx")
fn collections_of(vid: &str) -> Vec<String> {
    unsafe {
        let guid = HidD_GetHidGuid();
        let mut len = 0u32;
        if CM_Get_Device_Interface_List_SizeW(&mut len, &guid, PCWSTR::null(), CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS || len == 0 { return vec![]; }
        let mut buf = vec![0u16; len as usize];
        if CM_Get_Device_Interface_ListW(&guid, PCWSTR::null(), &mut buf, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS { return vec![]; }
        String::from_utf16_lossy(&buf).split('\0').filter(|s| s.to_lowercase().contains(vid)).map(String::from).collect()
    }
}

fn open(path: &str) -> Option<(Dev, u16, u16)> {
    unsafe {
        let h = CreateFileW(&HSTRING::from(path), 0xC000_0000, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, HANDLE::default()).ok()?;
        let mut pp = PHIDP_PREPARSED_DATA::default();
        if !HidD_GetPreparsedData(h, &mut pp).as_bool() { let _ = CloseHandle(h); return None; }
        let mut caps = HIDP_CAPS::default();
        let _ = HidP_GetCaps(pp, &mut caps);
        let _ = HidD_FreePreparsedData(pp);
        Some((Dev { h, out_len: caps.OutputReportByteLength as usize, in_len: caps.InputReportByteLength as usize }, caps.UsagePage, caps.Usage))
    }
}

/// one overlapped read or write, waiting at most `ms`; false = timed out (the request is cancelled)
fn io(dev: &Dev, buf: &mut [u8], write: bool, ms: u32) -> bool {
    unsafe {
        let Ok(ev) = CreateEventW(None, true, false, PCWSTR::null()) else { return false };
        let mut ov = OVERLAPPED { hEvent: ev, ..Default::default() };
        let started = if write { WriteFile(dev.h, Some(&*buf), None, Some(&mut ov)) } else { ReadFile(dev.h, Some(buf), None, Some(&mut ov)) };
        // ERROR_IO_PENDING comes back as an error: the wait below decides
        let _ = started;
        let mut n = 0u32;
        let done = WaitForSingleObject(ev, ms) == WAIT_OBJECT_0 && GetOverlappedResult(dev.h, &ov, &mut n, false).is_ok();
        if !done {
            let _ = CancelIoEx(dev.h, Some(&ov));
            let _ = GetOverlappedResult(dev.h, &ov, &mut n, true); // the buffer must outlive the cancelled I/O
        }
        let _ = CloseHandle(ev);
        done
    }
}

/// HID++ 2.0 request; the reply's parameters (from byte 4), or None (no answer / error)
fn ask(dev: &Dev, slot: u8, index: u8, function: u8, params: &[u8]) -> Option<Vec<u8>> {
    let mut req = vec![0u8; dev.out_len.max(7)];
    req[0] = 0x11; req[1] = slot; req[2] = index; req[3] = (function << 4) | SWID;
    for (i, p) in params.iter().enumerate() { if 4 + i < req.len() { req[4 + i] = *p; } }
    req.truncate(dev.out_len);
    if !io(dev, &mut req, true, 500) { return None; }
    let end = Instant::now() + TIMEOUT;
    while Instant::now() < end {
        let left = end.saturating_duration_since(Instant::now()).as_millis().max(1) as u32;
        let mut r = vec![0u8; dev.in_len.max(8)];
        if !io(dev, &mut r, false, left) { return None; }
        if r[1] != slot { continue; }
        if r[0] == 0x10 && r[2] == 0x8F { return None; } // HID++ 1.0 error: empty slot / device off
        if r[0] != 0x11 { continue; }
        if r[2] == 0xFF && r[3] == index && r[4] & 0x0F == SWID { return None; } // HID++ 2.0 error
        if r[2] == index && r[3] == req[3] { return Some(r[4..].to_vec()); }
    }
    None
}
fn feature(dev: &Dev, slot: u8, id: u16) -> Option<u8> {
    ask(dev, slot, 0, 0, &[(id >> 8) as u8, id as u8]).map(|p| p[0]).filter(|i| *i != 0)
}

// ---------------------------------------------------------------- devices

/// what does not change: which battery feature, its index, the name and kind
#[derive(Clone)]
struct Info { battery: (u16, u8), name: String, kind: &'static str }

/// the Li-ion discharge curve (mV -> %), linear in between
fn percent_from_mv(mv: u16) -> Option<u8> {
    const CURVE: [(u16, u8); 13] = [(4186, 100), (4067, 90), (3989, 80), (3922, 70), (3859, 60), (3811, 50), (3778, 40),
        (3751, 30), (3717, 20), (3671, 10), (3646, 5), (3579, 2), (3500, 0)];
    if !(2500..=5000).contains(&mv) { return None; }
    if mv >= CURVE[0].0 { return Some(100); }
    for w in CURVE.windows(2) {
        let ((hi_v, hi_p), (lo_v, lo_p)) = (w[0], w[1]);
        if mv >= lo_v {
            let f = (mv - lo_v) as f32 / (hi_v - lo_v) as f32;
            return Some((lo_p as f32 + f * (hi_p - lo_p) as f32).round() as u8);
        }
    }
    Some(0)
}

/// None = the device is not there right now (off, asleep, out of range, headset off)
fn battery(dev: &Dev, slot: u8, (id, index): (u16, u8)) -> Option<Option<u8>> {
    match id {
        0x1004 => ask(dev, slot, index, 1, &[]).map(|p| Some(p[0]).filter(|v| (1..=100).contains(v))),
        0x1000 => ask(dev, slot, index, 0, &[]).map(|p| Some(p[0]).filter(|v| (1..=100).contains(v))),
        0x1001 => ask(dev, slot, index, 0, &[]).map(|p| percent_from_mv(u16::from_be_bytes([p[0], p[1]]))),
        0x1F20 => {
            let p = ask(dev, slot, index, 0, &[])?;
            if p[2] & 1 == 0 { return None; } // headset off (the dongle answers alone)
            Some(percent_from_mv(u16::from_be_bytes([p[0], p[1]])))
        }
        _ => Some(None),
    }
}

/// name and kind from feature 0x0005 (device name and type)
fn name_and_kind(dev: &Dev, slot: u8, headset: bool) -> (String, &'static str) {
    let fallback_kind = if headset { "fone" } else { "outro" };
    let Some(ix) = feature(dev, slot, 0x0005) else { return (String::new(), fallback_kind) };
    let mut name = String::new();
    if let Some(len) = ask(dev, slot, ix, 0, &[]).map(|p| p[0] as usize) {
        while name.len() < len.min(48) {
            let Some(p) = ask(dev, slot, ix, 1, &[name.len() as u8]) else { break };
            let chunk: String = p.iter().take_while(|b| **b != 0).map(|b| *b as char).collect();
            if chunk.is_empty() { break; }
            name.push_str(&chunk);
        }
        name.truncate(len);
    }
    // device type: 0 keyboard, 3 mouse, 4 trackpad, 5 trackball, 8 headset
    let kind = match ask(dev, slot, ix, 2, &[]).map(|p| p[0]) {
        Some(0) => "teclado",
        Some(3 | 4 | 5) => "mouse",
        Some(8) => "fone",
        _ => fallback_kind,
    };
    (name.trim().to_string(), kind)
}

fn pid_of(path: &str) -> String {
    let p = path.to_lowercase();
    p.find("pid_").map(|i| p[i + 4..i + 8].to_uppercase()).unwrap_or_default()
}

/// receiver slots that did not answer: not asked again for 5 minutes (each costs a timeout)
static EMPTY: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);

fn scan(cache: &mut HashMap<String, Info>) -> Vec<Found> {
    let mut out = Vec::new();
    for path in collections() {
        let Some((dev, page, usage)) = open(&path) else { continue };
        let receiver = page == 0xFF00 && usage == 2;
        let headset = page == 0xFF43 && usage == 0x0202;
        if !receiver && !headset { continue; }
        let pid = pid_of(&path);
        let slots: Vec<u8> = if headset { vec![0xFF] } else { (1..=6).collect() };
        for slot in slots {
            let id = format!("lg-{pid}-{slot:02X}");
            if !cache.contains_key(&id) {
                let recent = EMPTY.lock().unwrap().get_or_insert_with(HashMap::new).get(&id).map_or(false, |t| t.elapsed() < KEEP_ASLEEP);
                if recent { continue; }
                // ping first (root function 1): an empty slot or a device that is off costs one timeout only
                if ask(&dev, slot, 0, 1, &[0, 0, 0x5A]).is_none() {
                    EMPTY.lock().unwrap().get_or_insert_with(HashMap::new).insert(id.clone(), Instant::now());
                    continue;
                }
            }
            let info = match cache.get(&id) {
                Some(i) => i.clone(),
                None => {
                    let found = [0x1004u16, 0x1000, 0x1001, 0x1F20].iter().find_map(|f| feature(&dev, slot, *f).map(|ix| (*f, ix)));
                    let Some(bat) = found else { continue }; // empty slot, device off, or no battery
                    let (name, kind) = name_and_kind(&dev, slot, headset);
                    let i = Info { battery: bat, name, kind };
                    cache.insert(id.clone(), i.clone());
                    i
                }
            };
            let Some(level) = battery(&dev, slot, info.battery) else { continue };
            let name = if info.name.is_empty() { if headset { "Fone Logitech".into() } else { "Dispositivo Logitech".into() } }
                else if info.name.to_lowercase().starts_with("logitech") || info.name.to_lowercase().starts_with("g") { info.name.clone() }
                else { format!("Logitech {}", info.name) };
            out.push(Found { id, name, kind: info.kind, battery: level });
        }
    }
    out
}
