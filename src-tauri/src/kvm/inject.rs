//! Remote input injection on the controlled PC: single-cursor mode ("um mouse só"),
//! owner priority (`OWNER_QUIET_MS`), absolute screen-viewer control, and cleanup of held inputs.

use crate::kvm::link::{self, ControlRole};
use crate::kvm::{dragdrop, monitors, screen, store};
use serde_json::json;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

#[cfg(windows)]
mod os_inject {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYBD_EVENT_FLAGS,
        KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MOUSEEVENTF_HWHEEL,
        MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP,
        MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_WHEEL, MOUSEEVENTF_XDOWN,
        MOUSEEVENTF_XUP, MOUSEINPUT, MOUSE_EVENT_FLAGS, VIRTUAL_KEY,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, SetCursorPos};

    pub const HAWK_INJECT_TAG: usize = 0x4841_574B;

    pub fn get_cursor_pos() -> Option<(i32, i32)> {
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt).is_ok() } {
            Some((pt.x, pt.y))
        } else {
            None
        }
    }

    pub fn set_cursor_pos(x: i32, y: i32) {
        unsafe {
            let _ = SetCursorPos(x, y);
        }
    }

    pub fn uses_relative_move_backend() -> bool {
        false
    }

    pub fn inject_rel_move(_dx: i32, _dy: i32) {}

    pub fn send_mouse_button_input(button: &str, down: bool) {
        let (flags, data): (MOUSE_EVENT_FLAGS, u32) = match (button, down) {
            ("left", true) => (MOUSEEVENTF_LEFTDOWN, 0),
            ("left", false) => (MOUSEEVENTF_LEFTUP, 0),
            ("right", true) => (MOUSEEVENTF_RIGHTDOWN, 0),
            ("right", false) => (MOUSEEVENTF_RIGHTUP, 0),
            ("middle", true) => (MOUSEEVENTF_MIDDLEDOWN, 0),
            ("middle", false) => (MOUSEEVENTF_MIDDLEUP, 0),
            ("x1", true) => (MOUSEEVENTF_XDOWN, 1),
            ("x1", false) => (MOUSEEVENTF_XUP, 1),
            ("x2", true) => (MOUSEEVENTF_XDOWN, 2),
            ("x2", false) => (MOUSEEVENTF_XUP, 2),
            _ => return,
        };

        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: 0,
                    dy: 0,
                    mouseData: data,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: HAWK_INJECT_TAG,
                },
            },
        };
        unsafe {
            let _ = SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
        }
    }

    pub fn send_mouse_wheel_input(delta: i32, horizontal: bool) {
        let flags = if horizontal {
            MOUSEEVENTF_HWHEEL
        } else {
            MOUSEEVENTF_WHEEL
        };
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: 0,
                    dy: 0,
                    mouseData: delta as u32,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: HAWK_INJECT_TAG,
                },
            },
        };
        unsafe {
            let _ = SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
        }
    }

    pub fn send_keyboard_input(vk: u16, scan: u16, down: bool, extended: bool) {
        if vk == 0 && scan == 0 {
            return;
        }
        let mut flags = KEYBD_EVENT_FLAGS(0);
        let use_vk = if vk == 0 || scan != 0 {
            flags |= KEYEVENTF_SCANCODE;
            VIRTUAL_KEY(0)
        } else {
            VIRTUAL_KEY(vk)
        };
        if extended {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        if !down {
            flags |= KEYEVENTF_KEYUP;
        }

        let input = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: use_vk,
                    wScan: scan,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: HAWK_INJECT_TAG,
                },
            },
        };
        unsafe { SendInput(&[input], std::mem::size_of::<INPUT>() as i32) };
    }
}

#[cfg(target_os = "linux")]
mod os_inject {
    use crate::kvm::linux_input;

    #[allow(dead_code)]
    pub const HAWK_INJECT_TAG: usize = 0x4841_574B;

    pub fn get_cursor_pos() -> Option<(i32, i32)> {
        linux_input::get_cursor_pos()
    }

    pub fn set_cursor_pos(x: i32, y: i32) {
        linux_input::set_cursor_pos(x, y);
    }

    pub fn uses_relative_move_backend() -> bool {
        linux_input::uses_relative_move_backend()
    }

