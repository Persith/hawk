//! Compartilhamento de Mouse (Virtual KVM over LAN).
//! Exposes `init()`, `shutdown()`, and `dispatch(channel, args) -> Value` for all `kvm-*` channels.

pub mod capture;
pub mod clipboard;
pub mod dragdrop;
pub mod firewall;
pub mod inject;
pub mod keycodes;
pub mod link;
#[cfg(target_os = "linux")]
pub mod linux_input;
pub mod monitors;
pub mod netinfo;
pub mod pairing;
pub mod screen;
pub mod store;
pub mod vfiles;
pub mod video;

use serde_json::{json, Value};
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
#[cfg(windows)]
use windows::core::PCWSTR;
#[cfg(windows)]
use windows::Win32::Foundation::CloseHandle;
#[cfg(windows)]
use windows::Win32::System::Threading::WaitForSingleObject;
#[cfg(windows)]
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

const DIAG_LOG_MAX_BYTES: u64 = 200 * 1024;
static SERVICES_ACTIVE: AtomicBool = AtomicBool::new(false);
static DIAG_LOG_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

pub fn is_active() -> bool {
    SERVICES_ACTIVE.load(Ordering::Relaxed)
}

/// Appends one diagnostic line to `kvm-diag.log`, compacting above 200 KB.
pub fn diag_log(msg: &str) {
    let lock = DIAG_LOG_LOCK.get_or_init(|| Mutex::new(()));
    let _guard = lock.lock().unwrap();
    let path = crate::core::user_file("kvm-diag.log");
    if let Ok(meta) = std::fs::metadata(&path) {
        if meta.len() >= DIAG_LOG_MAX_BYTES {
            if let Ok(bytes) = std::fs::read(&path) {
                let keep_from = bytes.len().saturating_sub((DIAG_LOG_MAX_BYTES / 2) as usize);
                let aligned = bytes[keep_from..]
                    .iter()
                    .position(|&b| b == b'\n')
                    .map(|p| keep_from + p + 1)
                    .unwrap_or(keep_from);
                let _ = std::fs::write(&path, &bytes[aligned.min(bytes.len())..]);
            }
        }
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = writeln!(f, "[{}] {msg}", crate::core::now_ms());
    }
}

/// Prompts the user via Windows UAC (`runas`) to register ONLY the inbound TCP 53341-53345 rule
/// in Windows Defender Firewall for the current executable (removing any legacy UDP 53340 rule).
/// Never deletes block rules or non-Hawk rules. Outside `%LOCALAPPDATA%\Hawk\`, appends ` (teste)`.
#[cfg(windows)]
pub fn request_firewall_access() -> firewall::FirewallDiagnosis {
    let Ok(exe) = std::env::current_exe() else {
        return firewall::diagnose_and_cache();
    };
    let tcp_rule = firewall::tcp_rule_name_for_exe(&exe);
    let udp_rule = firewall::legacy_udp_rule_name_for_exe(&exe);
    let exe_str = exe.to_string_lossy();

    let script = format!(
        "/c netsh advfirewall firewall delete rule name=\"{udp_rule}\" >nul 2>&1 & \
         netsh advfirewall firewall delete rule name=\"{tcp_rule}\" >nul 2>&1 & \
         netsh advfirewall firewall add rule name=\"{tcp_rule}\" dir=in action=allow protocol=TCP localport=53341-53345 program=\"{exe_str}\" enable=yes profile=any"
    );

    let verb: Vec<u16> = "runas\0".encode_utf16().collect();
    let file: Vec<u16> = "cmd.exe\0".encode_utf16().collect();
    let params: Vec<u16> = format!("{script}\0").encode_utf16().collect();

    // Wait for the elevated netsh commands to finish (they take several seconds on slow PCs) before checking,
    // otherwise the check runs too early and the banner keeps asking to allow the firewall.
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe {
        // fails when the user cancels the UAC prompt
        if ShellExecuteExW(&mut info).is_ok() && !info.hProcess.is_invalid() {
            WaitForSingleObject(info.hProcess, 30_000);
            let _ = CloseHandle(info.hProcess);
        }
    }
    firewall::diagnose_and_cache()
}

