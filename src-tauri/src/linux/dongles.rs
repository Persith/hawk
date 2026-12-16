//! Wireless 2.4 GHz USB dongles on Linux (`hid-logitech-hidpp` sysfs/UPower first, then `hidapi` hidraw).
//! Preserves the exact public API and HID++ / Attack Shark / JBL protocols of Windows `dongles.rs`.

use hidapi::HidApi;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use zbus::blocking::Connection;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value as ZValue};

const LOGITECH_VID: u16 = 0x046D;
const SHARK_VID: u16 = 0x1D57;
const JBL_VID: u16 = 0x0ECB;
const JBL_PID: u16 = 0x205C;

const SWID: u8 = 0x0B;
const TIMEOUT: Duration = Duration::from_millis(700);
const KEEP_ASLEEP: Duration = Duration::from_secs(300);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub id: String,
    pub name: String,
    pub kind: &'static str,
    pub battery: Option<u8>,
}

static SEEN: Mutex<Vec<(Found, Instant)>> = Mutex::new(Vec::new());
static GEN: AtomicU64 = AtomicU64::new(0);
static UDEV_DENIED: AtomicBool = AtomicBool::new(false);

pub fn devices() -> Vec<Found> {
    SEEN.lock()
        .unwrap()
        .iter()
        .filter(|(_, t)| t.elapsed() < KEEP_ASLEEP)
        .map(|(f, _)| f.clone())
        .collect()
}

/// True when supported USB dongles are attached without udev hidraw permissions and no `70-hawk.rules` exists.
pub fn needs_udev_permission() -> bool {
    let rules_present = Path::new("/etc/udev/rules.d/70-hawk.rules").exists()
        || Path::new("/usr/lib/udev/rules.d/70-hawk.rules").exists();
    !rules_present && UDEV_DENIED.load(Ordering::Relaxed)
}

fn seen(f: Found) {
    let mut s = SEEN.lock().unwrap();
    match s.iter_mut().find(|(x, _)| x.id == f.id) {
        Some(x) => *x = (f, Instant::now()),
        None => s.push((f, Instant::now())),
    }
}

pub fn start() {
    let gen = GEN.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || attack_shark_watch(gen));
    std::thread::spawn(move || {
        let mut cache: HashMap<String, Info> = HashMap::new();
        while GEN.load(Ordering::SeqCst) == gen {
            UDEV_DENIED.store(false, Ordering::Relaxed);
            let mut found = read_hidpp_sysfs_in(Path::new("/sys/class/power_supply"));
            let sys_models: HashSet<String> = found.iter().map(|f| f.name.to_ascii_lowercase()).collect();
            for u in read_upower_hid_batteries() {
                if !sys_models.contains(&u.name.to_ascii_lowercase()) && !found.iter().any(|x| x.id == u.id) {
                    found.push(u);
                }
            }
            for f in logitech_hidraw_scan(&mut cache, &found) {
                found.push(f);
            }
            for f in jbl_scan() {
                found.push(f);
            }
            for f in found {
                seen(f);
            }
            SEEN.lock().unwrap().retain(|(_, t)| t.elapsed() < KEEP_ASLEEP);
            for _ in 0..30 {
                if GEN.load(Ordering::SeqCst) != gen {
                    return;
                }
                std::thread::sleep(Duration::from_secs(1));
            }
        }
    });
}

pub fn stop() {
    GEN.fetch_add(1, Ordering::SeqCst);
    SEEN.lock().unwrap().clear();
}

// ---------------------------------------------------------------- Tier 1: Kernel sysfs (`hid-logitech-hidpp`)

fn infer_kind(name: &str, scope_or_hint: &str) -> &'static str {
    let low = format!("{name} {scope_or_hint}").to_ascii_lowercase();
    if low.contains("headset") || low.contains("fone") || low.contains("quantum") || low.contains("g733") || low.contains("g pro x") {
        "fone"
    } else if low.contains("keyboard") || low.contains("teclado") || low.contains("mx keys") || low.contains("k380") || low.contains("k860") || low.contains("craft") {
        "teclado"
    } else if low.contains("mouse") || low.contains("mx master") || low.contains("mx vertical") || low.contains("mx anywhere") || low.contains("superlight") || low.contains("g305") || low.contains("g502") || low.contains("trackball") || low.contains("ergo") {
        "mouse"
    } else {
        "outro"
    }
}