    pub fn inject_rel_move(dx: i32, dy: i32) {
        linux_input::inject_rel_move(dx, dy);
    }

    pub fn send_mouse_button_input(button: &str, down: bool) {
        linux_input::inject_mouse_button(button, down);
    }

    pub fn send_mouse_wheel_input(delta: i32, horizontal: bool) {
        linux_input::inject_mouse_wheel(delta, horizontal);
    }

    pub fn send_keyboard_input(vk: u16, scan: u16, down: bool, extended: bool) {
        linux_input::inject_key(vk, scan, down, extended);
    }
}

#[cfg(windows)]
pub use os_inject::HAWK_INJECT_TAG;
use os_inject::{
    get_cursor_pos, inject_rel_move, send_keyboard_input, send_mouse_button_input,
    send_mouse_wheel_input, set_cursor_pos, uses_relative_move_backend,
};

const ENTRY_EDGE_INSET_PX: i32 = 24;
const RETURN_EDGE_GRACE_MS: i64 = 180;
const OWNER_QUIET_MS: i64 = 1500;

static CONTROLLED_ACTIVE: AtomicBool = AtomicBool::new(false);
static REMOTE_X: AtomicI32 = AtomicI32::new(0);
static REMOTE_Y: AtomicI32 = AtomicI32::new(0);
static REMOTE_BUTTONS_MASK: AtomicU32 = AtomicU32::new(0);
static SCREEN_BUTTONS_MASK: AtomicU32 = AtomicU32::new(0);
static WARPING_CURSOR: AtomicBool = AtomicBool::new(false);
static ENTERED_AT_MS: AtomicI64 = AtomicI64::new(0);
static HELD_KEYS: OnceLock<Mutex<HashSet<(u16, u16, bool)>>> = OnceLock::new();

fn held_keys_mutex() -> &'static Mutex<HashSet<(u16, u16, bool)>> {
    HELD_KEYS.get_or_init(|| Mutex::new(HashSet::new()))
}

pub fn is_controlled_active() -> bool {
    CONTROLLED_ACTIVE.load(Ordering::SeqCst)
}

#[cfg(windows)]
pub fn is_remote_dragging() -> bool {
    CONTROLLED_ACTIVE.load(Ordering::SeqCst) && REMOTE_BUTTONS_MASK.load(Ordering::SeqCst) != 0
}

/// Until when (ms) the owner of this PC is using their own mouse or keyboard: the other PC's moves,
/// clicks, wheel, and keys are discarded and resume from the owner's current cursor after `OWNER_QUIET_MS`.
static OWNER_ACTIVE_UNTIL: AtomicI64 = AtomicI64::new(0);
static OWNER_PAUSED: AtomicBool = AtomicBool::new(false);
static PAUSE_WATCHER_GEN: AtomicU64 = AtomicU64::new(0);
static LAST_RELEASE_HINT_MS: AtomicI64 = AtomicI64::new(0);
static LAST_STOP_MS: AtomicI64 = AtomicI64::new(0);

/// True while the other PC drives this one (through the edge or "Ver tela" with Controlar).
pub fn is_being_controlled() -> bool {
    CONTROLLED_ACTIVE.load(Ordering::Relaxed) || screen::is_viewed_controlling()
}

/// Called from the hooks on the owner's own input. Returns true when owner pause should activate/refresh.
pub fn mark_owner_input() -> bool {
    let now = crate::core::now_ms();
    let prev = OWNER_ACTIVE_UNTIL.swap(now + OWNER_QUIET_MS, Ordering::Relaxed);
    prev < now || !OWNER_PAUSED.load(Ordering::Relaxed)
}

fn owner_active() -> bool {
    crate::core::now_ms() < OWNER_ACTIVE_UNTIL.load(Ordering::Relaxed)
}

fn finish_owner_pause() {
    if !OWNER_PAUSED.swap(false, Ordering::SeqCst) {
        return;
    }
    let (cx, cy) = get_cursor_pos()
        .unwrap_or_else(|| (REMOTE_X.load(Ordering::SeqCst), REMOTE_Y.load(Ordering::SeqCst)));
    REMOTE_X.store(cx, Ordering::SeqCst);
    REMOTE_Y.store(cy, Ordering::SeqCst);
    crate::kvm::diag_log(&format!("owner pause: ended (resuming at {cx}, {cy})"));
    if CONTROLLED_ACTIVE.load(Ordering::Relaxed) {
        link::send_high_json(&json!({ "type": "owner-pause", "paused": false }));
    }
}

