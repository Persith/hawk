//! WhatsApp window and Hawk's own contact list (whatsapp-contacts.json, the same file as the first Hawk:
//! [{ id, name, phone (digits with country code), used, fav, auto }]); links clicked in messages.

use crate::core::{self, emit};
use crate::wa_assistant;
use serde_json::{json, Value};
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

pub const LABEL: &str = "whatsapp";
#[cfg(windows)]
const NO_WINDOW: u32 = 0x0800_0000;

fn file() -> std::path::PathBuf { core::user_file("whatsapp-contacts.json") }
fn valid_phone(p: &str) -> bool { (10..=15).contains(&p.len()) && p.chars().all(|c| c.is_ascii_digit()) }

pub fn contacts() -> Vec<Value> {
    let Ok(text) = std::fs::read_to_string(file()) else { return vec![] };
    let Ok(Value::Array(list)) = serde_json::from_str::<Value>(&text) else { return vec![] };
    list.into_iter().filter(|c| {
        c.get("id").and_then(Value::as_str).map_or(false, |s| !s.is_empty())
            && c.get("name").and_then(Value::as_str).map_or(false, |s| !s.is_empty())
            && c.get("phone").and_then(Value::as_str).map_or(false, valid_phone)
    }).collect()
}
pub fn store(list: &[Value]) {
    let _ = std::fs::write(file(), serde_json::to_string_pretty(&Value::Array(list.to_vec())).unwrap());
    emit("wa-contacts", list.len());
}

/// "(11) 98765-4321" -> "5511987654321"; starting with + or 00 = has the country code; 10 or 11 digits
/// otherwise is a Brazilian number with DDD and gets 55 in front.
pub fn phone(raw: &str) -> Option<String> {
    let s = raw.trim();
    let international = s.starts_with('+') || s.starts_with("00");
    let mut d: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
    if s.starts_with("00") { d = d[2.min(d.len())..].to_string(); }
    if !international && (d.len() == 10 || d.len() == 11) { d = format!("55{d}"); }
    valid_phone(&d).then_some(d)
}

/// reply: opened by Ctrl+Alt+T while a message waits -> straight into the newest chat, with its suggestion
pub fn open(reply: bool) {
    if let Err(reason) = crate::services::available("whatsapp") {
        emit("hawk-error", reason);
        return;
    }
    let app = core::app();
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.show();
        crate::window::take_focus(&w);
        if reply { emit("wa-reply-newest", ()); }
        return;
    }
    // the page reads ?reply=1 on load; the app's own origin is taken from the panel's address
    let url = crate::window::main_window().and_then(|w| w.url().ok())
        .and_then(|u| u.join(if reply { "../whatsapp/whatsapp.html?reply=1" } else { "../whatsapp/whatsapp.html" }).ok());
    let target = match url { Some(u) => WebviewUrl::External(u), None => WebviewUrl::App("whatsapp/whatsapp.html".into()) };
    let (w, h) = app.primary_monitor().ok().flatten().map(|m| {
        let wa = m.work_area();
        let s = m.scale_factor();
        ((wa.size.width as f64 / s - 40.0).min(820.0), (wa.size.height as f64 / s - 40.0).min(580.0))
    }).unwrap_or((820.0, 580.0));
    let built = WebviewWindowBuilder::new(app, LABEL, target)
        .title("Hawk · WhatsApp")
        .inner_size(w, h)
        .min_inner_size(600.0, 420.0)
        .center()
        .decorations(false)
        // with the shadow on, the window keeps a 7-8 px frame left, right and below for it, which Windows
        // paints white; the page draws its own border
        .shadow(false)
        .always_on_top(true)
        .build();
    match built {
        Ok(win) => {
            crate::window::strip_frame(&win, true);
            crate::window::take_focus(&win);
            win.on_window_event(|e| {
                // suggestions asked for by hand (not for a pending message) only live while the window is open
                if let tauri::WindowEvent::Destroyed = e { wa_assistant::drop_manual_suggestions(); }
            });
            std::thread::spawn(wa_assistant::refresh_bridge);
        }
        Err(e) => core::log_launch(&format!("whatsapp window: {e}")),
    }
}
pub fn close() { if let Some(w) = core::app().get_webview_window(LABEL) { let _ = w.close(); } }

