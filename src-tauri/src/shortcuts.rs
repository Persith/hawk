//! The global keyboard shortcuts (they work with Hawk closed), and changing them from the Atalhos screen.
//! Saved in settings.json as "shortcuts": { action: accelerator }; an action not there keeps its default.
//! Accelerators are the global-shortcut plugin's text: modifiers "Control" / "Alt" / "Shift" / "Super" and a
//! key code as the browser names it (KeyT, Digit1, Comma, Period, F5...), e.g. "Control+Alt+KeyH".
//! Rules for a new one: it needs Ctrl, Alt or Win (a plain key would stop working everywhere else), it cannot
//! be another action's, and Windows must accept it (another program may already hold it).
//! While the Atalhos screen records a new combination, every shortcut is off ("shortcuts-pause"), so pressing
//! one that exists records it instead of running it.

use crate::core::{self, emit, settings};
use serde_json::{json, Map, Value};
use std::sync::Mutex;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

/// (action, default)
pub const ACTIONS: &[(&str, &str)] = &[
    ("toggle", "Control+Alt+KeyH"),
    ("prev", "Control+Alt+KeyJ"),
    ("play", "Control+Alt+KeyK"),
    ("next", "Control+Alt+KeyL"),
    ("voldown", "Control+Alt+Comma"),
    ("volup", "Control+Alt+Period"),
    ("mic", "Control+Alt+KeyM"),
    ("bt", "Control+Alt+KeyB"),
    ("timer", "Control+Alt+KeyP"),
    ("picker", "Control+Alt+KeyC"),
    ("colors", "Control+Alt+KeyV"),
    ("notes", "Control+Alt+KeyN"),
    ("ocr", "Control+Alt+KeyT"),
    ("texts", "Control+Alt+KeyY"),
    ("shot", "Control+Alt+KeyS"),
];

/// actions Windows refused to register (another program holds the combination)
static FAILED: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn saved() -> Map<String, Value> {
    settings().lock().unwrap().get("shortcuts").and_then(Value::as_object).cloned().unwrap_or_default()
}
pub fn accel(action: &str) -> String {
    let def = ACTIONS.iter().find(|(a, _)| *a == action).map(|(_, d)| d.to_string()).unwrap_or_default();
    saved().get(action).and_then(Value::as_str).map(String::from).unwrap_or(def)
}

/// "Control+Alt+KeyT" -> "Ctrl+Alt+T" (what the screens show)
pub fn label(accel: &str) -> String {
    accel.split('+').map(|p| match p {
        "Control" | "CommandOrControl" => "Ctrl".to_string(),
        "Super" => if cfg!(target_os = "linux") { "Super" } else { "Win" }.to_string(),
        "Comma" => ",".to_string(),
        "Period" => ".".to_string(),
        "Minus" => "-".to_string(),
        "Equal" => "=".to_string(),
        "Slash" => "/".to_string(),
        "Semicolon" => ";".to_string(),
        "Quote" => "'".to_string(),
        "Backquote" => "`".to_string(),
        "BracketLeft" => "[".to_string(),
        "BracketRight" => "]".to_string(),
        "Backslash" => "\\".to_string(),
        "Space" => "Espaço".to_string(),
        k if k.starts_with("Key") && k.len() == 4 => k[3..].to_string(),
        k if k.starts_with("Digit") && k.len() == 6 => k[5..].to_string(),
        k if k.starts_with("Numpad") => format!("Num {}", &k[6..]),
        k if k.starts_with("Arrow") => match &k[5..] { "Up" => "↑", "Down" => "↓", "Left" => "←", _ => "→" }.to_string(),
        k => k.to_string(),
    }).collect::<Vec<_>>().join("+")
}

/// a shortcut whose service or internal function can be turned off in Ajustes: off = not registered
fn enabled(action: &str) -> bool {
    if !crate::services::is_shortcut_service_on(action) {
        return false;
    }
    match action {
        "picker" | "colors" => core::flag("colorPicker"),
        "ocr" | "texts" => core::flag("textGrab"),
        _ => true,
    }
}

/// [{ id, accel, label, isDefault, ok, off, serviceId }] for the Atalhos screen (and the hints elsewhere)
pub fn list() -> Value {
    let failed = FAILED.lock().unwrap().clone();
    Value::Array(ACTIONS.iter().map(|(id, def)| {
        let a = accel(id);
        let svc = crate::services::service_for_shortcut(id).map(|s| s.id);
        json!({ "id": id, "accel": a, "label": label(&a), "isDefault": a == *def, "ok": !failed.iter().any(|f| f == id), "off": !enabled(id), "serviceId": svc })
    }).collect())
}
fn send() { emit("shortcuts", list()); }

