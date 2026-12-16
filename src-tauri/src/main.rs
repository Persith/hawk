#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Hawk: the notch for Windows on Tauri (Rust + the system's WebView2). Starts and stops everything.
//!   core.rs         app handle, events to the pages, paths, settings, launch log
//!   window.rs       the notch window: docking, height, dragging, mouse pass-through
//!   settings.rs     Ajustes: load / save / apply
//!   feeds.rs        eyes following the mouse, Antigravity's events (antigravity.rs)
//!   tray.rs         tray icon + menu;  autostart.rs  start with Windows
//!   claude.rs       Claude Code hooks (HTTP), permissions / questions from the panel
//!   reply.rs        finished turns: the reply window
//!   media.rs        Windows media session (music card), in a thread;  json.rs  JSON helpers
//!   notify.rs       Windows notification center reader (WhatsApp messages), in a thread
//!   devices.rs      microphone mute (Ctrl+Alt+M), Bluetooth devices and their battery (Ctrl+Alt+B), in a thread
//!   dongles.rs      devices on a 2.4 GHz dongle (Logitech receivers, G headsets) and their battery, in a thread
//!   picker.rs       Coletor de Cor (Ctrl+Alt+C): the colour of any pixel, the magnifier, the last 8 colours
//!   ocr.rs          Coletor de texto (Ctrl+Alt+T): a box drawn on the screen read by Windows' OCR, the last 6 texts
//!   shot.rs         Captura de Tela (Ctrl+Alt+S): the same selection, then a window to annotate, copy or save it
//!   timer.rs        Temporizador (Ctrl+Alt+P): the countdown behind its panel screen and the notch
//!   water.rs        Lembrete de Água: the interval, the pause for today, when it is time to drink
//!   updater.rs      Atualização Automática: new version on GitHub (Persith/hawk-releases), notice, one-click update
//!   notes.rs        Notas e A Fazer: the paper notes on the screen's right edge or pinned on the notch
//!   conv.rs         Conversão de arquivos: what a dropped file is, what it can become, converting it
//!   conv_engines.rs the conversion engines (FFmpeg, ImageMagick, Pandoc, LibreOffice...), downloaded on demand
//!   chatgpt.rs      ChatGPT card: the ChatGPT app's window watched (UI Automation) for "answer done"
//!   kvm_window.rs   Compartilhamento de Mouse window;  kvm/*  LAN discovery, pairing, encrypted link, input, cursor
//!   phone_window.rs Gerenciar Arquivos Celular window;  phone/*  its Wi-Fi server, QR pairing, transfers
//!   buds.rs       Samsung Galaxy Buds settings window (battery, noise control, equalizer), over RFCOMM
//!   wa_window.rs    WhatsApp window, Hawk's contacts, links;  wa_inbox.rs  messages received
//!   wa_bridge.rs    WhatsApp Desktop driven in the background;  wa_assistant.rs  suggestions, sending
//!   wa_suggest.rs   Claude Code writes / rewrites replies
//! The pages came from the first (Electron) Hawk; ui/shared/tauri-bridge.js gives them their old APIs, whose
//! calls all arrive here as ipc(channel, args).

