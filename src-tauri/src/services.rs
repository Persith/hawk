//! Registry of all 18 Hawk services: master enable/disable (`services` in `settings.json`),
//! starting/stopping background tasks and windows, and mapping global shortcuts to their service.

use crate::core::{self, emit, settings, ALL_SERVICES};
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

static STARTED: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();

fn started_lock() -> std::sync::MutexGuard<'static, HashSet<&'static str>> {
    STARTED
        .get_or_init(|| Mutex::new(HashSet::new()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

pub struct ServiceDef {
    pub id: &'static str,
    pub name: &'static str,
    pub shortcuts: &'static [&'static str],
    pub start: fn(),
    pub stop: fn(),
}

fn noop() {}

fn start_claude() {
    crate::claude::migrate_hooks();
    crate::claude::resend_pending();
}
fn stop_claude() {
    crate::claude::release_approvals();
    crate::reply::release_waits();
    crate::reply::close();
}

fn start_antigravity() {
    crate::feeds::set_antigravity(core::flag("antigravity"));
}
fn stop_antigravity() {
    crate::feeds::set_antigravity(false);
    crate::reply::close();
}

fn start_chatgpt() {
    crate::chatgpt::set(core::flag("chatgpt"));
    crate::codex::migrate_hooks();
    crate::claude::resend_pending();
}
fn stop_chatgpt() {
    crate::chatgpt::set(false);
    // Codex permission requests waiting for a click go back to Codex (its own prompt)
    crate::claude::release_approvals();
}

fn start_whatsapp() {
    let on = core::flag("whatsapp");
    crate::wa_inbox::set_watcher(on);
    crate::wa_assistant::init_bridge();
    emit("wa-contacts", crate::wa_window::contacts().len());
    emit("wa-inbox", crate::wa_inbox::inbox());
    crate::wa_assistant::resend_state();
}
fn stop_whatsapp() {
    crate::wa_window::close();
    crate::wa_inbox::set_watcher(false);
    crate::wa_assistant::set_bridge(false);
    crate::wa_assistant::drop_auto_suggestions();
    crate::wa_assistant::drop_manual_suggestions();
}

fn start_music() {
    crate::start_media();
}
fn stop_music() {
    crate::stop_media();
}

fn stop_timer() {
    crate::timer::stop();
}

fn start_water() {
    crate::water::start();
}
fn stop_water() {
    crate::water::stop();
}

fn start_notes() {
    std::thread::spawn(crate::notes::start);
}
fn stop_notes() {
    crate::notes::stop();
}

fn stop_shot() {
    if crate::ocr::active() {
        crate::ocr::cancel();
    }
    crate::shot::close();
}

fn stop_picker() {
    crate::picker::cancel();
}

fn stop_ocr() {
    crate::ocr::cancel();
    crate::ocr::close_view();
}

fn start_convert() {
    crate::conv::start_watch();
}
fn stop_convert() {
    crate::conv::stop_watch();
}

fn start_markitdown() {
    if core::flag("markitdown") {
        crate::markitdown::ensure_setup();
    }
}
fn stop_markitdown() {
    crate::markitdown::cancel_ffmpeg();
    crate::markitdown::close();
}

fn stop_devkit() {
    crate::devkit::close();
}

fn start_devices() {
    crate::devices::start();
    crate::dongles::start();
}
fn stop_devices() {
    crate::devices::stop();
    crate::dongles::stop();
    crate::buds::close();
}

fn start_phone() {
    crate::phone::init();
}
fn stop_phone() {
    crate::phone_window::close();
    crate::phone::shutdown();
}

fn start_kvm() {
    crate::kvm::init();
}
fn stop_kvm() {
    crate::kvm_window::close();
    crate::kvm::shutdown();
}

pub const SERVICES: &[ServiceDef] = &[
    ServiceDef { id: "claude", name: "Claude Code", shortcuts: &[], start: start_claude, stop: stop_claude },
    ServiceDef { id: "antigravity", name: "Antigravity", shortcuts: &[], start: start_antigravity, stop: stop_antigravity },
    ServiceDef { id: "chatgpt", name: "GPT Codex", shortcuts: &[], start: start_chatgpt, stop: stop_chatgpt },
    ServiceDef { id: "whatsapp", name: "WhatsApp", shortcuts: &[], start: start_whatsapp, stop: stop_whatsapp },
    ServiceDef { id: "music", name: "Música", shortcuts: &["prev", "play", "next", "voldown", "volup"], start: start_music, stop: stop_music },
    ServiceDef { id: "ambient", name: "Sons Ambientes", shortcuts: &[], start: noop, stop: noop },
    ServiceDef { id: "timer", name: "Temporizador", shortcuts: &["timer"], start: noop, stop: stop_timer },
    ServiceDef { id: "water", name: "Lembrete de Água", shortcuts: &[], start: start_water, stop: stop_water },
    ServiceDef { id: "notes", name: "Notas e A Fazer", shortcuts: &["notes"], start: start_notes, stop: stop_notes },
    ServiceDef { id: "shot", name: "Captura de Tela", shortcuts: &["shot"], start: noop, stop: stop_shot },
    ServiceDef { id: "picker", name: "Coletor de Cor", shortcuts: &["picker", "colors"], start: noop, stop: stop_picker },
    ServiceDef { id: "ocr", name: "Coletor de Texto", shortcuts: &["ocr", "texts"], start: noop, stop: stop_ocr },
    ServiceDef { id: "convert", name: "Conversão de Arquivos", shortcuts: &[], start: start_convert, stop: stop_convert },
    ServiceDef { id: "markitdown", name: "Conversor MarkItDown", shortcuts: &[], start: start_markitdown, stop: stop_markitdown },
    ServiceDef { id: "devkit", name: "Kit Desenvolvedor", shortcuts: &[], start: noop, stop: stop_devkit },
    ServiceDef { id: "devices", name: "Bluetooth e Dispositivos", shortcuts: &["mic", "bt"], start: start_devices, stop: stop_devices },
    ServiceDef { id: "phone", name: "Gerenciar Arquivos Celular", shortcuts: &[], start: start_phone, stop: stop_phone },
    ServiceDef { id: "kvm", name: "Compartilhamento de Teclado e Mouse", shortcuts: &[], start: start_kvm, stop: stop_kvm },
];

pub fn find(id: &str) -> Option<&'static ServiceDef> {
    SERVICES.iter().find(|s| s.id == id)
}

pub fn service_for_shortcut(action: &str) -> Option<&'static ServiceDef> {
    SERVICES.iter().find(|s| s.shortcuts.contains(&action))
}