/// what each action does (the same as before the shortcuts could be changed)
fn run(action: &str) {
    match action {
        "toggle" => emit("toggle", ()),
        "prev" | "play" | "next" => {
            let a = match action { "prev" => "prev", "next" => "next", _ => "toggle" };
            crate::media_cmd(a, None);
            emit("media-key", a); // the closed notch shows the song for a moment
        }
        "voldown" => { crate::media_cmd("volstep", Some(-0.05)); emit("media-key", "vol-down"); }
        "volup" => { crate::media_cmd("volstep", Some(0.05)); emit("media-key", "vol-up"); }
        "mic" => crate::devices::command("mic"),
        "bt" => crate::devices::command("show"),
        "timer" => emit("timer-show", ()), // the panel opens on the Temporizador (ui/renderer/timer-view.js)
        "picker" => { std::thread::spawn(crate::picker::toggle); } // Coletor de Cor (picker.rs)
        "colors" => emit("picker-list-show", crate::picker::list()), // the colours taken (picker.js)
        "notes" => emit("notes-show", ()), // Nova nota: opens Hawk panel on "Nova nota" (ui/renderer/notes-pins.js)
        "ocr" => { std::thread::spawn(crate::ocr::toggle); } // Coletor de texto (ocr.rs)
        "texts" => emit("ocr-list-show", crate::ocr::list()), // the texts taken (ocr.js)
        "shot" => { std::thread::spawn(crate::shot::toggle); } // Captura de Tela (shot.rs)
        _ => {}
    }
}

/// Runs a shortcut action directly (also used by `--acao` and Wayland GlobalShortcuts portal).
pub fn trigger_action(action: &str) { run(action); }

fn register(action: &'static str, accel: &str) -> bool {
    let r = core::app().global_shortcut().on_shortcut(accel, move |_app, _sc, ev| {
        if ev.state() == ShortcutState::Pressed { run(action); }
    });
    if let Err(e) = &r { core::log_launch(&format!("shortcut {accel} ({action}) not available: {e}")); }
    r.is_ok()
}

/// (re)registers every shortcut from the settings
pub fn register_all() {
    #[cfg(target_os = "linux")]
    if crate::linux::env::is_wayland_session() {
        linux_wayland::register_all();
        return;
    }
    let _ = core::app().global_shortcut().unregister_all();
    let mut failed = Vec::new();
    for (id, _) in ACTIONS {
        if !enabled(id) { continue; } // its function is off in Ajustes: the combination stays free
        if !register(id, &accel(id)) { failed.push(id.to_string()); }
    }
    *FAILED.lock().unwrap() = failed;
    send();
}

/// the Atalhos screen records a new combination: every shortcut off meanwhile (on = pause)
pub fn pause(on: bool) {
    #[cfg(target_os = "linux")]
    if crate::linux::env::is_wayland_session() {
        linux_wayland::pause(on);
        return;
    }
    if on { let _ = core::app().global_shortcut().unregister_all(); } else { register_all(); }
}

fn store(map: Map<String, Value>) {
    settings().lock().unwrap().insert("shortcuts".into(), Value::Object(map));
    crate::settings::save();
}

/// a new combination for an action: { ok, error, conflictDisabled?, list }
pub fn set(action: &str, new: &str) -> Value {
    let fail = |e: &str| json!({ "ok": false, "error": e, "list": list() });
    let Some((id, _)) = ACTIONS.iter().find(|(a, _)| *a == action) else { return fail("Função desconhecida.") };
    let parts: Vec<&str> = new.split('+').collect();
    if !parts.iter().any(|p| matches!(*p, "Control" | "Alt" | "Super")) {
        let meta_name = if cfg!(target_os = "linux") { "Super" } else { "Win" };
        return fail(&format!("Use Ctrl, Alt ou {meta_name} junto com a tecla (uma tecla sozinha deixaria de funcionar nos outros programas)."));
    }
    let Ok(wanted) = new.parse::<Shortcut>() else { return fail("Essa combinação não pode ser usada como atalho.") };
    for (other, _) in ACTIONS.iter().filter(|(a, _)| a != id) {
        if accel(other).parse::<Shortcut>().ok() == Some(wanted) {
            if let Some(svc) = crate::services::service_for_shortcut(other) {
                if !crate::services::is_on(svc.id) {
                    return json!({
                        "ok": false,
                        "conflictDisabled": {
                            "action": *other,
                            "serviceId": svc.id,
                            "serviceName": svc.name,
                            "accel": new,
                            "label": label(new),
                        },
                        "list": list(),
                    });
                }
            }
            return fail(&format!("{} já é o atalho de outra função. Escolha outra combinação.", label(new)));
        }
    }
    let mut map = saved();
    let old = accel(id);
    map.insert(id.to_string(), Value::String(new.to_string()));
    store(map);
    register_all();
    if FAILED.lock().unwrap().iter().any(|f| f == id) {
        // Windows refused it: another program uses it. Back to the old one.
        let mut map = saved();
        map.insert(id.to_string(), Value::String(old));
        store(map);
        register_all();
        return fail(&format!("{} já é usado por outro programa. Escolha outra combinação.", label(new)));
    }
    json!({ "ok": true, "list": list() })
}