mod antigravity;
mod autostart;
#[cfg_attr(target_os = "linux", path = "linux/buds.rs")]
mod buds;
mod buds_proto;
#[cfg_attr(target_os = "linux", path = "linux/chatgpt.rs")]
mod chatgpt;
mod codex;
mod claude;
#[cfg_attr(target_os = "linux", path = "linux/conv.rs")]
mod conv;
mod conv_core;
#[cfg_attr(target_os = "linux", path = "linux/conv_engines.rs")]
mod conv_engines;
mod core;
#[cfg_attr(target_os = "linux", path = "linux/devices.rs")]
mod devices;
mod devkit;
#[cfg_attr(target_os = "linux", path = "linux/dongles.rs")]
mod dongles;
#[cfg_attr(target_os = "linux", path = "linux/feeds.rs")]
mod feeds;
mod json;
mod kvm;
mod kvm_window;
#[cfg(target_os = "linux")]
mod linux;
#[cfg_attr(target_os = "linux", path = "linux/markitdown.rs")]
mod markitdown;
#[cfg_attr(target_os = "linux", path = "linux/media.rs")]
mod media;
mod notes;
#[cfg_attr(target_os = "linux", path = "linux/notify.rs")]
mod notify;
#[cfg_attr(target_os = "linux", path = "linux/ocr.rs")]
mod ocr;
mod phone;
mod phone_window;
#[cfg_attr(target_os = "linux", path = "linux/picker.rs")]
mod picker;
mod reply;
mod secure;
mod services;
mod settings;
mod shortcuts;
#[cfg_attr(target_os = "linux", path = "linux/shot.rs")]
mod shot;
mod timer;
mod water;
mod updater;
mod tray;
mod wa_assistant;
#[cfg_attr(target_os = "linux", path = "linux/wa_bridge.rs")]
mod wa_bridge;
#[cfg_attr(target_os = "linux", path = "linux/wa_inbox.rs")]
mod wa_inbox;
#[cfg_attr(target_os = "linux", path = "linux/wa_suggest.rs")]
mod wa_suggest;
mod wa_window;
#[cfg_attr(target_os = "linux", path = "linux/window.rs")]
mod window;

use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::Mutex;
use tauri::{RunEvent, WebviewWindow};

static NOTCH_READY: AtomicBool = AtomicBool::new(false);

fn parse_acao_arg<I, S>(args: I) -> Option<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut it = args.into_iter();
    while let Some(arg) = it.next() {
        let s = arg.as_ref();
        if s == "--acao" {
            return it.next().map(|v| v.as_ref().to_string()).filter(|v| !v.is_empty());
        }
        if let Some(rest) = s.strip_prefix("--acao=") {
            if !rest.is_empty() {
                return Some(rest.to_string());
            }
        }
    }
    None
}

// ---------- the music reader (media.rs) in its own thread; commands go through a channel ----------
static MEDIA_TX: Mutex<Option<Sender<Option<String>>>> = Mutex::new(None);
pub(crate) fn start_media() {
    if MEDIA_TX.lock().unwrap().is_some() { return; }
    let (tx, rx) = channel();
    *MEDIA_TX.lock().unwrap() = Some(tx);
    std::thread::spawn(move || {
        #[cfg(windows)]
        unsafe { let _ = windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED); }
        media::run(rx);
    });
}
pub(crate) fn stop_media() {
    MEDIA_TX.lock().unwrap().take();
    core::emit("media", json!({ "present": false }));
}
pub(crate) fn media_cmd(action: &str, value: Option<f64>) {
    if !services::is_on("music") { return; }
    let line = match (action, value) {
        ("toggle" | "next" | "prev", _) => action.to_string(),
        ("seek", Some(v)) if v.is_finite() && v >= 0.0 => format!("seek {v}"),
        ("volume", Some(v)) if v.is_finite() => format!("volume {}", v.clamp(0.0, 1.0)),
        ("volstep", Some(d)) if d.is_finite() => format!("volstep {}", d.clamp(-1.0, 1.0)),
        _ => return,
    };
    if let Some(tx) = MEDIA_TX.lock().unwrap().as_ref() { let _ = tx.send(Some(line)); }
}

// ---------- every call from the pages ----------
fn arg(args: &[Value], i: usize) -> &Value { args.get(i).unwrap_or(&Value::Null) }
fn s(args: &[Value], i: usize) -> String {
    let v = arg(args, i);
    v.as_str().map(String::from).unwrap_or_else(|| if v.is_null() { String::new() } else { v.to_string() })
}