fn read_trimmed(p: &Path) -> Option<String> {
    std::fs::read_to_string(p).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn capacity_from_level(lvl: &str) -> Option<u8> {
    match lvl.to_ascii_lowercase().as_str() {
        "full" => Some(100),
        "high" => Some(80),
        "normal" => Some(55),
        "low" => Some(20),
        "critical" => Some(5),
        _ => None,
    }
}

/// Reads Logitech HID++ batteries exposed by the kernel driver under `/sys/class/power_supply/hidpp_battery_*`.
pub fn read_hidpp_sysfs_in(root: &Path) -> Vec<Found> {
    let Ok(entries) = std::fs::read_dir(root) else { return Vec::new() };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let dir_name = entry.file_name().to_string_lossy().to_string();
        if !dir_name.starts_with("hidpp_battery_") {
            continue;
        }
        let p = entry.path();
        if let Some(present) = read_trimmed(&p.join("present")) {
            if present == "0" {
                continue;
            }
        }
        let status = read_trimmed(&p.join("status")).unwrap_or_default();
        if status.eq_ignore_ascii_case("not present") {
            continue;
        }
        let online = read_trimmed(&p.join("online"));
        if online.as_deref() == Some("0") && read_trimmed(&p.join("present")).is_none() {
            continue;
        }
        let battery = read_trimmed(&p.join("capacity"))
            .and_then(|v| v.parse::<u8>().ok())
            .map(|c| c.min(100))
            .or_else(|| read_trimmed(&p.join("capacity_level")).and_then(|l| capacity_from_level(&l)));
        let Some(pct) = battery else { continue };
        let model = read_trimmed(&p.join("model_name")).unwrap_or_else(|| "Dispositivo Logitech".into());
        let name = if model.to_ascii_lowercase().starts_with("logitech") {
            model
        } else {
            format!("Logitech {model}")
        };
        let serial = read_trimmed(&p.join("serial_number")).unwrap_or_else(|| dir_name.clone());
        let id = format!("lg-sys-{}", serial.replace([':', ' ', '/'], ""));
        let kind = infer_kind(&name, "");
        out.push(Found { id, name, kind, battery: Some(pct) });
    }
    out
}

// ---------------------------------------------------------------- Tier 2: UPower HID fallback

fn read_upower_hid_batteries() -> Vec<Found> {
    let Ok(conn) = Connection::system() else { return Vec::new() };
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
        let Ok(props_msg) = conn.call_method(
            Some("org.freedesktop.UPower"),
            path.as_str(),
            Some("org.freedesktop.DBus.Properties"),
            "GetAll",
            &("org.freedesktop.UPower.Device",),
        ) else {
            continue;
        };
        let Ok(props) = props_msg.body().deserialize::<HashMap<String, OwnedValue>>() else { continue };
        let present = props.get("IsPresent").and_then(|v| match &**v { ZValue::Bool(b) => Some(*b), _ => None }).unwrap_or(false);
        if !present {
            continue;
        }
        let native = props.get("NativePath").and_then(|v| match &**v { ZValue::Str(s) => Some(s.as_str()), _ => None }).unwrap_or("");
        if !native.contains("hidpp") && !native.contains("hidraw") {
            continue;
        }
        let typ = props.get("Type").and_then(|v| match &**v { ZValue::U32(n) => Some(*n), _ => None }).unwrap_or(0);
        let kind = match typ {
            5 => "mouse",
            6 => "teclado",
            17 | 19 => "fone",
            _ => continue,
        };
        let pct = props.get("Percentage").and_then(|v| match &**v { ZValue::F64(f) => Some(*f), _ => None });
        let Some(p) = pct.filter(|f| *f > 0.0 && *f <= 100.0).map(|f| f.round() as u8) else { continue };
        let model = props.get("Model").and_then(|v| match &**v { ZValue::Str(s) => Some(s.as_str()), _ => None }).unwrap_or("Periférico sem fio");
        let serial = props.get("Serial").and_then(|v| match &**v { ZValue::Str(s) => Some(s.as_str()), _ => None }).unwrap_or(native);
        let id = format!("up-{}", serial.replace([':', '/', ' '], ""));
        out.push(Found { id, name: model.to_string(), kind, battery: Some(p) });
    }
    out
}

// ---------------------------------------------------------------- Tier 3: hidraw (`hidapi`) for remaining dongles