fn check_owner_active_and_resume() -> bool {
    if owner_active() {
        return true;
    }
    if OWNER_PAUSED.load(Ordering::Relaxed) {
        finish_owner_pause();
    }
    false
}

/// The owner moved/clicked/typed: release whatever the remote PC was holding and discard remote input
/// until `OWNER_QUIET_MS` passes with no owner activity.
pub fn on_owner_input() {
    let mask = SCREEN_BUTTONS_MASK.swap(0, Ordering::SeqCst) | REMOTE_BUTTONS_MASK.swap(0, Ordering::SeqCst);
    release_button_mask(mask);
    let keys: Vec<(u16, u16, bool)> = held_keys_mutex().lock().unwrap().drain().collect();
    for (vk, scan, ext) in keys {
        send_keyboard_input(vk, scan, false, ext);
    }

    let first = !OWNER_PAUSED.swap(true, Ordering::SeqCst);
    if first {
        crate::kvm::diag_log("owner pause: started (1500ms)");
        if CONTROLLED_ACTIVE.load(Ordering::Relaxed) {
            link::send_high_json(&json!({ "type": "owner-pause", "paused": true }));
        }
        let gen = PAUSE_WATCHER_GEN.fetch_add(1, Ordering::SeqCst) + 1;
        std::thread::spawn(move || {
            while PAUSE_WATCHER_GEN.load(Ordering::SeqCst) == gen && is_being_controlled() {
                if !owner_active() {
                    finish_owner_pause();
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(80));
            }
        });
    }
}

/// The other PC sends input as if it controlled this one, but this PC is not controlled: tell it to let go,
/// so its mouse and keyboard are not stuck sending here (at most twice a second).
fn hint_release() {
    let now = crate::core::now_ms();
    // Right after control ended here, moves still in flight are normal: not a stuck PC
    if now - LAST_STOP_MS.load(Ordering::Relaxed) < 1500 {
        return;
    }
    if now - LAST_RELEASE_HINT_MS.load(Ordering::Relaxed) >= 500 {
        LAST_RELEASE_HINT_MS.store(now, Ordering::Relaxed);
        link::send_high_json(&json!({ "type": "release" }));
    }
}

#[cfg(windows)]
pub fn is_warping_cursor() -> bool {
    WARPING_CURSOR.load(Ordering::SeqCst)
}

/// Lock-free ring of recent `SetCursorPos` targets + timestamps so async `WM_MOUSEMOVE` deliveries
/// (including +/-3 px multi-DPI rounding) are never mistaken for local owner input.
static RECENT_WARPS: [AtomicU64; 32] = [const { AtomicU64::new(0) }; 32];
static RECENT_WARP_NEXT: AtomicU32 = AtomicU32::new(0);

fn pack_warp(x: i32, y: i32, now_ms: i64) -> u64 {
    let ux = ((x + 524_288).clamp(0, 0xF_FFFF)) as u64;
    let uy = ((y + 524_288).clamp(0, 0xF_FFFF)) as u64;
    let ut = ((now_ms as u64) & 0xFF_FFFF).max(1);
    (ux << 44) | (uy << 24) | ut
}

pub fn is_recent_warp(x: i32, y: i32) -> bool {
    let now_t = (crate::core::now_ms() as u64) & 0xFF_FFFF;
    RECENT_WARPS.iter().any(|w| {
        let v = w.load(Ordering::Relaxed);
        if v == 0 {
            return false;
        }
        let ut = v & 0xFF_FFFF;
        let age = now_t.wrapping_sub(ut) & 0xFF_FFFF;
        if age > 250 {
            return false;
        }
        let wx = ((v >> 44) & 0xF_FFFF) as i32 - 524_288;
        let wy = ((v >> 24) & 0xF_FFFF) as i32 - 524_288;
        (wx - x).abs() <= 3 && (wy - y).abs() <= 3
    })
}