/// atomically swaps `action`'s shortcut with a conflicting disabled service's shortcut (`new`)
pub fn swap(action: &str, new: &str) -> Value {
    let fail = |e: &str| json!({ "ok": false, "error": e, "list": list() });
    let Some((id, _)) = ACTIONS.iter().find(|(a, _)| *a == action) else { return fail("Função desconhecida.") };
    let parts: Vec<&str> = new.split('+').collect();
    if !parts.iter().any(|p| matches!(*p, "Control" | "Alt" | "Super")) {
        let meta_name = if cfg!(target_os = "linux") { "Super" } else { "Win" };
        return fail(&format!("Use Ctrl, Alt ou {meta_name} junto com a tecla (uma tecla sozinha deixaria de funcionar nos outros programas)."));
    }
    let Ok(wanted) = new.parse::<Shortcut>() else { return fail("Essa combinação não pode ser usada como atalho.") };
    let mut clashing: Option<&'static str> = None;
    for (other, _) in ACTIONS.iter().filter(|(a, _)| a != id) {
        if accel(other).parse::<Shortcut>().ok() == Some(wanted) {
            if let Some(svc) = crate::services::service_for_shortcut(other) {
                if !crate::services::is_on(svc.id) {
                    clashing = Some(*other);
                    continue;
                }
            }
            return fail(&format!("{} já é o atalho de outra função. Escolha outra combinação.", label(new)));
        }
    }
    let old = accel(id);
    let old_other = clashing.map(accel);
    let mut map = saved();
    map.insert(id.to_string(), Value::String(new.to_string()));
    if let Some(other) = clashing {
        map.insert(other.to_string(), Value::String(old.clone()));
    }
    store(map);
    register_all();
    if FAILED.lock().unwrap().iter().any(|f| f == id) {
        let mut map = saved();
        map.insert(id.to_string(), Value::String(old));
        if let (Some(other), Some(prev)) = (clashing, old_other) {
            map.insert(other.to_string(), Value::String(prev));
        }
        store(map);
        register_all();
        return fail(&format!("{} já é usado por outro programa. Escolha outra combinação.", label(new)));
    }
    json!({ "ok": true, "list": list() })
}

/// back to the default: one action, or all of them (action "")
pub fn reset(action: &str) -> Value {
    let mut map = saved();
    if action.is_empty() { map.clear(); } else { map.remove(action); }
    // the default may now clash with a changed one: that one goes back to its default too
    if !action.is_empty() {
        let def = ACTIONS.iter().find(|(a, _)| *a == action).map(|(_, d)| d.to_string()).unwrap_or_default();
        let clash: Vec<String> = map.iter().filter(|(_, v)| v.as_str().and_then(|s| s.parse::<Shortcut>().ok()) == def.parse::<Shortcut>().ok())
            .map(|(k, _)| k.clone()).collect();
        for k in clash { map.remove(&k); }
    }
    store(map);
    register_all();
    json!({ "ok": true, "list": list() })
}