fn open_hid_checked(api: &HidApi, path: &std::ffi::CStr) -> Option<hidapi::HidDevice> {
    match api.open_path(path) {
        Ok(d) => Some(d),
        Err(e) => {
            let msg = e.to_string().to_ascii_lowercase();
            if msg.contains("permission") || msg.contains("denied") || msg.contains("eacces") {
                UDEV_DENIED.store(true, Ordering::Relaxed);
            }
            None
        }
    }
}

#[derive(Clone)]
struct Info {
    battery: (u16, u8),
    name: String,
    kind: &'static str,
}

fn percent_from_mv(mv: u16) -> Option<u8> {
    const CURVE: [(u16, u8); 13] = [
        (4186, 100), (4067, 90), (3989, 80), (3922, 70), (3859, 60), (3811, 50),
        (3778, 40), (3751, 30), (3717, 20), (3671, 10), (3646, 5), (3579, 2), (3500, 0),
    ];
    if !(2500..=5000).contains(&mv) {
        return None;
    }
    if mv >= CURVE[0].0 {
        return Some(100);
    }
    for w in CURVE.windows(2) {
        let ((hi_v, hi_p), (lo_v, lo_p)) = (w[0], w[1]);
        if mv >= lo_v {
            let f = (mv - lo_v) as f32 / (hi_v - lo_v) as f32;
            return Some((lo_p as f32 + f * (hi_p - lo_p) as f32).round() as u8);
        }
    }
    Some(0)
}

fn ask(dev: &hidapi::HidDevice, slot: u8, index: u8, function: u8, params: &[u8]) -> Option<Vec<u8>> {
    let mut req = [0u8; 20];
    req[0] = 0x11;
    req[1] = slot;
    req[2] = index;
    req[3] = (function << 4) | SWID;
    for (i, p) in params.iter().enumerate() {
        if 4 + i < req.len() {
            req[4 + i] = *p;
        }
    }
    if dev.write(&req).ok()? == 0 {
        return None;
    }
    let end = Instant::now() + TIMEOUT;
    while Instant::now() < end {
        let left = end.saturating_duration_since(Instant::now()).as_millis().clamp(1, 700) as i32;
        let mut r = [0u8; 64];
        let n = dev.read_timeout(&mut r, left).ok()?;
        if n < 5 {
            return None;
        }
        if r[1] != slot {
            continue;
        }
        if r[0] == 0x10 && r[2] == 0x8F {
            return None;
        }
        if r[0] != 0x11 {
            continue;
        }
        if r[2] == 0xFF && r[3] == index && r[4] & 0x0F == SWID {
            return None;
        }
        if r[2] == index && r[3] == req[3] {
            return Some(r[4..n].to_vec());
        }
    }
    None
}

fn feature(dev: &hidapi::HidDevice, slot: u8, id: u16) -> Option<u8> {
    ask(dev, slot, 0, 0, &[(id >> 8) as u8, id as u8])
        .and_then(|p| p.first().copied())
        .filter(|i| *i != 0)
}

fn battery_hidpp(dev: &hidapi::HidDevice, slot: u8, (id, index): (u16, u8)) -> Option<Option<u8>> {
    match id {
        0x1004 => ask(dev, slot, index, 1, &[]).map(|p| p.first().copied().filter(|v| (1..=100).contains(v))),
        0x1000 => ask(dev, slot, index, 0, &[]).map(|p| p.first().copied().filter(|v| (1..=100).contains(v))),
        0x1001 => ask(dev, slot, index, 0, &[]).map(|p| {
            if p.len() >= 2 { percent_from_mv(u16::from_be_bytes([p[0], p[1]])) } else { None }
        }),
        0x1F20 => {
            let p = ask(dev, slot, index, 0, &[])?;
            if p.len() < 3 || p[2] & 1 == 0 {
                return None;
            }
            Some(percent_from_mv(u16::from_be_bytes([p[0], p[1]])))
        }
        _ => Some(None),
    }
}

fn name_and_kind_hidpp(dev: &hidapi::HidDevice, slot: u8, headset: bool) -> (String, &'static str) {
    let fallback_kind = if headset { "fone" } else { "outro" };
    let Some(ix) = feature(dev, slot, 0x0005) else { return (String::new(), fallback_kind) };
    let mut name = String::new();
    if let Some(len) = ask(dev, slot, ix, 0, &[]).and_then(|p| p.first().copied()).map(|v| v as usize) {
        while name.len() < len.min(48) {
            let Some(p) = ask(dev, slot, ix, 1, &[name.len() as u8]) else { break };
            let chunk: String = p.iter().take_while(|b| **b != 0).map(|b| *b as char).collect();
            if chunk.is_empty() {
                break;
            }
            name.push_str(&chunk);
        }
        name.truncate(len);
    }
    let kind = match ask(dev, slot, ix, 2, &[]).and_then(|p| p.first().copied()) {
        Some(0) => "teclado",
        Some(3 | 4 | 5) => "mouse",
        Some(8) => "fone",
        _ => fallback_kind,
    };
    (name.trim().to_string(), kind)
}