pub fn warp_cursor_pos(x: i32, y: i32) {
    let now = crate::core::now_ms();
    let i = RECENT_WARP_NEXT.fetch_add(1, Ordering::Relaxed) as usize % RECENT_WARPS.len();
    RECENT_WARPS[i].store(pack_warp(x, y, now), Ordering::Relaxed);
    WARPING_CURSOR.store(true, Ordering::SeqCst);
    set_cursor_pos(x, y);
    WARPING_CURSOR.store(false, Ordering::SeqCst);
    crate::kvm::capture::sync_prev_pos(x, y);
}

fn button_bit(button: &str) -> Option<u32> {
    match button {
        "left" => Some(0x01),
        "right" => Some(0x02),
        "middle" => Some(0x04),
        "x1" => Some(0x08),
        "x2" => Some(0x10),
        _ => None,
    }
}

fn release_button_mask(mask: u32) {
    if mask == 0 {
        return;
    }
    for (bit, name) in [
        (0x01, "left"),
        (0x02, "right"),
        (0x04, "middle"),
        (0x08, "x1"),
        (0x10, "x2"),
    ] {
        if (mask & bit) != 0 {
            send_mouse_button_input(name, false);
        }
    }
}

pub fn handle_remote_enter(pos: f64, peer_id: &str, _peer_name: &str) {
    if crate::kvm::capture::is_controlling_remote() {
        let (my_id, _) = store::pc_identity();
        if my_id.as_str() <= peer_id {
            // Deterministic tie-break: smaller pcId stays Controlling; our in-flight `enter` flips peer.
            crate::kvm::diag_log(&format!(
                "ignored simultaneous enter from {peer_id} (tie-break winner)"
            ));
            return;
        }
        crate::kvm::diag_log(&format!(
            "yielding local control on simultaneous enter from {peer_id} (tie-break)"
        ));
        crate::kvm::capture::abort_local_control_for_remote_enter("tie-break");
    }

    crate::kvm::capture::ensure_cursors_visible("enter");

    let snap = store::snapshot();
    let mon = monitors::resolve_edge_monitor(&snap.edge);
    let (entry_x, entry_y) = monitors::entry_point_for_edge(&mon, &snap.edge.side, pos, ENTRY_EDGE_INSET_PX);

    OWNER_PAUSED.store(false, Ordering::SeqCst);
    OWNER_ACTIVE_UNTIL.store(0, Ordering::SeqCst);
    PAUSE_WATCHER_GEN.fetch_add(1, Ordering::SeqCst);
    ENTERED_AT_MS.store(crate::core::now_ms(), Ordering::SeqCst);

    REMOTE_X.store(entry_x, Ordering::SeqCst);
    REMOTE_Y.store(entry_y, Ordering::SeqCst);
    REMOTE_BUTTONS_MASK.store(0, Ordering::SeqCst);
    CONTROLLED_ACTIVE.store(true, Ordering::SeqCst);

    warp_cursor_pos(entry_x, entry_y);
    link::set_control_role_reason(ControlRole::Controlled, "enter");
}