/// favourites first, then the most recently used, then by name
pub fn list_sorted() -> Value {
    let mut list = contacts();
    let num = |c: &Value, k: &str| c.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    let fav = |c: &Value| c.get("fav").and_then(Value::as_bool).unwrap_or(false);
    let name = |c: &Value| c.get("name").and_then(Value::as_str).unwrap_or("").to_lowercase();
    list.sort_by(|a, b| fav(b).cmp(&fav(a))
        .then(num(b, "used").partial_cmp(&num(a, "used")).unwrap_or(std::cmp::Ordering::Equal))
        .then(name(a).cmp(&name(b))));
    Value::Array(list)
}
pub fn set_fav(id: &str, on: bool) -> bool {
    let mut list = contacts();
    let Some(c) = list.iter_mut().find(|c| c.get("id").and_then(Value::as_str) == Some(id)) else { return false };
    c["fav"] = on.into();
    store(&list);
    true
}
/// add (no id) or edit (with id): { ok, error }
pub fn save(c: &Value) -> Value {
    let name: String = c.get("name").and_then(Value::as_str).unwrap_or("").trim().chars().take(60).collect();
    let Some(ph) = phone(c.get("phone").and_then(Value::as_str).unwrap_or("")) else {
        if name.is_empty() { return json!({ "ok": false, "error": "Digite o nome." }); }
        return json!({ "ok": false, "error": "Número inválido. Use DDD + número (ou o código do país)." });
    };
    if name.is_empty() { return json!({ "ok": false, "error": "Digite o nome." }); }
    let id = c.get("id").and_then(Value::as_str).unwrap_or("").to_string();
    let mut list = contacts();
    if list.iter().any(|x| x.get("phone").and_then(Value::as_str) == Some(&ph) && x.get("id").and_then(Value::as_str) != Some(&id)) {
        return json!({ "ok": false, "error": "Esse número já está na lista." });
    }
    let auto = c.get("auto").and_then(Value::as_bool) == Some(true); // automatic reply suggestion for this contact
    if let Some(e) = list.iter_mut().find(|x| !id.is_empty() && x.get("id").and_then(Value::as_str) == Some(&id)) {
        e["name"] = name.into(); e["phone"] = ph.into(); e["auto"] = auto.into();
    } else {
        let mut b = [0u8; 6];
        let _ = getrandom::getrandom(&mut b);
        let new_id: String = b.iter().map(|x| format!("{x:02x}")).collect();
        list.push(json!({ "id": new_id, "name": name, "phone": ph, "used": 0, "auto": auto }));
    }
    store(&list);
    json!({ "ok": true })
}
pub fn delete(id: &str) -> bool {
    let list = contacts();
    let next: Vec<Value> = list.iter().filter(|x| x.get("id").and_then(Value::as_str) != Some(id)).cloned().collect();
    if next.len() == list.len() { return false; }
    store(&next);
    true
}

/// opens a URL or protocol link with the OS default browser / app
pub fn shell_open(url: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("rundll32.exe")
            .args(["url.dll,FileProtocolHandler", url])
            .creation_flags(NO_WINDOW)
            .spawn();
    }
    #[cfg(target_os = "linux")]
    {
        crate::core::open_url(url);
    }
}
/// a link clicked in a message: Google Chrome when installed on Windows, else default browser. Only http(s).
pub fn open_link(raw: &str) {
    if raw.len() > 4000 { return; }
    let url = if raw.starts_with("http://") || raw.starts_with("https://") { raw.to_string() } else { format!("https://{raw}") };
    let Ok(u) = tauri::Url::parse(&url) else { return };
    if u.scheme() != "http" && u.scheme() != "https" { return; }
    #[cfg(windows)]
    {
        let chrome = ["PROGRAMFILES", "PROGRAMFILES(X86)", "LOCALAPPDATA"].iter()
            .filter_map(|k| std::env::var(k).ok())
            .map(|d| std::path::Path::new(&d).join("Google").join("Chrome").join("Application").join("chrome.exe"))
            .find(|p| p.exists());
        match chrome {
            Some(c) => { if std::process::Command::new(c).arg(u.as_str()).spawn().is_err() { shell_open(u.as_str()); } }
            None => shell_open(u.as_str()),
        }
    }
    #[cfg(target_os = "linux")]
    {
        shell_open(u.as_str());
    }
}
