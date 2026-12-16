//! Ajustes: the settings saved in settings.json (switches, colours, notch size) and applying a change.

use crate::core::{self, emit, is_color, settings, BOOL_SETTINGS, COLOR_SETTINGS, SIZE_LIMITS};
use crate::{autostart, claude, feeds, tray, wa_assistant, wa_inbox};
use serde_json::Value;

pub fn load() {
    let Ok(text) = std::fs::read_to_string(core::user_file("settings.json")) else { return };
    let Ok(Value::Object(saved)) = serde_json::from_str::<Value>(&text) else { return };
    let mut s = settings().lock().unwrap();
    for k in BOOL_SETTINGS { if let Some(Value::Bool(b)) = saved.get(*k) { s.insert(k.to_string(), Value::Bool(*b)); } }
    for k in COLOR_SETTINGS {
        if let Some(v) = saved.get(*k) { if is_color(v) { s.insert(k.to_string(), Value::String(v.as_str().unwrap().to_lowercase())); } }
    }
    for (k, lo, hi) in SIZE_LIMITS {
        if let Some(n) = saved.get(*k).and_then(Value::as_i64) { if n >= *lo && n <= *hi { s.insert(k.to_string(), n.into()); } }
    }
    // the eyes' style (Ajustes → Aparência; ui/renderer/eyes/<id>): null = the default
    if let Some(v) = saved.get("eyeTheme") { if is_eye_theme(v) { s.insert("eyeTheme".into(), v.clone()); } }
    // the AI that writes the WhatsApp suggestions (wa_suggest.rs)
    if let Some(Value::String(v)) = saved.get("waAi") { if WA_AIS.contains(&v.as_str()) { s.insert("waAi".into(), Value::String(v.clone())); } }
    // where the Conversor MarkItDown saves the .md files (markitdown.rs)
    if let Some(Value::String(f)) = saved.get("mdFolder") { if f.len() < 1024 { s.insert("mdFolder".into(), Value::String(f.clone())); } }
    // where the Conversão de arquivos saves its results (conv.rs)
    if let Some(Value::String(f)) = saved.get("convFolder") { if f.len() < 1024 { s.insert("convFolder".into(), Value::String(f.clone())); } }
    // the global shortcuts changed on the Atalhos screen (shortcuts.rs): { action: accelerator }
    if let Some(Value::Object(m)) = saved.get("shortcuts") {
        let ok: serde_json::Map<String, Value> = m.iter()
            .filter(|(k, v)| crate::shortcuts::ACTIONS.iter().any(|(a, _)| a == k) && v.as_str().map_or(false, |s| s.len() < 64))
            .map(|(k, v)| (k.clone(), v.clone())).collect();
        s.insert("shortcuts".into(), Value::Object(ok));
    }
    // master enable/disable per service (services.rs): { id: bool }, defaulting missing keys to true
    let mut sv = core::default_services();
    if let Some(Value::Object(m)) = saved.get("services") {
        for id in core::ALL_SERVICES {
            if let Some(Value::Bool(b)) = m.get(*id) {
                sv.insert((*id).to_string(), Value::Bool(*b));
            }
        }
    }
    s.insert("services".into(), Value::Object(sv));
    if let Some(qt) = saved.get("quickTabs").and_then(valid_quick_tabs) {
        s.insert("quickTabs".into(), qt);
    }
}

fn valid_quick_tabs(v: &Value) -> Option<Value> {
    let arr = v.as_array()?;
    if arr.len() != 6 { return None; }
    let mut seen = Vec::with_capacity(6);
    let mut out = Vec::with_capacity(6);
    for item in arr {
        let id = item.as_str().unwrap_or("").trim();
        if !id.is_empty() {
            if !core::ALL_SERVICES.contains(&id) || seen.contains(&id) {
                return None;
            }
            seen.push(id);
        }
        out.push(Value::String(id.to_string()));
    }
    Some(Value::Array(out))
}

pub fn set_quick_tabs(value: &Value) -> Value {
    let qt = valid_quick_tabs(value).unwrap_or_else(core::default_quick_tabs);
    settings().lock().unwrap().insert("quickTabs".into(), qt.clone());
    save();
    qt
}

/// claude = whether Hawk's hooks are in ~/.claude/settings.json; autostart = Start with Windows (both read live)
pub fn send() {
    tray::update_menu(); // keeps the tray checkboxes in sync with the Ajustes screen
    let mut s = core::settings_snapshot();
    s.insert("claude".into(), claude::is_connected().into());
    s.insert("codex".into(), crate::codex::is_connected().into());
    s.insert("autostart".into(), autostart::is_on().into());
    emit("settings", Value::Object(s));
}

pub fn save() {
    let s = core::settings_snapshot();
    let _ = std::fs::write(core::user_file("settings.json"), Value::Object(s).to_string());
    send();
}