pub fn handle_remote_move(dx: i32, dy: i32) {
    if dx == 0 && dy == 0 {
        return;
    }
    if !CONTROLLED_ACTIVE.load(Ordering::SeqCst) {
        hint_release();
        return;
    }

    let edge = store::edge_config();
    let btn_mask = REMOTE_BUTTONS_MASK.load(Ordering::SeqCst);
    let grace_elapsed =
        crate::core::now_ms() - ENTERED_AT_MS.load(Ordering::Relaxed) >= RETURN_EDGE_GRACE_MS;

    if check_owner_active_and_resume() {
        // Owner priority pause: discard remote motion, except return-to-edge still fires if B's cursor is at the edge.
        if btn_mask == 0 && grace_elapsed {
            if let Some((px, py)) = get_cursor_pos() {
                let edge_mon = monitors::resolve_edge_monitor(&edge);
                if let Some(ratio) = monitors::check_edge_hit(
                    &edge_mon,
                    &edge.side,
                    px.saturating_add(dx),
                    py.saturating_add(dy),
                    dx,
                    dy,
                ) {
                    stop_controlled_session_reason("leave");
                    link::send_high_json(&json!({
                        "type": "leave",
                        "pos": ratio,
                    }));
                }
            }
        }
        return;
    }

    let prev_x = REMOTE_X.load(Ordering::SeqCst);
    let prev_y = REMOTE_Y.load(Ordering::SeqCst);
    let raw_nx = prev_x.saturating_add(dx);
    let raw_ny = prev_y.saturating_add(dy);

    if btn_mask == 0 && grace_elapsed {
        let edge_mon = monitors::resolve_edge_monitor(&edge);
        if let Some(ratio) =
            monitors::check_edge_hit(&edge_mon, &edge.side, raw_nx, raw_ny, dx, dy)
        {
            stop_controlled_session_reason("leave");
            link::send_high_json(&json!({
                "type": "leave",
                "pos": ratio,
            }));
            return;
        }
    }

    let (nx, ny) = monitors::clamp_to_monitors(raw_nx, raw_ny);
    REMOTE_X.store(nx, Ordering::SeqCst);
    REMOTE_Y.store(ny, Ordering::SeqCst);
    if uses_relative_move_backend() {
        inject_rel_move(dx, dy);
    } else {
        warp_cursor_pos(nx, ny);
    }

    // Show the 6px edge catcher when the remote user is dragging with the left button near our return edge
    #[cfg(windows)]
    dragdrop::update_catcher_for_cursor(nx, ny, (btn_mask & 0x01) != 0);
}

/// Moves the local cursor directly to proportional `(nx, ny)` inside the viewed monitor.
pub fn handle_screen_abs_move(mon: &monitors::MonitorInfo, nx: f64, ny: f64) {
    if check_owner_active_and_resume() {
        return;
    }
    let rx = nx.clamp(0.0, 1.0);
    let ry = ny.clamp(0.0, 1.0);
    let max_x = mon.x + (mon.width - 1).max(0);
    let max_y = mon.y + (mon.height - 1).max(0);
    let (prev_x, prev_y) = (REMOTE_X.load(Ordering::SeqCst), REMOTE_Y.load(Ordering::SeqCst));
    let px = (mon.x + ((mon.width - 1).max(0) as f64 * rx).round() as i32).clamp(mon.x, max_x);
    let py = (mon.y + ((mon.height - 1).max(0) as f64 * ry).round() as i32).clamp(mon.y, max_y);
    REMOTE_X.store(px, Ordering::SeqCst);
    REMOTE_Y.store(py, Ordering::SeqCst);
    if uses_relative_move_backend() {
        let dx = px - prev_x;
        let dy = py - prev_y;
        if dx != 0 || dy != 0 {
            inject_rel_move(dx, dy);
        }
        set_cursor_pos(px, py);
    } else {
        warp_cursor_pos(px, py);
    }
}

pub fn handle_remote_button(button: &str, down: bool) {
    let Some(bit) = button_bit(button) else { return };

    if check_owner_active_and_resume() {
        return;
    }

    if !CONTROLLED_ACTIVE.load(Ordering::SeqCst) {
        if screen::is_viewed_control_allowed() {
            if down {
                SCREEN_BUTTONS_MASK.fetch_or(bit, Ordering::SeqCst);
            } else {
                SCREEN_BUTTONS_MASK.fetch_and(!bit, Ordering::SeqCst);
            }
            send_mouse_button_input(button, down);
        }
        return;
    }

    let prev_mask = REMOTE_BUTTONS_MASK.load(Ordering::SeqCst);
    let next_mask = if down { prev_mask | bit } else { prev_mask & !bit };
    REMOTE_BUTTONS_MASK.store(next_mask, Ordering::SeqCst);

    let rx = REMOTE_X.load(Ordering::SeqCst);
    let ry = REMOTE_Y.load(Ordering::SeqCst);
    warp_cursor_pos(rx, ry);
    send_mouse_button_input(button, down);

    if !down && (next_mask & 0x01) == 0 {
        dragdrop::hide_catcher();
    }
}

#[cfg_attr(target_os = "linux", allow(dead_code))]
pub fn begin_remote_file_drag_at(entry_x: i32, entry_y: i32) {
    REMOTE_X.store(entry_x, Ordering::SeqCst);
    REMOTE_Y.store(entry_y, Ordering::SeqCst);
    REMOTE_BUTTONS_MASK.fetch_or(0x01, Ordering::SeqCst);
    warp_cursor_pos(entry_x, entry_y);
    send_mouse_button_input("left", true);
}