#[cfg(target_os = "linux")]
pub fn request_firewall_access() -> firewall::FirewallDiagnosis {
    let res = crate::linux::firewall::allow_tcp(53341, Some(53345));
    if !res.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
        diag_log(&format!("linux allow_tcp: {res}"));
    }
    firewall::diagnose_and_cache()
}

pub fn init() {
    // the cursors are hidden system-wide while controlling the other PC: if Hawk was killed or crashed then,
    // they would stay invisible; reloading the user's cursor scheme at every start is harmless
    capture::restore_system_cursors();
    let _ = store::snapshot();
    start_services();
}

pub fn shutdown() {
    stop_services();
}

fn start_services() {
    SERVICES_ACTIVE.store(true, Ordering::SeqCst);
    link::start_listener();
    std::thread::spawn(|| {
        let diag = firewall::diagnose_and_cache();
        #[cfg(windows)]
        if !store::is_firewall_prompted() {
            store::mark_firewall_prompted();
            if matches!(
                diag.estado.as_str(),
                "faltando" | "desativada" | "outro_caminho"
            ) {
                let _ = request_firewall_access();
            }
        }
        #[cfg(not(windows))]
        let _ = diag;
        emit_state();
    });
    capture::start();
    clipboard::start();
    dragdrop::start();
}

fn stop_services() {
    SERVICES_ACTIVE.store(false, Ordering::SeqCst);
    pairing::clear_all();
    screen::stop();
    dragdrop::stop();
    clipboard::stop();
    vfiles::cancel_all_transfers();
    link::stop_listener();
    store::clear_temp_pcs();
    capture::stop();
    inject::stop_controlled_session();
    #[cfg(target_os = "linux")]
    linux_input::stop_wayland_remote_desktop();
    capture::restore_system_cursors();
}

pub fn emit_state() {
    crate::core::emit("kvm-state", build_state());
}