pub fn set_size(key: &str, value: &Value) {
    // Modo Relógio uses a fixed compact notch without overwriting saved notchW / notchH
    if core::flag("clockMode") { send(); return; }
    let Some((_, lo, hi)) = SIZE_LIMITS.iter().find(|(k, _, _)| *k == key) else { return };
    let ok = value.is_null() || value.as_i64().map_or(false, |n| n >= *lo && n <= *hi);
    if !ok { return; }
    settings().lock().unwrap().insert(key.into(), value.clone());
    save();
}

pub fn set_wa_ai_ready(ready: bool) {
    settings().lock().unwrap().insert("waAiReady".into(), Value::Bool(ready));
    if !ready { wa_assistant::drop_auto_suggestions(); }
    save();
}

/// Ajustes → WhatsApp → "IA das sugestões": which program writes them (wa_suggest.rs)
pub const WA_AIS: &[&str] = &["claude", "codex", "gemini"];
pub fn wa_ai() -> String {
    settings().lock().unwrap().get("waAi").and_then(Value::as_str)
        .filter(|v| WA_AIS.contains(v)).unwrap_or("claude").to_string()
}
/// another AI: it has to pass "Testar conexão" again before the suggestions run
pub fn set_wa_ai(id: &str) {
    if !WA_AIS.contains(&id) || wa_ai() == id { send(); return; }
    {
        let mut s = settings().lock().unwrap();
        s.insert("waAi".into(), Value::String(id.to_string()));
        s.insert("waAiReady".into(), Value::Bool(false));
    }
    wa_assistant::drop_auto_suggestions();
    save();
}

/// an eye style's id: the folder's name in ui/renderer/eyes (short, lowercase letters only)
fn is_eye_theme(v: &Value) -> bool {
    v.as_str().map_or(false, |s| !s.is_empty() && s.len() <= 24 && s.bytes().all(|b| b.is_ascii_lowercase()))
}
/// Ajustes → Aparência → "Alterar estilo dos olhos do Hawk": null or "padrao" = the default eyes
pub fn set_eye_theme(value: &Value) {
    let valid = is_eye_theme(value) && value.as_str() != Some("padrao");
    let v = if valid { value.clone() } else { Value::Null };
    settings().lock().unwrap().insert("eyeTheme".into(), v);
    save();
}

pub fn set_color(key: &str, value: &Value) {
    if !COLOR_SETTINGS.contains(&key) || !(value.is_null() || is_color(value)) { return; }
    let v = value.as_str().map(|s| Value::String(s.to_lowercase())).unwrap_or(Value::Null);
    settings().lock().unwrap().insert(key.into(), v);
    save();
}

/// Ajustes screen in the panel and the tray menu
pub fn set_setting(key: &str, on: bool) {
    if key == "claude" {
        if crate::services::is_on("claude") { claude::set_connected(on); }
        send();
        return;
    }
    if key == "codex" {
        if crate::services::is_on("chatgpt") { crate::codex::set_connected(on); }
        send();
        return;
    }
    if key == "autostart" { autostart::set(on); return; }
    if !BOOL_SETTINGS.contains(&key) { return; }
    if (key == "waSuggest" || key == "waSuggestAll") && on && !core::flag("waAiReady") {
        send();
        return;
    }
    settings().lock().unwrap().insert(key.into(), on.into());
    save();
    match key {
        "followMouse" => feeds::set_follow_mouse(on && !core::flag("clockMode")),
        "gameMode" => crate::window::set_game_mode(on),
        "clockMode" => feeds::set_follow_mouse(core::flag("followMouse") && !on),
        "antigravity" => feeds::set_antigravity(on && crate::services::is_on("antigravity")),
        "chatgpt" => crate::chatgpt::set(on && crate::services::is_on("chatgpt")),
        "whatsapp" => {
            let wa_on = on && crate::services::is_on("whatsapp");
            wa_inbox::set_watcher(wa_on);
            wa_assistant::set_bridge(wa_assistant::bridge_on());
        }
        "waBackground" => wa_assistant::set_bridge(wa_assistant::bridge_on()),
        "waSuggest" if !on => wa_assistant::drop_auto_suggestions(),
        "replies" => { if crate::services::is_on("claude") { claude::apply_replies(on); } send(); }
        "approvals" | "codexApprovals" if !on => claude::release_approvals(),
        // Coletor de Cor off: Ctrl+Alt+C / V are let go (and a capture under way ends)
        "colorPicker" => { if !on { crate::picker::cancel(); } crate::shortcuts::register_all(); }
        // Coletor de texto off: Ctrl+Alt+T / Y are let go (and a selection under way ends)
        "textGrab" => { if !on { crate::ocr::cancel(); crate::ocr::close_view(); } crate::shortcuts::register_all(); }
        // Conversor MarkItDown: on = its private Python is prepared (once)
        "markitdown" => { if on && crate::services::is_on("markitdown") { crate::markitdown::ensure_setup(); } else { crate::markitdown::close(); } crate::shortcuts::register_all(); }
        _ => {}
    }
}