#[cfg_attr(target_os = "linux", allow(dead_code))]
pub fn ensure_left_button_released() {
    let prev = REMOTE_BUTTONS_MASK.fetch_and(!0x01, Ordering::SeqCst);
    if (prev & 0x01) != 0 {
        send_mouse_button_input("left", false);
    }
}

pub fn handle_remote_wheel(delta: i32, horizontal: bool) {
    if delta == 0 || check_owner_active_and_resume() {
        return;
    }

    if !CONTROLLED_ACTIVE.load(Ordering::SeqCst) {
        if screen::is_viewed_control_allowed() {
            send_mouse_wheel_input(delta, horizontal);
        }
        return;
    }

    let rx = REMOTE_X.load(Ordering::SeqCst);
    let ry = REMOTE_Y.load(Ordering::SeqCst);
    warp_cursor_pos(rx, ry);
    send_mouse_wheel_input(delta, horizontal);
}

pub fn handle_remote_key(vk: u16, scan: u16, down: bool, extended: bool) {
    if !CONTROLLED_ACTIVE.load(Ordering::SeqCst) && !screen::is_viewed_control_allowed() {
        hint_release();
        return;
    }

    {
        let mut held = held_keys_mutex().lock().unwrap();
        if check_owner_active_and_resume() {
            return;
        }
        if down {
            held.insert((vk, scan, extended));
        } else {
            held.retain(|&(k_vk, k_scan, k_ext)| {
                !((vk != 0 && k_vk == vk) || (scan != 0 && k_scan == scan && k_ext == extended))
            });
        }
    }

    send_keyboard_input(vk, scan, down, extended);
}

/// Releases buttons and keys held via remote screen control when the viewing session ends.
pub fn release_screen_inputs() {
    let mask = SCREEN_BUTTONS_MASK.swap(0, Ordering::SeqCst);
    release_button_mask(mask);

    if !CONTROLLED_ACTIVE.load(Ordering::SeqCst) {
        let keys: Vec<(u16, u16, bool)> = {
            let mut guard = held_keys_mutex().lock().unwrap();
            let list = guard.iter().copied().collect();
            guard.clear();
            list
        };
        for (vk, scan, ext) in keys {
            send_keyboard_input(vk, scan, false, ext);
        }
    }
}

pub fn trigger_emergency_release_on_receiver() {
    if CONTROLLED_ACTIVE.load(Ordering::SeqCst) {
        stop_controlled_session_reason("Ctrl+Alt+Esc");
        link::send_high_json(&json!({ "type": "release" }));
    }
}

pub fn on_remote_release() {
    stop_controlled_session_reason("release");
}

pub fn on_link_lost() {
    stop_controlled_session_reason("queda");
    release_screen_inputs();
}

pub fn stop_controlled_session() {
    stop_controlled_session_reason("stop");
}

fn stop_controlled_session_reason(reason: &str) {
    let was_active = CONTROLLED_ACTIVE.swap(false, Ordering::SeqCst);
    OWNER_PAUSED.store(false, Ordering::SeqCst);
    OWNER_ACTIVE_UNTIL.store(0, Ordering::SeqCst);
    PAUSE_WATCHER_GEN.fetch_add(1, Ordering::SeqCst);

    if was_active {
        LAST_STOP_MS.store(crate::core::now_ms(), Ordering::Relaxed);
        crate::kvm::capture::arm_return_cooldown(250);
        if let Some((px, py)) = get_cursor_pos() {
            crate::kvm::capture::sync_prev_pos(px, py);
        }
    }
    dragdrop::hide_catcher();

    let mask = REMOTE_BUTTONS_MASK.swap(0, Ordering::SeqCst);
    release_button_mask(mask);

    // Release any held keyboard keys
    let keys: Vec<(u16, u16, bool)> = {
        let mut guard = held_keys_mutex().lock().unwrap();
        let list = guard.iter().copied().collect();
        guard.clear();
        list
    };
    for (vk, scan, ext) in keys {
        send_keyboard_input(vk, scan, false, ext);
    }

    if was_active {
        link::set_control_role_reason(ControlRole::Idle, reason);
    }
}