static EMPTY: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);

fn logitech_hidraw_scan(cache: &mut HashMap<String, Info>, already: &[Found]) -> Vec<Found> {
    let Ok(api) = HidApi::new() else { return Vec::new() };
    let already_names: HashSet<String> = already.iter().map(|f| f.name.to_ascii_lowercase()).collect();
    let mut out = Vec::new();
    for info in api.device_list() {
        if info.vendor_id() != LOGITECH_VID {
            continue;
        }
        let receiver = info.usage_page() == 0xFF00 && info.usage() == 2;
        let headset = info.usage_page() == 0xFF43 && info.usage() == 0x0202;
        if !receiver && !headset {
            continue;
        }
        // Skip receivers if all devices for this interface are already covered via kernel sysfs (unless probing headset)
        if !headset && already.iter().any(|f| f.id.starts_with("lg-sys-")) && info.product_string().map_or(false, |s| already_names.iter().any(|n| n.contains(&s.to_ascii_lowercase()))) {
            continue;
        }
        let Some(dev) = open_hid_checked(&api, info.path()) else { continue };
        let pid = format!("{:04X}", info.product_id());
        let slots: Vec<u8> = if headset { vec![0xFF] } else { (1..=6).collect() };
        for slot in slots {
            let id = format!("lg-{pid}-{slot:02X}");
            if !cache.contains_key(&id) {
                let recent = EMPTY
                    .lock()
                    .unwrap()
                    .get_or_insert_with(HashMap::new)
                    .get(&id)
                    .map_or(false, |t| t.elapsed() < KEEP_ASLEEP);
                if recent {
                    continue;
                }
                if ask(&dev, slot, 0, 1, &[0, 0, 0x5A]).is_none() {
                    EMPTY
                        .lock()
                        .unwrap()
                        .get_or_insert_with(HashMap::new)
                        .insert(id, Instant::now());
                    continue;
                }
            }
            let dev_info = match cache.get(&id) {
                Some(i) => i.clone(),
                None => {
                    let found = [0x1004u16, 0x1000, 0x1001, 0x1F20]
                        .iter()
                        .find_map(|f| feature(&dev, slot, *f).map(|ix| (*f, ix)));
                    let Some(bat) = found else { continue };
                    let (name, kind) = name_and_kind_hidpp(&dev, slot, headset);
                    let i = Info { battery: bat, name, kind };
                    cache.insert(id.clone(), i.clone());
                    i
                }
            };
            let Some(level) = battery_hidpp(&dev, slot, dev_info.battery) else { continue };
            let name = if dev_info.name.is_empty() {
                if headset { "Fone Logitech".into() } else { "Dispositivo Logitech".into() }
            } else if dev_info.name.to_ascii_lowercase().starts_with("logitech") || dev_info.name.to_ascii_lowercase().starts_with('g') {
                dev_info.name.clone()
            } else {
                format!("Logitech {}", dev_info.name)
            };
            if already_names.contains(&name.to_ascii_lowercase()) {
                continue;
            }
            out.push(Found { id, name, kind: dev_info.kind, battery: level });
        }
    }
    out
}