pub fn build_state() -> Value {
    let snap = store::snapshot();
    let (pc_id, pc_name) = store::pc_identity();
    let default_name = store::default_pc_name();
    let active = link::active_session();
    let reconnecting = link::current_reconnecting();
    let monitors_list = monitors::list_monitors();
    let connect_ip = netinfo::local_ip_info();
    let fw_diag = firewall::cached_diagnosis();

    let paired_list: Vec<Value> = snap
        .paired
        .iter()
        .map(|p| {
            let is_active = active.as_ref().map_or(false, |s| s.pc_id == p.pc_id);
            let is_reconn = !is_active && reconnecting.as_ref().map_or(false, |r| r.pc_id == p.pc_id);
            let probed = link::is_peer_probed_online(&p.pc_id);
            let status = match active.as_ref() {
                Some(sess) if sess.pc_id == p.pc_id => match sess.role {
                    link::ControlRole::Controlling => "controlling",
                    link::ControlRole::Controlled => "controlled",
                    link::ControlRole::Idle => "connected",
                },
                _ => {
                    if is_reconn {
                        "reconnecting"
                    } else if probed {
                        "online"
                    } else {
                        "offline"
                    }
                }
            };
            json!({
                "pcId": p.pc_id,
                "name": p.name,
                "lastIp": p.last_ip,
                "port": if p.port == 0 { link::PORT_RANGE_START } else { p.port },
                "pairedAt": p.paired_at,
                "screenTrusted": p.screen_trusted,
                "status": status,
                "online": is_active || probed,
            })
        })
        .collect();

    let temp_peers: Vec<Value> = store::list_temp_pcs()
        .into_iter()
        .map(|t| {
            let is_active = active.as_ref().map_or(false, |s| s.pc_id == t.pc_id);
            let is_reconn = !is_active && reconnecting.as_ref().map_or(false, |r| r.pc_id == t.pc_id);
            let probed = link::is_peer_probed_online(&t.pc_id);
            let status = match active.as_ref() {
                Some(sess) if sess.pc_id == t.pc_id => match sess.role {
                    link::ControlRole::Controlling => "controlling",
                    link::ControlRole::Controlled => "controlled",
                    link::ControlRole::Idle => "connected",
                },
                _ => {
                    if is_reconn {
                        "reconnecting"
                    } else if probed {
                        "online"
                    } else {
                        "offline"
                    }
                }
            };
            json!({
                "pcId": t.pc_id,
                "name": t.name,
                "lastIp": t.last_ip,
                "port": if t.port == 0 { link::PORT_RANGE_START } else { t.port },
                "pairedAt": t.paired_at,
                "status": status,
                "online": is_active || probed,
                "temporary": true,
            })
        })
        .collect();

    let control_state = active
        .as_ref()
        .map(|s| s.role.as_str())
        .unwrap_or("idle");

    #[cfg(target_os = "linux")]
    let compat_status = linux_input::compat_status();
    #[cfg(not(target_os = "linux"))]
    let compat_status = Value::Null;

    #[cfg(target_os = "linux")]
    let clipboard_notice = clipboard::clipboard_notice();
    #[cfg(not(target_os = "linux"))]
    let clipboard_notice: Option<String> = None;

    json!({
        "os": if cfg!(windows) { "windows" } else { "linux" },
        "pcId": pc_id,
        "pcName": pc_name,
        "defaultPcName": default_name,
        "hidden": snap.hidden,
        "clipboard": snap.clipboard,
        "clipboardNotice": clipboard_notice,
        "screenShare": snap.screen_share,
        "compatStatus": compat_status,
        "connectIp": connect_ip,
        "firewall": fw_diag,
        "tcpPort": link::listening_port(),
        "edge": snap.edge,
        "monitors": monitors_list,
        "paired": paired_list,
        "tempPeers": temp_peers,
        "reconnecting": reconnecting,
        "activeSession": active,
        "controlState": control_state,
        "incomingPair": pairing::current_incoming(),
        "outgoingPair": pairing::current_outgoing(),
        "transfers": vfiles::list_transfers(),
        "screenSession": screen::current_screen_session(),
        "screenStatus": screen::current_viewer_status(),
        "screenRequest": screen::current_incoming_request(),
    })
}

fn arg(args: &[Value], i: usize) -> &Value {
    args.get(i).unwrap_or(&Value::Null)
}

fn s(args: &[Value], i: usize) -> String {
    let v = arg(args, i);
    v.as_str()
        .map(String::from)
        .unwrap_or_else(|| if v.is_null() { String::new() } else { v.to_string() })
}