fn dispatch(label: &str, channel: &str, a: &[Value]) -> Value {
    let wa = label == wa_window::LABEL;
    match channel {
        // the panel
        "ready" => {
            window::place_window();
            settings::send();
            services::send();
            if services::is_on("claude") { claude::resend_pending(); }
            if services::is_on("whatsapp") {
                core::emit("wa-contacts", wa_window::contacts().len());
                core::emit("wa-inbox", wa_inbox::inbox());
                wa_assistant::resend_state();
            }
            if services::is_on("devices") { devices::resend(); }
            if services::is_on("timer") { timer::resend(); }
            if services::is_on("water") { water::resend(); }
            core::emit("shortcuts", shortcuts::list());
            NOTCH_READY.store(true, Ordering::SeqCst);
        }
        "services-state" => return services::state(),
        "service-set" => return services::set(&s(a, 0), arg(a, 1).as_bool().unwrap_or(true)),
        "platform-info" => return core::platform_info(),
        "linux-shortcuts-gnome" => {
            #[cfg(target_os = "linux")]
            return shortcuts::install_gnome_shortcuts();
            #[cfg(not(target_os = "linux"))]
            return json!({ "ok": false });
        }
        _ if channel.starts_with("linux-onb-") => {
            #[cfg(target_os = "linux")]
            return linux::onboarding::dispatch(channel, a);
        }
        // the Atalhos screen: the global shortcuts, changing them (pause = off while a new one is recorded)
        // Conversor MarkItDown (the O tab, its card): its state, preparing it, the folder, picking / converting a file.
        // The Explorer dialogs run on a thread of their own (COM, single-threaded apartment).
        "md-state" => return json!({ "setup": markitdown::setup_state(), "folder": markitdown::folder(),
            "on": core::flag("markitdown"), "extensions": markitdown::EXTENSIONS,
            "ffmpeg": markitdown::ffmpeg_state(), "ai": markitdown::ai_state(), "pending": markitdown::take_pending() }),
        // extras: ffmpeg for MP3 / M4A transcription, the user's AI key for image descriptions (checked, then kept encrypted)
        "md-ffmpeg" => markitdown::install_ffmpeg(),
        "md-ff-cancel" => markitdown::cancel_ffmpeg(),
        "md-ff-remove" => return json!(markitdown::remove_ffmpeg()),
        "md-fit" => markitdown::fit(arg(a, 0).as_f64().unwrap_or(0.0)),
        "md-ai-set" => { let key = s(a, 0); return std::thread::spawn(move || markitdown::set_ai_key(&key)).join().unwrap_or(Value::Null) }
        "md-ai-clear" => markitdown::clear_ai_key(),
        "md-setup" => markitdown::ensure_setup(),
        "md-venv-install" => {
            #[cfg(target_os = "linux")]
            return markitdown::install_venv_pkg();
            #[cfg(not(target_os = "linux"))]
            return json!({ "ok": false });
        }
        "md-folder" => { let create = arg(a, 0).as_bool().unwrap_or(false);
            return std::thread::spawn(move || markitdown::choose_folder(create)).join().unwrap_or(Value::Null) }
        "md-pick" => return std::thread::spawn(markitdown::pick_file).join().unwrap_or(Value::Null),
        "md-convert" => return markitdown::convert(&s(a, 0)),
        "md-reveal" => markitdown::reveal(&s(a, 0)),
        "md-close" => markitdown::close(),
        // the panel's O tab: the Conversor MarkItDown window (on its own thread)
        "md-open" => { std::thread::spawn(markitdown::open); }
        // the Coletor de Cor (Ctrl+Alt+C): the colours taken, copying one, cancelling
        "picker-list" => return picker::list(),
        "picker-copy" => return picker::copy(&s(a, 0)).into(),
        "picker-toggle" => std::thread::spawn(picker::toggle).join().unwrap_or(()),
        // the full menu's cards (Ajustes > Sistema > modo completo): the same as the shortcuts
        "ocr-toggle" => { std::thread::spawn(ocr::toggle); }
        "dev-cmd" => match s(a, 0).as_str() { "mic" => devices::command("mic"), "show" => devices::command("show"), _ => {} },
        // Coletor de texto (ocr.rs): the list, copying one again, its full text in a window
        "ocr-list" => return ocr::list(),
        "ocr-copy" => return ocr::copy(arg(a, 0).as_u64().unwrap_or(0) as usize).into(),
        "ocr-view" => { let i = arg(a, 0).as_u64().unwrap_or(0) as usize; std::thread::spawn(move || ocr::view(i)); }
        "ocr-view-text" => return json!(ocr::view_text()),
        "ocr-view-copy" => return picker::copy(&ocr::view_text()).into(),
        "ocr-view-close" => ocr::close_view(),
        // Kit Desenvolvedor (devkit.rs, ui/devkit)
        "devkit-open" => { let t = s(a, 0); std::thread::spawn(move || devkit::open(&t)); }
        "devkit-copy" => return picker::copy(&s(a, 0)).into(),
        "devkit-close" => devkit::close_window(label),
        "devkit-max" => return devkit::toggle_max(label).into(),
        "devkit-min" => devkit::minimize(label),
        // Gerenciar Arquivos Celular (phone_window.rs: the window; phone/*: server, pairing, transfers)
        "phone-open" => { std::thread::spawn(phone_window::open); }
        "phone-close" => phone_window::close(),
        "phone-max" => return phone_window::toggle_max().into(),
        "phone-min" => phone_window::minimize(),
        _ if channel.starts_with("phone-") => return phone::dispatch(channel, a),
        // Compartilhamento de Mouse (kvm_window.rs: the window; kvm/*: discovery, pairing, the link, input, cursor)
        "kvm-open" => { std::thread::spawn(kvm_window::open); }
        "kvm-close" => kvm_window::close(),
        "kvm-max" => return kvm_window::toggle_max().into(),
        "kvm-min" => kvm_window::minimize(),
        _ if channel.starts_with("kvm-") => return kvm::dispatch(channel, a),
        // Captura de Tela (shot.rs; ui/shot/*): the selection, the capture for the window, Copiar / Salvar / Cancelar
        // the ChatGPT card (chatgpt.rs): its app in front
        "gpt-open" => return chatgpt::open().into(),
        // GPT Codex (codex.rs): the tutorial's command line and the hooks test
        "codex-cli" => return codex::cli_command(),
        "codex-test" => return codex::test(),
        "shot-toggle" => { std::thread::spawn(shot::toggle); }
        "shot-get" => return shot::get(),
        "shot-copy" => return shot::copy(&s(a, 0)).into(),
        "shot-save" => return shot::save(&s(a, 0)),
        "shot-close" => shot::close(),
        "shortcuts" => return shortcuts::list(),
        "shortcut-set" => return shortcuts::set(&s(a, 0), &s(a, 1)),
        "shortcut-swap" => return shortcuts::swap(&s(a, 0), &s(a, 1)),
        "shortcut-reset" => return shortcuts::reset(&s(a, 0)),
        "shortcuts-pause" => shortcuts::pause(arg(a, 0).as_bool().unwrap_or(false)),
        "timer-seen" => timer::seen(),
        // the Temporizador screen in the panel (ui/renderer/timer-view.js)
        "timer-start" => timer::start(arg(a, 0).as_u64().unwrap_or(0).min(99 * 3600 + 59 * 60 + 59)),
        "timer-stop" => timer::stop(),
        // Lembrete de Água (ui/renderer/water.js)
        "water-state" => return water::state(),
        "water-set" => water::set(arg(a, 0).as_u64().unwrap_or(0).clamp(1800, 7200)),
        "water-off" => water::off(),
        "water-pause" => water::pause_today(),
        "water-drank" => water::drank(),
        // Atualização Automática (updater.rs, ui/renderer/update.js)
        "update-state" => return updater::state(),
        "update-check" => updater::check_now(),
        "update-install" => updater::install(),
        "update-later" => updater::later(),
        "update-auto" => updater::set_auto(arg(a, 0).as_bool().unwrap_or(true)),
        // Conversão de arquivos (conv.rs, conv_engines.rs, ui/renderer/convert.js): the dropped file, converting,
        // the folder, the engines; the Explorer dialogs on a thread of their own (COM)
        "conv-analyze" => { let p = s(a, 0); return std::thread::spawn(move || conv::analyze(&p)).join().unwrap_or(Value::Null) }
        "conv-convert" => return conv::convert(&s(a, 0), &s(a, 1)),
        "conv-reveal" => conv::reveal(&s(a, 0)),
        "conv-pick" => return std::thread::spawn(|| json!(conv::pick(false, "Escolha o arquivo para converter"))).join().unwrap_or(Value::Null),
        "conv-folder" => { let create = arg(a, 0).as_bool().unwrap_or(false); return std::thread::spawn(move || conv::choose_folder(create)).join().unwrap_or(Value::Null) }
        "conv-state" => return json!({ "folder": conv::folder(), "engines": conv_engines::list() }),
        "conv-engine-install" => conv_engines::install(&s(a, 0)),
        "conv-engine-distro-install" => {
            #[cfg(target_os = "linux")]
            return conv_engines::install_distro(&s(a, 0));
            #[cfg(not(target_os = "linux"))]
            return json!({ "ok": false });
        }
        "conv-engine-cancel" => conv_engines::cancel(),
        "conv-engine-remove" => return json!(conv_engines::remove(&s(a, 0))),
        "conv-md" => markitdown::open_with(&s(a, 0)),
        // Notas e A Fazer (notes.rs; ui/notes/*, ui/renderer/notes-pins.js); windows are made on a thread of their own
        "notes-state" => return notes::state(),
        "notes-new" => { let k = s(a, 0); std::thread::spawn(move || notes::open_new(&k)); }
        "notes-new-close" => notes::close_window("notes-new"),
        "notes-create" => { let (k, t, i) = (s(a, 0), s(a, 1), arg(a, 2).clone()); return std::thread::spawn(move || notes::create(&k, &t, &i)).join().unwrap_or(Value::Null) }
        "note-get" => return notes::get(&s(a, 0)),
        "note-update" => notes::update(&s(a, 0), arg(a, 1)),
        "note-size" => return json!(notes::resize(&s(a, 0), arg(a, 1).as_f64().unwrap_or(0.0), arg(a, 2).as_f64().unwrap_or(0.0), arg(a, 3).as_bool().unwrap_or(false))),
        "note-edge" => notes::edge_drag(&s(a, 0)),
        "note-edge-w" => notes::width_drag(&s(a, 0), false), // the left edge: the width
        "note-edge-both" => notes::width_drag(&s(a, 0), true), // the bottom-left corner: both
        "note-edge-step" => {
            #[cfg(target_os = "linux")]
            notes::edge_step(&s(a, 0), &s(a, 1), arg(a, 2).as_f64().unwrap_or(0.0), arg(a, 3).as_f64().unwrap_or(0.0), &s(a, 4));
        }
        "note-open-link" => wa_window::open_link(&s(a, 0)), // a link clicked in a note (http/https only)
        "note-edit" => return notes::edit(&s(a, 0), &s(a, 1), arg(a, 2)),
        "note-pin" => { let id = s(a, 0); std::thread::spawn(move || notes::pin(&id)); }
        "notes-unpin" => { let ids = arg(a, 0).clone(); std::thread::spawn(move || notes::unpin(&ids)); }
        "note-delete" => { let id = s(a, 0); std::thread::spawn(move || notes::delete(&id)); }
        "note-drag" => {
            let (id, ph) = (s(a, 0), s(a, 1));
            if ph == "move" {
                #[cfg(target_os = "linux")]
                notes::drag_wayland(&id, "move", arg(a, 2).as_f64().unwrap_or(0.0));
            } else {
                std::thread::spawn(move || notes::drag(&id, &ph));
            }
        }
        "notes-pick" => { std::thread::spawn(notes::open_pick); }
        "notes-pick-close" => notes::close_window("notes-pick"),
        // Galaxy Buds: the button in the Bluetooth list, then the Buds window
        "buds-open" => buds::open(&s(a, 0), &s(a, 1)),
        "buds-state" => return buds::state(),
        "buds-noise" => buds::set_noise(arg(a, 0).as_u64().unwrap_or(0) as u8),
        "buds-eq" => buds::set_eq(arg(a, 0).as_u64().unwrap_or(0) as u8),
        "buds-ambient" => buds::set_ambient(arg(a, 0).as_bool().unwrap_or(false)),
        "buds-close" => buds::close(),
        "island-rect" => window::set_island_rect(arg(a, 0)),
        "set-interactive" => window::set_interactive(arg(a, 0).as_bool().unwrap_or(false)),
        "focus" => window::focus(arg(a, 0).as_bool().unwrap_or(false)),
        "drag" => {
            let ph = s(a, 0);
            if ph == "move" {
                #[cfg(target_os = "linux")]
                return window::drag_move(arg(a, 1).as_f64().unwrap_or(0.0), arg(a, 2).as_f64().unwrap_or(0.0));
            } else {
                window::drag(&ph);
            }
        }
        "panel-height" => return window::panel_height(arg(a, 0).as_f64().unwrap_or(window::PANEL_H)).into(),
        "media-cmd" => media_cmd(&s(a, 0), arg(a, 1).as_f64()),
        "permission" => { if let Some(id) = arg(a, 0).as_u64() { claude::permission(id, &s(a, 1)) } }
        "question-answer" => { if let Some(id) = arg(a, 0).as_u64() { claude::question_answer(id, arg(a, 1)) } }
        "open-reply" => reply::open(&s(a, 0)),
        "open-reply-view" => reply::open_view(arg(a, 0)),
        "open-whatsapp" => wa_window::open(arg(a, 0).get("reply").and_then(Value::as_bool).unwrap_or(false)),
        "wa-ai-test" => return wa_suggest::test_connection(),
        "set-wa-ai" => settings::set_wa_ai(&s(a, 0)),
        "open-external" => wa_window::open_link(&s(a, 0)),
        "set-setting" => settings::set_setting(&s(a, 0), arg(a, 1).as_bool().unwrap_or(false)),
        "set-quick-tabs" => return settings::set_quick_tabs(arg(a, 0)),
        "set-color" => settings::set_color(&s(a, 0), arg(a, 1)),
        "set-size" => settings::set_size(&s(a, 0), arg(a, 1)),
        "set-eye-theme" => settings::set_eye_theme(arg(a, 0)),
        "app-cmd" => match s(a, 0).as_str() {
            "quit" => core::app().exit(0),
            "reload" => { if let Some(w) = window::main_window() { let _ = w.eval("location.reload()"); } }
            _ => {}
        },
        // the reply window
        "reply-get" => return reply::get(),
        "reply-send" => return reply::send_text(&s(a, 0)).into(),
        "reply-close" => reply::close(),
        // the WhatsApp window (only from it)
        _ if !wa && channel.starts_with("wa-") => return Value::Null,
        "wa-list" => return wa_window::list_sorted(),
        "wa-fav" => return wa_window::set_fav(&s(a, 0), arg(a, 1).as_bool() == Some(true)).into(),
        "wa-save" => return wa_window::save(arg(a, 0)),
        "wa-delete" => return wa_window::delete(&s(a, 0)).into(),
        "wa-close" => wa_window::close(),
        "wa-inbox" => return wa_inbox::inbox(),
        "wa-dismiss" => {
            let ids: Vec<u64> = arg(a, 0).as_array().map(|v| v.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
            wa_inbox::dismiss(&ids);
        }
        "wa-target" => return wa_assistant::target(&s(a, 0)),
        "wa-last" => return wa_assistant::last(arg(a, 0)),
        "wa-media" => return wa_assistant::media(&s(a, 0)),
        "wa-open-link" => wa_window::open_link(&s(a, 0)),
        "wa-directory" => return wa_assistant::directory(arg(a, 0).as_bool() == Some(true)),
        "wa-suggestions" => return wa_assistant::suggestions(),
        "wa-suggest" => return wa_assistant::suggest(arg(a, 0)),
        "wa-styles" => return wa_assistant::styles(),
        "wa-rewrite" => return wa_assistant::rewrite(arg(a, 0)),
        "wa-send" => return wa_assistant::send(arg(a, 0), &s(a, 1)),
        "wa-bridge-state" => return wa_assistant::bridge_state(),
        "wa-bridge-launch" => return wa_assistant::bridge_launch(arg(a, 0).as_bool() == Some(true)),
        _ => {}
    }
    Value::Null
}

#[tauri::command]
async fn ipc(window: WebviewWindow, channel: String, args: Vec<Value>) -> Result<Value, String> {
    let label = window.label().to_string();
    tauri::async_runtime::spawn_blocking(move || dispatch(&label, &channel, &args)).await.map_err(|e| e.to_string())
}

fn main() {
    #[cfg(target_os = "linux")]
    linux::env::configure_pre_gtk();

    let app = tauri::Builder::default()
        // opened again (shortcut, Start menu, or `--acao <id>` from DE shortcuts) while running
        .plugin(tauri_plugin_single_instance::init(|_app, argv, _cwd| {
            if let Some(act) = parse_acao_arg(argv.iter().skip(1)) {
                shortcuts::trigger_action(&act);
            } else {
                core::log_launch("second start: opened the panel of the running Hawk");
                core::emit("toggle", ());
            }
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_updater::Builder::new().build())
        // Ver tela do PC pareado: the received video (/video long-poll, H.264) or last JPEG (/frame), answered off the main thread
        .register_asynchronous_uri_scheme_protocol("kvmscreen", |_ctx, req, responder| kvm::screen::serve_async(req, responder))
        .invoke_handler(tauri::generate_handler![ipc])
        .setup(|app| {
            let _ = core::APP.set(app.handle().clone());
            let autostarted = std::env::args().any(|a| a == "--autostart");
            core::log_launch(&format!("start{} pid={}", if autostarted { " (startup)" } else { "" }, std::process::id()));
            #[cfg(target_os = "linux")]
            {
                secure::probe();
                linux::theme::init();
            }
            std::thread::spawn(autostart::refresh_link);
            claude::load_token();
            window::load_dock();
            settings::load();
            claude::migrate_hooks();
            window::create_window()?;
            tray::create()?;
            feeds::set_follow_mouse(core::flag("followMouse") && !core::flag("clockMode"));
            claude::start_hook_server();
            // versions up to 2.1.16 had a login: its saved session is of no use any more
            let _ = std::fs::remove_file(core::user_file("account.json"));
            services::start_all();
            updater::init();
            // Windows startup: WhatsApp also starts with Windows, without the background port: once things
            // settle, Hawk restarts it with the port (checks twice: it may be slow)
            if autostarted && services::is_on("whatsapp") {
                std::thread::spawn(|| {
                    std::thread::sleep(std::time::Duration::from_secs(25));
                    if services::is_on("whatsapp") { wa_assistant::restart_with_port_if_needed(); }
                    std::thread::sleep(std::time::Duration::from_secs(65));
                    if services::is_on("whatsapp") { wa_assistant::restart_with_port_if_needed(); }
                });
            }
            // the global shortcuts (Ctrl+Alt+T, music, volume, microphone, Bluetooth, Temporizador), changeable on
            // the Atalhos screen; one another program already holds is skipped (logged), the others still work
            shortcuts::register_all();
            if let Some(act) = parse_acao_arg(std::env::args().skip(1)) {
                std::thread::spawn(move || {
                    for _ in 0..100 {
                        if NOTCH_READY.load(Ordering::SeqCst) {
                            break;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(50));
                    }
                    std::thread::sleep(std::time::Duration::from_millis(80));
                    shortcuts::trigger_action(&act);
                });
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building Hawk");
    app.run(|_app, event| {
        if let RunEvent::ExitRequested { api, code, .. } = &event {
            // closing the WhatsApp / reply window must not quit Hawk; only "Sair" (an exit code) does
            if code.is_none() { api.prevent_exit(); }
        }
        if let RunEvent::Exit = event {
            core::log_launch("quit");
            claude::release_approvals(); // pending requests fall back to the terminal
            reply::release_waits(); // wake scripts exit quietly
            MEDIA_TX.lock().unwrap().take();
            wa_bridge::close();
            buds::close(); // the serial channel to the Galaxy Buds, if their window is open
            phone::shutdown(); // the phone's server, if its window is open
            kvm::shutdown(); // Compartilhamento de Mouse: gives the mouse back, cursors visible, nothing listening
        }
    });
}