fn attack_shark_watch(gen: u64) {
    let reading: std::sync::Arc<Mutex<HashSet<String>>> = Default::default();
    while GEN.load(Ordering::SeqCst) == gen {
        if let Ok(api) = HidApi::new() {
            for info in api.device_list() {
                if info.vendor_id() != SHARK_VID {
                    continue;
                }
                let channel = (info.usage_page() == 0x000A && info.usage() == 0)
                    || (info.usage_page() == 0xFF00 && info.usage() == 1);
                if !channel {
                    continue;
                }
                let key = info.path().to_string_lossy().into_owned();
                if reading.lock().unwrap().contains(&key) {
                    continue;
                }
                let Some(dev) = open_hid_checked(&api, info.path()) else { continue };
                let pid = format!("{:04X}", info.product_id());
                reading.lock().unwrap().insert(key.clone());
                let r = reading.clone();
                std::thread::spawn(move || {
                    let id = format!("as-{pid}");
                    let mut last: Option<(u8, u8)> = None;
                    let mut logged = false;
                    while GEN.load(Ordering::SeqCst) == gen {
                        let mut buf = [0u8; 64];
                        let Ok(n) = dev.read_timeout(&mut buf, 5_000) else { break };
                        if n == 0 {
                            continue;
                        }
                        if n < 5 || buf[0] != 0x03 || !matches!(buf[2], 0x40 | 0x41) {
                            continue;
                        }
                        if !logged {
                            crate::core::log_launch(&format!(
                                "attack shark: first frame {:02x} {:02x} {:02x} {:02x} {:02x}",
                                buf[0], buf[1], buf[2], buf[3], buf[4]
                            ));
                            logged = true;
                        }
                        let level = if buf[1] == 0x10 && buf[4] <= 10 { buf[4].saturating_mul(10) } else { buf[4] };
                        if level > 100 {
                            continue;
                        }
                        let now = (buf[3], level);
                        let confirmed = last == Some(now);
                        last = Some(now);
                        if !confirmed {
                            continue;
                        }
                        seen(Found { id: id.clone(), name: "Mouse Attack Shark".into(), kind: "mouse", battery: Some(level) });
                    }
                    r.lock().unwrap().remove(&key);
                });
            }
        }
        for _ in 0..30 {
            if GEN.load(Ordering::SeqCst) != gen {
                return;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    }
}

fn jbl_scan() -> Vec<Found> {
    let Ok(api) = HidApi::new() else { return Vec::new() };
    let mut out = Vec::new();
    for info in api.device_list() {
        if info.vendor_id() != JBL_VID || info.product_id() != JBL_PID {
            continue;
        }
        if info.usage_page() != 0xFF13 || info.usage() != 1 {
            continue;
        }
        let Some(dev) = open_hid_checked(&api, info.path()) else { continue };
        let mut buf = [0u8; 17];
        buf[0] = 0x49;
        let Ok(n) = dev.get_feature_report(&mut buf) else { continue };
        if n < 2 || buf[0] != 0x49 || buf[1] > 100 {
            continue;
        }
        out.push(Found {
            id: "jbl-205C".into(),
            name: "Fone JBL Quantum 610".into(),
            kind: "fone",
            battery: Some(buf[1]),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_hidpp_batteries_from_mock_sysfs_tree() {
        let root = std::env::temp_dir().join(format!("hawk-sysfs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);

        let mouse = root.join("hidpp_battery_0");
        let kbd = root.join("hidpp_battery_1");
        let asleep = root.join("hidpp_battery_2");
        let other = root.join("AC");
        for d in [&mouse, &kbd, &asleep, &other] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(mouse.join("present"), "1\n").unwrap();
        std::fs::write(mouse.join("status"), "Discharging\n").unwrap();
        std::fs::write(mouse.join("capacity"), "74\n").unwrap();
        std::fs::write(mouse.join("model_name"), "MX Master 3S\n").unwrap();
        std::fs::write(mouse.join("serial_number"), "ab:cd:ef:01\n").unwrap();

        std::fs::write(kbd.join("present"), "1\n").unwrap();
        std::fs::write(kbd.join("status"), "Discharging\n").unwrap();
        std::fs::write(kbd.join("capacity_level"), "High\n").unwrap();
        std::fs::write(kbd.join("model_name"), "Logitech MX Keys\n").unwrap();

        std::fs::write(asleep.join("present"), "0\n").unwrap();
        std::fs::write(asleep.join("capacity"), "90\n").unwrap();
        std::fs::write(asleep.join("model_name"), "Sleeping Mouse\n").unwrap();

        std::fs::write(other.join("online"), "1\n").unwrap();

        let list = read_hidpp_sysfs_in(&root);
        assert_eq!(list.len(), 2);
        let m = list.iter().find(|f| f.name == "Logitech MX Master 3S").unwrap();
        assert_eq!(m.kind, "mouse");
        assert_eq!(m.battery, Some(74));
        assert_eq!(m.id, "lg-sys-abcdef01");

        let k = list.iter().find(|f| f.name == "Logitech MX Keys").unwrap();
        assert_eq!(k.kind, "teclado");
        assert_eq!(k.battery, Some(80));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn voltage_curve_bounds() {
        assert_eq!(percent_from_mv(4200), Some(100));
        assert_eq!(percent_from_mv(3500), Some(0));
        assert!(percent_from_mv(2000).is_none());
    }
}