pub fn dispatch(channel: &str, args: &[Value]) -> Value {
    match channel {
        "kvm-state" => {
            firewall::diagnose_if_stale(Duration::from_secs(3));
            build_state()
        }
        "kvm-set-hidden" => {
            let on = arg(args, 0).as_bool().unwrap_or(false);
            store::set_hidden(on);
            diag_log(&format!("hidden mode: {}", if on { "on" } else { "off" }));
            let st = build_state();
            crate::core::emit("kvm-state", &st);
            st
        }
        "kvm-firewall" => {
            let diag = request_firewall_access();
            emit_state();
            json!({
                "ok": diag.estado == "ok",
                "firewall": diag,
            })
        }
        "kvm-firewall-open-settings" => match firewall::open_firewall_settings() {
            Ok(()) => json!({ "ok": true }),
            Err(e) => json!({ "ok": false, "error": e }),
        },
        "kvm-set-name" => {
            let raw = s(args, 0);
            let (name, default_name) = store::set_pc_name(&raw);
            link::send_hello_and_config();
            emit_state();
            json!({ "ok": true, "name": name, "defaultName": default_name })
        }
        "kvm-set-clipboard" => {
            let on = arg(args, 0).as_bool().unwrap_or(true);
            store::set_clipboard_enabled(on);
            let st = build_state();
            crate::core::emit("kvm-state", &st);
            st
        }
        "kvm-set-screen-share" => {
            let on = arg(args, 0).as_bool().unwrap_or(true);
            store::set_screen_share_enabled(on);
            let st = build_state();
            crate::core::emit("kvm-state", &st);
            st
        }
        "kvm-screen-forget" => {
            let pc_id = s(args, 0);
            let ok = store::set_peer_screen_trusted(&pc_id, false);
            emit_state();
            json!({ "ok": ok })
        }
        "kvm-screen-open" => {
            let pc_id = s(args, 0);
            screen::open_viewer(&pc_id)
        }
        "kvm-screen-ready" => {
            let codecs: Vec<String> = arg(args, 0)
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_else(|| vec!["jpeg".to_string()]);
            let profiles: Vec<String> = arg(args, 1)
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();
            screen::viewer_ready(&codecs, &profiles)
        }
        "kvm-screen-keyframe" => {
            screen::request_keyframe_from_viewer();
            json!({ "ok": true })
        }
        "kvm-screen-close" => {
            screen::close_viewer();
            json!({ "ok": true })
        }
        "kvm-screen-select" => {
            let mon_id = s(args, 0);
            screen::select_monitor(&mon_id)
        }
        "kvm-screen-ack" => {
            let seq = arg(args, 0).as_u64().unwrap_or(0);
            screen::ack_frame(seq);
            json!({ "ok": true })
        }
        "kvm-screen-control" => {
            let on = arg(args, 0).as_bool().unwrap_or(false);
            screen::set_viewer_control(on);
            json!({ "ok": true })
        }
        "kvm-screen-input" => {
            screen::send_viewer_input(arg(args, 0));
            json!({ "ok": true })
        }
        "kvm-screen-answer" => {
            let accept = arg(args, 0).as_bool().unwrap_or(false);
            let dont_ask = arg(args, 1).as_bool().unwrap_or(false);
            screen::answer_request(accept, dont_ask)
        }
        "kvm-screen-stop" => {
            screen::stop_viewed();
            json!({ "ok": true })
        }
        "kvm-screen-min" => {
            crate::kvm_window::minimize_screen();
            json!({ "ok": true })
        }
        "kvm-screen-max" => crate::kvm_window::toggle_max_screen().into(),
        "kvm-cancel-transfer" => {
            let id = s(args, 0);
            if !id.is_empty() {
                vfiles::cancel_transfer(&id, true);
            }
            json!({ "ok": true })
        }
        "kvm-clear-transfers" => {
            vfiles::clear_finished_transfers();
            json!({ "ok": true })
        }
        "kvm-monitors" => {
            capture::refresh_cached_edge();
            json!({
                "monitors": monitors::list_monitors(),
                "edge": store::snapshot().edge,
            })
        }
        "kvm-set-edge" => {
            let (mon_id, side) = if let Some(obj) = arg(args, 0).as_object() {
                let m = obj
                    .get("monitorId")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let sd = obj
                    .get("side")
                    .and_then(Value::as_str)
                    .unwrap_or("right")
                    .to_string();
                (m, sd)
            } else {
                (s(args, 0), s(args, 1))
            };
            match store::set_edge(&mon_id, &side) {
                Ok(edge) => {
                    capture::refresh_cached_edge();
                    link::send_hello_and_config();
                    emit_state();
                    json!({ "ok": true, "edge": edge })
                }
                Err(e) => json!({ "ok": false, "error": e }),
            }
        }
        "kvm-pair-request" => {
            let ip = s(args, 0);
            let porta = arg(args, 1)
                .as_u64()
                .and_then(|p| u16::try_from(p).ok())
                .unwrap_or(link::PORT_RANGE_START);
            let nome = s(args, 2);
            pairing::start_pair_request(&ip, porta, &nome)
        }
        "kvm-pair-answer" => {
            let req_id = s(args, 0);
            let modo = if let Some(b) = arg(args, 1).as_bool() {
                if b { "save".to_string() } else { "reject".to_string() }
            } else {
                s(args, 1)
            };
            pairing::answer_incoming_pair(&req_id, &modo)
        }
        "kvm-pair-cancel" => pairing::cancel_outgoing_pair(),
        "kvm-unpair" => {
            let pc_id = s(args, 0);
            link::cancel_reconnect(&pc_id);
            if link::active_session().map_or(false, |sess| sess.pc_id == pc_id) {
                link::disconnect_current();
            }
            let removed = store::remove_paired_pc(&pc_id);
            emit_state();
            json!({ "ok": removed })
        }
        "kvm-connect" => {
            let pc_id = s(args, 0);
            link::connect_to_peer_async(&pc_id)
        }
        "kvm-reconnect-cancel" => {
            let pc_id = s(args, 0);
            link::cancel_reconnect(&pc_id);
            json!({ "ok": true })
        }
        "kvm-probe" => link::probe_peers(),
        "kvm-set-peer-ip" => {
            let pc_id = s(args, 0);
            let ip = s(args, 1);
            let porta = arg(args, 2)
                .as_u64()
                .and_then(|p| u16::try_from(p).ok())
                .unwrap_or(link::PORT_RANGE_START);
            match store::set_peer_ip(&pc_id, &ip, porta) {
                Ok(()) => {
                    emit_state();
                    json!({ "ok": true })
                }
                Err(e) => json!({ "ok": false, "error": e }),
            }
        }
        "kvm-disconnect" => {
            link::disconnect_current();
            json!({ "ok": true })
        }
        "kvm-set-compat-mode" => {
            #[cfg(target_os = "linux")]
            {
                let on = arg(args, 0).as_bool().unwrap_or(false);
                if on && !linux_input::has_uinput_access() {
                    if let Err(e) = linux_input::install_compat_udev_rules() {
                        emit_state();
                        return json!({
                            "ok": false,
                            "error": e,
                            "compatStatus": linux_input::compat_status(),
                        });
                    }
                }
                store::set_compat_mode(on);
                capture::stop();
                if !on {
                    // Close evdev/uinput devices immediately upon disabling compatibility mode.
                    linux_input::close_uinput();
                }
                capture::start();
                let st = linux_input::compat_status();
                emit_state();
                json!({ "ok": true, "compatStatus": st })
            }
            #[cfg(not(target_os = "linux"))]
            {
                json!({ "ok": false, "error": "Modo de compatibilidade é exclusivo do Linux." })
            }
        }
        "kvm-remove-compat-rules" => {
            #[cfg(target_os = "linux")]
            {
                store::set_compat_mode(false);
                capture::stop();
                linux_input::close_uinput();
                let res = linux_input::remove_compat_udev_rules();
                capture::start();
                let st = linux_input::compat_status();
                emit_state();
                match res {
                    Ok(()) => json!({ "ok": true, "compatStatus": st }),
                    Err(e) => json!({ "ok": false, "error": e, "compatStatus": st }),
                }
            }
            #[cfg(not(target_os = "linux"))]
            {
                json!({ "ok": false, "error": "Modo de compatibilidade é exclusivo do Linux." })
            }
        }
        "kvm-sync-clipboard" => {
            #[cfg(target_os = "linux")]
            clipboard::sync_on_focus();
            json!({ "ok": true })
        }
        "kvm-open" => {
            std::thread::spawn(|| {
                crate::kvm_window::open();
                firewall::diagnose_and_cache();
                emit_state();
            });
            json!({ "ok": true })
        }
        "kvm-close" => {
            crate::kvm_window::close();
            json!({ "ok": true })
        }
        "kvm-min" => {
            crate::kvm_window::minimize();
            json!({ "ok": true })
        }
        "kvm-max" => crate::kvm_window::toggle_max().into(),
        _ => Value::Null,
    }
}
