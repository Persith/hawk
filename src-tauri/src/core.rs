//! Shared by every part of Hawk: the app handle, events to the pages, paths, the settings and the launch log.
//! Hawk keeps its data in %APPDATA%\hawk: settings, contacts and the hook token.

use serde::Serialize;
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use tauri::{AppHandle, Emitter};

pub static APP: OnceLock<AppHandle> = OnceLock::new();
pub fn app() -> &'static AppHandle { APP.get().expect("app handle") }

/// a message to the pages (all windows listen; each one picks the channels it uses)
pub fn emit<S: Serialize + Clone>(event: &str, payload: S) {
    if let Some(a) = APP.get() { let _ = a.emit(event, payload); }
}

pub fn port() -> u16 {
    std::env::var("HAWK_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(47821)
}
/// the notch window, logical px: room for the 744px four-card panel + its glow
pub const WIN_W: f64 = 820.0;
pub const WIN_H: f64 = 360.0;

pub fn data_dir() -> PathBuf {
    #[cfg(windows)]
    let base = std::env::var("APPDATA").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("."));
    #[cfg(target_os = "linux")]
    let base = std::env::var("XDG_CONFIG_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .or_else(dirs::config_dir)
        .unwrap_or_else(|| home().join(".config"));
    let d = base.join("hawk");
    let _ = std::fs::create_dir_all(&d);
    d
}

#[allow(dead_code)]
pub fn local_data_dir(folder: &str) -> PathBuf {
    #[cfg(windows)]
    let base = std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| data_dir());
    #[cfg(target_os = "linux")]
    let base = std::env::var("XDG_DATA_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .or_else(dirs::data_local_dir)
        .unwrap_or_else(|| home().join(".local").join("share"));
    let d = base.join(folder);
    let _ = std::fs::create_dir_all(&d);
    d
}

pub fn user_file(name: &str) -> PathBuf { data_dir().join(name) }

pub fn home() -> PathBuf {
    #[cfg(windows)]
    { std::env::var("USERPROFILE").map(PathBuf::from).unwrap_or_default() }
    #[cfg(target_os = "linux")]
    {
        std::env::var("HOME")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .or_else(dirs::home_dir)
            .unwrap_or_default()
    }
}

/// Today's local date ("YYYY-MM-DD") using the OS clock.
pub fn local_ymd() -> String {
    #[cfg(windows)]
    {
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
    }
    #[cfg(target_os = "linux")]
    unsafe {
        let mut secs: libc::time_t = 0;
        libc::time(&mut secs);
        let mut tm: libc::tm = std::mem::zeroed();
        if !libc::localtime_r(&secs, &mut tm).is_null() {
            return format!("{:04}-{:02}-{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday);
        }
        "1970-01-01".to_string()
    }
}

pub fn platform_info() -> Value {
    #[cfg(windows)]
    { json!({ "os": "windows" }) }
    #[cfg(target_os = "linux")]
    { crate::linux::env::platform_info() }
}

#[cfg_attr(windows, allow(dead_code))]
pub fn open_url(url: &str) {
    let clean = url.trim();
    if !(clean.starts_with("https://") || clean.starts_with("http://"))
        || clean.chars().any(|c| c.is_control() || c == '"')
    {
        return;
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = std::process::Command::new("rundll32.exe")
            .args(["url.dll,FileProtocolHandler", clean])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
    #[cfg(target_os = "linux")]
    {
        let _ = std::process::Command::new("xdg-open").arg(clean).spawn();
    }
}

#[allow(dead_code)]
pub fn reveal_path(raw_path: &str) {
    let p = std::path::Path::new(raw_path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const NO_WINDOW: u32 = 0x0800_0000;
        if p.is_dir() {
            let _ = std::process::Command::new("explorer.exe").arg(p).creation_flags(NO_WINDOW).spawn();
            return;
        }
        let _ = std::process::Command::new("explorer.exe")
            .args(["/select,", raw_path])
            .creation_flags(NO_WINDOW)
            .spawn();
    }
    #[cfg(target_os = "linux")]
    {
        if p.is_dir() {
            let _ = std::process::Command::new("xdg-open").arg(p).spawn();
            return;
        }
        let abs = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        let uri = format!("file://{}", abs.to_string_lossy());
        let ok = crate::linux::show_items_dbus(&uri);
        if !ok {
            let dir = abs.parent().unwrap_or_else(|| std::path::Path::new("."));
            let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
        }
    }
}

/// One line per start in launch.log (last 50), so a start at login that fails can be seen afterwards.
pub fn log_launch(note: &str) {
    let file = user_file("launch.log");
    let prev = std::fs::read_to_string(&file).unwrap_or_default();
    let mut lines: Vec<&str> = prev.lines().filter(|l| !l.is_empty()).collect();
    if lines.len() > 49 { lines.drain(..lines.len() - 49); }
    let stamp = now_iso();
    let mut out = lines.join("\n");
    if !out.is_empty() { out.push('\n'); }
    out.push_str(&format!("{stamp} {note}\n"));
    let _ = std::fs::write(file, out);
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}
fn now_iso() -> String {
    // UTC, 2026-11-12T10:20:30.123Z
    let ms = now_ms();
    let (secs, millis) = (ms / 1000, ms % 1000);
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    let (y, m, d) = civil(days);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{millis:03}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}
fn civil(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { era * 400 + yoe + 1 } else { era * 400 + yoe }, m, d)
}

// ---------- settings: one JSON object, the same keys and file (settings.json) as the first Hawk ----------

pub const BOOL_SETTINGS: &[&str] = &["fullMenu", "followMouse", "gameMode", "clockMode", "glow", "musicAnim", "musicPeek", "colorPicker", "textGrab", "markitdown", "approvals", "replies", "convert", "convertGlobal",
    "whatsapp", "waBackground", "waAiReady", "waSuggest", "waSuggestAll", "antigravity", "agReplies", "chatgpt", "codexApprovals", "linuxUseGnomeExtension"];
/// default 6 quick tabs (T, Y, U, I, O, P) in the bottom bar
pub const DEFAULT_QUICK_TABS: &[&str; 6] = &["claude", "antigravity", "music", "whatsapp", "markitdown", "timer"];

pub fn default_quick_tabs() -> Value {
    Value::Array(DEFAULT_QUICK_TABS.iter().map(|s| Value::String((*s).into())).collect())
}
/// '#rrggbb' or null (the built-in default); glintColor: the reflection dot on the eyes
pub const COLOR_SETTINGS: &[&str] = &["panelColor", "eyeColor", "glintColor", "borderColor", "menuColor", "menuTextColor"];
/// size of the closed notch, px or null
pub const SIZE_LIMITS: &[(&str, i64, i64)] = &[("notchW", 100, 320), ("notchH", 24, 60)];
/// master enable/disable per service (all true by default)
pub const ALL_SERVICES: &[&str] = &[
    "claude", "antigravity", "chatgpt", "whatsapp", "music",
    "ambient", "timer", "water", "notes",
    "shot", "picker", "ocr",
    "convert", "markitdown", "devkit",
    "devices", "phone", "kvm",
];

pub fn default_services() -> Map<String, Value> {
    let mut m = Map::new();
    for id in ALL_SERVICES {
        m.insert((*id).into(), Value::Bool(true));
    }
    m
}

static SETTINGS: OnceLock<Mutex<Map<String, Value>>> = OnceLock::new();
pub fn settings() -> &'static Mutex<Map<String, Value>> {
    SETTINGS.get_or_init(|| {
        let ag = home().join(".gemini").join("antigravity").exists();
        let v = json!({ "fullMenu": false, "followMouse": true, "gameMode": false, "clockMode": false, "musicAnim": true, "musicPeek": true, "colorPicker": true, "textGrab": true, "markitdown": false, "convert": false, "convertGlobal": true, "glow": true, "approvals": true, "replies": true,
            "whatsapp": true, "waBackground": true, "waAi": null, "waAiReady": false, "waSuggest": false, "waSuggestAll": false,
            "antigravity": ag, "agReplies": true, "chatgpt": false, "codexApprovals": true, "panelColor": null, "eyeColor": null, "glintColor": null, "borderColor": null,
            "menuColor": null, "menuTextColor": null,
            "notchW": null, "notchH": null, "eyeTheme": null, "linuxUseGnomeExtension": false, "linuxOnTop": null, "services": Value::Object(default_services()), "quickTabs": default_quick_tabs() });
        Mutex::new(v.as_object().cloned().unwrap_or_default())
    })
}
pub fn flag(key: &str) -> bool { settings().lock().unwrap().get(key).and_then(Value::as_bool).unwrap_or(false) }
pub fn service_on(id: &str) -> bool {
    settings().lock().unwrap()
        .get("services")
        .and_then(Value::as_object)
        .and_then(|m| m.get(id))
        .and_then(Value::as_bool)
        .unwrap_or(true)
}
pub fn settings_snapshot() -> Map<String, Value> { settings().lock().unwrap().clone() }

pub fn is_color(v: &Value) -> bool {
    v.as_str().map_or(false, |s| s.len() == 7 && s.starts_with('#') && s[1..].chars().all(|c| c.is_ascii_hexdigit()))
}