/// Platform availability per service (Windows: all available; Linux: services without a Linux
/// equivalent return `Err(reason)` so UI cards render greyed out with the explanation).
pub fn available(id: &str) -> Result<(), &'static str> {
    #[cfg(target_os = "linux")]
    {
        return match id {
            "whatsapp" => Err("Indisponível no Linux: o WhatsApp Desktop (Microsoft Store) não existe para Linux."),
            _ => Ok(()),
        };
    }
    #[cfg(windows)]
    {
        let _ = id;
        Ok(())
    }
}

pub fn is_on(id: &str) -> bool {
    available(id).is_ok() && core::service_on(id)
}

pub fn is_shortcut_service_on(action: &str) -> bool {
    match service_for_shortcut(action) {
        Some(svc) => is_on(svc.id),
        None => true, // "toggle" belongs to Geral and never disables
    }
}

/// `{ "<id>": true|false, ..., "_unavailable": { "<id>": "<reason>" } }` for all 18 services.
pub fn state() -> Value {
    let mut out = Map::new();
    let mut unavail = Map::new();
    let s = settings().lock().unwrap();
    let saved = s.get("services").and_then(Value::as_object);
    for id in ALL_SERVICES {
        if let Err(reason) = available(id) {
            out.insert((*id).to_string(), Value::Bool(false));
            unavail.insert((*id).to_string(), Value::String(reason.to_string()));
            continue;
        }
        let saved_on = saved
            .and_then(|m| m.get(*id))
            .and_then(Value::as_bool)
            .unwrap_or(true);
        out.insert((*id).to_string(), Value::Bool(saved_on));
    }
    if !unavail.is_empty() {
        out.insert("_unavailable".to_string(), Value::Object(unavail));
    }
    Value::Object(out)
}

pub fn send() {
    emit("services", state());
}

/// Start only the services that are enabled when Hawk launches.
pub fn start_all() {
    // Compartilhamento de Mouse hides the system cursors while controlling the other PC: if Hawk died then and
    // the service was turned off afterwards, kvm::init (which restores them) would not run, so always do it here
    if !is_on("kvm") { crate::kvm::capture::restore_system_cursors(); }
    for svc in SERVICES {
        if is_on(svc.id) && !started_lock().contains(svc.id) {
            (svc.start)();
            started_lock().insert(svc.id);
        }
    }
}

/// Enable or disable a service at runtime: saves to settings.json, starts/stops the service,
/// updates global shortcuts, and emits `"services"` + `"settings"`.
pub fn set(id: &str, on: bool) -> Value {
    let Some(svc) = find(id) else {
        return json!({ "ok": false, "services": state() });
    };
    if let Err(reason) = available(svc.id) {
        return json!({ "ok": false, "unavailable": reason, "services": state() });
    }
    let was_running = started_lock().contains(svc.id);
    {
        let mut s = settings().lock().unwrap();
        let mut map = s
            .get("services")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_else(core::default_services);
        map.insert(svc.id.to_string(), Value::Bool(on));
        s.insert("services".into(), Value::Object(map));
    }
    crate::settings::save();
    send();
    if on && !was_running {
        (svc.start)();
        started_lock().insert(svc.id);
    } else if !on && was_running {
        (svc.stop)();
        started_lock().remove(svc.id);
    }
    crate::shortcuts::register_all();
    state()
}