#[cfg(target_os = "linux")]
pub fn install_gnome_shortcuts() -> Value {
    use std::process::Command;

    const NAMES: &[(&str, &str)] = &[
        ("toggle", "Hawk: Abrir/fechar painel"),
        ("prev", "Hawk: Música anterior"),
        ("play", "Hawk: Tocar/pausar música"),
        ("next", "Hawk: Próxima música"),
        ("voldown", "Hawk: Diminuir volume do app"),
        ("volup", "Hawk: Aumentar volume do app"),
        ("mic", "Hawk: Mutar/desmutar microfone"),
        ("bt", "Hawk: Mostrar dispositivos Bluetooth"),
        ("timer", "Hawk: Temporizador"),
        ("picker", "Hawk: Coletor de cor"),
        ("colors", "Hawk: Lista de cores"),
        ("notes", "Hawk: Nova nota"),
        ("ocr", "Hawk: Coletor de texto"),
        ("texts", "Hawk: Lista de textos"),
        ("shot", "Hawk: Captura de tela"),
    ];

    let bin = std::env::var("APPIMAGE")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            std::env::current_exe()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|_| "hawk".to_string())
        });
    let quoted_bin = if bin.contains(' ') { format!("\"{bin}\"") } else { bin };

    let cur_out = Command::new("gsettings")
        .args(["get", "org.gnome.settings-daemon.plugins.media-keys", "custom-keybindings"])
        .output();
    let Ok(out) = cur_out else {
        return json!({ "ok": false, "error": "gsettings não encontrado." });
    };
    if !out.status.success() {
        return json!({ "ok": false, "error": "Não foi possível ler as configurações de atalhos do GNOME." });
    }
    let cur = String::from_utf8_lossy(&out.stdout);
    let mut paths: Vec<String> = cur
        .trim()
        .trim_start_matches("@as ")
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split(',')
        .map(|s| s.trim().trim_matches('\'').to_string())
        .filter(|s| !s.is_empty() && !s.contains("/custom-keybindings/hawk-"))
        .collect();

    let base_schema = "org.gnome.settings-daemon.plugins.media-keys.custom-keybinding";
    for (id, _) in ACTIONS {
        let path = format!("/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/hawk-{id}/");
        let schema_path = format!("{base_schema}:{path}");
        let name = NAMES.iter().find(|(k, _)| k == id).map(|(_, n)| *n).unwrap_or(*id);
        let cmd = format!("{quoted_bin} --acao {id}");
        let binding = to_gnome_accel(&accel(id));
        let _ = Command::new("gsettings").args(["set", &schema_path, "name", name]).status();
        let _ = Command::new("gsettings").args(["set", &schema_path, "command", &cmd]).status();
        let _ = Command::new("gsettings").args(["set", &schema_path, "binding", &binding]).status();
        paths.push(path);
    }

    let list_arg = format!(
        "[{}]",
        paths.iter().map(|p| format!("'{p}'")).collect::<Vec<_>>().join(", ")
    );
    let ok = Command::new("gsettings")
        .args(["set", "org.gnome.settings-daemon.plugins.media-keys", "custom-keybindings", &list_arg])
        .status()
        .map_or(false, |s| s.success());
    json!({ "ok": ok, "count": ACTIONS.len() })
}

#[cfg(target_os = "linux")]
fn to_gnome_accel(accel: &str) -> String {
    let mut out = String::new();
    for part in accel.split('+') {
        match part {
            "Control" | "CommandOrControl" => out.push_str("<Primary>"),
            "Alt" => out.push_str("<Alt>"),
            "Shift" => out.push_str("<Shift>"),
            "Super" => out.push_str("<Super>"),
            "Comma" => out.push_str("comma"),
            "Period" => out.push_str("period"),
            "Minus" => out.push_str("minus"),
            "Equal" => out.push_str("equal"),
            "Slash" => out.push_str("slash"),
            "Semicolon" => out.push_str("semicolon"),
            "Space" => out.push_str("space"),
            k if k.starts_with("Key") && k.len() == 4 => out.push_str(&k[3..].to_lowercase()),
            k if k.starts_with("Digit") && k.len() == 6 => out.push_str(&k[5..]),
            k => out.push_str(&k.to_lowercase()),
        }
    }
    out
}

#[cfg(target_os = "linux")]
mod linux_wayland {
    use super::{accel, enabled, send, trigger_action, ACTIONS, FAILED};
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

    static PAUSED: AtomicBool = AtomicBool::new(false);
    static GEN: AtomicU64 = AtomicU64::new(0);

    pub fn pause(on: bool) {
        PAUSED.store(on, Ordering::SeqCst);
    }

    pub fn register_all() {
        PAUSED.store(false, Ordering::SeqCst);
        let gen = GEN.fetch_add(1, Ordering::SeqCst) + 1;
        *FAILED.lock().unwrap() = Vec::new();
        send();

        if !crate::linux::env::get().portal_global_shortcuts {
            crate::core::log_launch(
                "[shortcuts] Wayland sem portal org.freedesktop.portal.GlobalShortcuts; use atalhos do ambiente ou install_gnome_shortcuts",
            );
            return;
        }

        let wanted: Vec<(&'static str, String)> = ACTIONS
            .iter()
            .filter(|(id, _)| enabled(id))
            .map(|(id, _)| (*id, accel(id)))
            .collect();

        tauri::async_runtime::spawn(async move {
            use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
            use futures_util::StreamExt;

            let Ok(proxy) = GlobalShortcuts::new().await else {
                return;
            };
            let Ok(session) = proxy.create_session().await else {
                return;
            };
            let shortcuts: Vec<NewShortcut> = wanted
                .iter()
                .map(|(id, ac)| NewShortcut::new(*id, *id).preferred_trigger(Some(ac.as_str())))
                .collect();
            let _ = proxy
                .bind_shortcuts(&session, &shortcuts, &ashpd::WindowIdentifier::default())
                .await;
            let Ok(mut stream) = proxy.receive_activated().await else {
                return;
            };
            while let Some(ev) = stream.next().await {
                if GEN.load(Ordering::SeqCst) != gen {
                    break;
                }
                if !PAUSED.load(Ordering::SeqCst) {
                    trigger_action(ev.shortcut_id());
                }
            }
        });
    }
}
