//! Local mouse and keyboard capture (`WH_MOUSE_LL`/`WH_KEYBOARD_LL` on Windows;
//! X11 XInput2/Grab/XFixes, Wayland InputCapture+EIS, or opt-in evdev compat on Linux).
//! Detects edge crossing, swallows local input while controlling the remote PC, forwards relative `(dx, dy)`
//! and scan-code keyboard events, hides/clips the local cursor, and handles `Ctrl+Alt+Esc` emergency release.

use crate::kvm::dragdrop;
#[cfg(windows)]
use crate::kvm::dragdrop::HAWK_CATCHER_LUP_TAG;
#[cfg(windows)]
use crate::kvm::inject::HAWK_INJECT_TAG;
use crate::kvm::link::{self, ControlRole};
use crate::kvm::{inject, monitors, store};
use serde_json::json;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, AtomicU32, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Mutex, OnceLock};
#[cfg(windows)]
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
#[cfg(windows)]
use windows::Win32::System::Threading::GetCurrentThreadId;
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, ClipCursor, CreateCursor, DestroyCursor, DispatchMessageW, GetCursorPos,
    GetMessageW, PostThreadMessageW, SetCursorPos, SetSystemCursor, SetWindowsHookExW,
    SystemParametersInfoW, TranslateMessage, UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT,
    LLKHF_EXTENDED, LLKHF_INJECTED, LLMHF_INJECTED, MSLLHOOKSTRUCT, MSG, OCR_HAND, OCR_IBEAM,
    OCR_NORMAL, SPI_SETCURSORS, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WH_KEYBOARD_LL, WH_MOUSE_LL,
    WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP,
    WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP,
    WM_SYSKEYDOWN, WM_SYSKEYUP, WM_XBUTTONDOWN, WM_XBUTTONUP,
};

enum HookEvent {
    EnterRemote { pos: f64, anchor_x: i32, anchor_y: i32 },
    Move { dx: i32, dy: i32 },
    Button { button: &'static str, down: bool },
    Wheel { delta: i32, horizontal: bool },
    Key { vk: u16, scan: u16, down: bool, extended: bool },
    #[cfg(windows)]
    UpdateCatcher { x: i32, y: i32, left_down: bool },
    #[cfg(windows)]
    CancelDrag,
    EmergencyRelease,
    /// A key typed while the "Ver tela" window is in front with Controlar on: it goes to the viewed PC.
    #[cfg(windows)]
    ViewerKey { vk: u16, scan: u16, down: bool, extended: bool },
    /// Ctrl+Alt+Esc in the "Ver tela" window: turn Controlar off.
    ViewerControlOff,
    /// The owner of this PC used its own mouse or keyboard while the other PC controls it: the owner wins.
    OwnerInput,
    /// This PC still held the other PC's control but the link is gone: give the mouse and keyboard back.
    LostSession,
}

#[cfg(windows)]
static HOOK_THREAD_ID: AtomicU32 = AtomicU32::new(0);
static CONTROLLING_REMOTE: AtomicBool = AtomicBool::new(false);
static CURSOR_HIDDEN: AtomicBool = AtomicBool::new(false);

/// Half the side of the box the local cursor is held in while it controls the other PC (see `engage_local_cursor_trap`).
#[cfg(windows)]
const CLIP_HALF: i32 = 300;
/// On once the cursor sits on the anchor: until then the hook's position is still at the edge it crossed, and
/// `pt - anchor` would send half a screen of movement (the cursor jumped on the other PC, or bounced right back).
static TRAP_READY: AtomicBool = AtomicBool::new(false);

static ANCHOR_X: AtomicI32 = AtomicI32::new(500);
static ANCHOR_Y: AtomicI32 = AtomicI32::new(500);
static EXIT_X: AtomicI32 = AtomicI32::new(500);
static EXIT_Y: AtomicI32 = AtomicI32::new(500);
static PREV_X: AtomicI32 = AtomicI32::new(-99999);
static PREV_Y: AtomicI32 = AtomicI32::new(-99999);

static LOCAL_BUTTONS_MASK: AtomicU32 = AtomicU32::new(0);
static CTRL_DOWN: AtomicBool = AtomicBool::new(false);
static ALT_DOWN: AtomicBool = AtomicBool::new(false);
static RETURN_COOLDOWN_UNTIL_MS: AtomicI64 = AtomicI64::new(0);

// Cached edge monitor geometry for lock-free <1ms hook evaluation
static EDGE_MON_X: AtomicI32 = AtomicI32::new(0);
static EDGE_MON_Y: AtomicI32 = AtomicI32::new(0);
static EDGE_MON_W: AtomicI32 = AtomicI32::new(1920);
static EDGE_MON_H: AtomicI32 = AtomicI32::new(1080);
// 0 = right, 1 = left, 2 = top, 3 = bottom
static EDGE_SIDE_CODE: AtomicI32 = AtomicI32::new(0);

/// Keys that went down to the viewed PC through "Ver tela" (by virtual key), so their key-up follows them there.
#[cfg(windows)]
static VIEWER_HELD: [AtomicU32; 256] = [const { AtomicU32::new(0) }; 256];
/// Keys whose key-down went to the other PC while controlling it. Only their key-up is kept from this PC: a key
/// already held here when control began (Ctrl, Alt...) must get its key-up here, or Windows keeps it pressed and
/// every key typed afterwards turns into a shortcut.
#[cfg(windows)]
static SENT_HELD: [AtomicU32; 256] = [const { AtomicU32::new(0) }; 256];

static EVENT_TX: OnceLock<Mutex<Option<Sender<HookEvent>>>> = OnceLock::new();

fn tx_mutex() -> &'static Mutex<Option<Sender<HookEvent>>> {
    EVENT_TX.get_or_init(|| Mutex::new(None))
}

fn send_event(ev: HookEvent) {
    if let Some(tx) = tx_mutex().lock().unwrap().as_ref() {
        let _ = tx.send(ev);
    }
}

pub fn refresh_cached_edge() {
    let snap = store::snapshot();
    let mon = monitors::resolve_edge_monitor(&snap.edge);
    EDGE_MON_X.store(mon.x, Ordering::SeqCst);
    EDGE_MON_Y.store(mon.y, Ordering::SeqCst);
    EDGE_MON_W.store(mon.width.max(1), Ordering::SeqCst);
    EDGE_MON_H.store(mon.height.max(1), Ordering::SeqCst);
    let code = match snap.edge.side.as_str() {
        "left" => 1,
        "top" => 2,
        "bottom" => 3,
        _ => 0,
    };
    EDGE_SIDE_CODE.store(code, Ordering::SeqCst);
}

pub fn start() {
    refresh_cached_edge();
    if is_capture_started() {
        return;
    }

    let (tx, rx) = channel::<HookEvent>();
    *tx_mutex().lock().unwrap() = Some(tx);

    // Worker thread that processes hook/portal/X11 events cleanly
    std::thread::spawn(move || {
        while let Ok(ev) = rx.recv() {
            match ev {
                HookEvent::EnterRemote {
                    pos,
                    anchor_x,
                    anchor_y,
                } => {
                    if !CONTROLLING_REMOTE.load(Ordering::SeqCst)
                        || inject::is_controlled_active()
                        || !link::has_session()
                    {
                        CONTROLLING_REMOTE.store(false, Ordering::SeqCst);
                        TRAP_READY.store(false, Ordering::SeqCst);
                        os_ungrab_trap();
                        ensure_cursors_visible("stale-enter-remote");
                        continue;
                    }
                    engage_local_cursor_trap(anchor_x, anchor_y);
                    link::set_control_role_reason(ControlRole::Controlling, "borda");
                    link::send_high_json(&json!({
                        "type": "enter",
                        "pos": pos,
                    }));
                }
                HookEvent::Move { dx, dy } => {
                    if CONTROLLING_REMOTE.load(Ordering::SeqCst) {
                        link::send_mouse_move(dx, dy);
                    }
                }
                HookEvent::Button { button, down } => {
                    if CONTROLLING_REMOTE.load(Ordering::SeqCst) {
                        link::send_high_json(&json!({
                            "type": "button",
                            "button": button,
                            "down": down,
                        }));
                    }
                }
                HookEvent::Wheel { delta, horizontal } => {
                    if CONTROLLING_REMOTE.load(Ordering::SeqCst) {
                        link::send_high_json(&json!({
                            "type": "wheel",
                            "delta": delta,
                            "horizontal": horizontal,
                        }));
                    }
                }
                HookEvent::Key {
                    vk,
                    scan,
                    down,
                    extended,
                } => {
                    let ctl = CONTROLLING_REMOTE.load(Ordering::SeqCst);
                    if ctl {
                        link::send_high_json(&json!({
                            "type": "key",
                            "vk": vk,
                            "scan": scan,
                            "down": down,
                            "extended": extended,
                        }));
                    }
                }
                #[cfg(windows)]
                HookEvent::UpdateCatcher { x, y, left_down } => {
                    dragdrop::update_catcher_for_cursor(x, y, left_down);
                }
                #[cfg(windows)]
                HookEvent::CancelDrag => {
                    dragdrop::cancel_active_drag(true);
                }
                HookEvent::EmergencyRelease => {
                    dragdrop::cancel_active_drag(true);
                    release_local_control_reason(None, "Ctrl+Alt+Esc");
                    inject::trigger_emergency_release_on_receiver();
                    link::send_high_json(&json!({ "type": "release" }));
                }
                #[cfg(windows)]
                HookEvent::ViewerKey { vk, scan, down, extended } => {
                    crate::kvm::screen::send_viewer_key(vk, scan, down, extended);
                }
                HookEvent::ViewerControlOff => {
                    crate::kvm::screen::viewer_control_off_by_hotkey();
                }
                HookEvent::OwnerInput => {
                    inject::on_owner_input();
                }
                HookEvent::LostSession => {
                    release_local_control_reason(None, "queda");
                }
            }
        }
    });

    os_start_capture();
}

pub fn stop() {
    release_local_control_reason(None, "shutdown");
    os_stop_capture();
    *tx_mutex().lock().unwrap() = None;
}

pub fn is_controlling_remote() -> bool {
    CONTROLLING_REMOTE.load(Ordering::SeqCst)
}

pub fn arm_return_cooldown(ms: i64) {
    let target = crate::core::now_ms() + ms;
    let _ = RETURN_COOLDOWN_UNTIL_MS.fetch_max(target, Ordering::SeqCst);
}

pub fn sync_prev_pos(x: i32, y: i32) {
    PREV_X.store(x, Ordering::SeqCst);
    PREV_Y.store(y, Ordering::SeqCst);
}

pub fn ensure_cursors_visible(reason: &str) {
    if CURSOR_HIDDEN.swap(false, Ordering::SeqCst) {
        os_show_cursors();
        crate::kvm::diag_log(&format!("cursors: restored ({reason})"));
    }
}

pub fn abort_local_control_for_remote_enter(reason: &str) {
    release_local_control_reason(None, reason);
}

/// Called when the remote PC sends `leave { pos }` because our cursor came back across its edge.
pub fn handle_remote_leave(pos: f64) {
    let snap = store::snapshot();
    let mon = monitors::resolve_edge_monitor(&snap.edge);
    let return_pt = monitors::entry_point_for_edge(&mon, &snap.edge.side, pos, 16);
    release_local_control_reason(Some(return_pt), "leave");
}

pub fn on_remote_release() {
    release_local_control_reason(None, "release");
}

pub fn on_link_lost() {
    release_local_control_reason(None, "queda");
}

pub fn release_local_control(restore_at: Option<(i32, i32)>) {
    release_local_control_reason(restore_at, "release");
}

pub fn release_local_control_reason(restore_at: Option<(i32, i32)>, reason: &str) {
    let was_controlling = CONTROLLING_REMOTE.swap(false, Ordering::SeqCst)
        || link::control_role() == ControlRole::Controlling;
    TRAP_READY.store(false, Ordering::SeqCst);
    LOCAL_BUTTONS_MASK.store(0, Ordering::SeqCst);
    arm_return_cooldown(250);
    dragdrop::hide_catcher();

    os_ungrab_trap();
    ensure_cursors_visible(reason);

    if was_controlling {
        let (rx, ry) = restore_at.unwrap_or_else(|| {
            (
                EXIT_X.load(Ordering::SeqCst),
                EXIT_Y.load(Ordering::SeqCst),
            )
        });
        sync_prev_pos(rx, ry);
        inject::warp_cursor_pos(rx, ry);
        link::set_control_role_reason(ControlRole::Idle, reason);
    }
}

/// Called by `dragdrop.rs` after the edge catcher accepted a file drag (`CF_HDROP`) and released the local OLE loop.
/// Transitions this PC into controlling the remote PC while the user's physical left mouse button remains held.
#[cfg(windows)]
pub fn engage_control_from_drag_catcher(pos: f64) {
    if crate::kvm::screen::is_edge_suspended() || inject::is_controlled_active() {
        return;
    }
    let snap = store::snapshot();
    let mon = monitors::resolve_edge_monitor(&snap.edge);
    let ax = mon.x + mon.width.max(1) / 2;
    let ay = mon.y + mon.height.max(1) / 2;
    let (ex, ey) = monitors::entry_point_for_edge(&mon, &snap.edge.side, pos, 12);

    ANCHOR_X.store(ax, Ordering::SeqCst);
    ANCHOR_Y.store(ay, Ordering::SeqCst);
    EXIT_X.store(ex, Ordering::SeqCst);
    EXIT_Y.store(ey, Ordering::SeqCst);
    TRAP_READY.store(false, Ordering::SeqCst);
    CONTROLLING_REMOTE.store(true, Ordering::SeqCst);

    engage_local_cursor_trap(ax, ay);
    link::set_control_role_reason(ControlRole::Controlling, "borda-drag");
    link::send_high_json(&json!({
        "type": "enter",
        "pos": pos,
    }));
}

pub fn restore_system_cursors() {
    let was_hidden = CURSOR_HIDDEN.swap(false, Ordering::SeqCst);
    os_show_cursors();
    if was_hidden {
        crate::kvm::diag_log("cursors: restored");
    }
}

fn fast_check_edge_cross(x: i32, y: i32, dx: i32, dy: i32) -> Option<(f64, i32, i32, i32, i32)> {
    let mx = EDGE_MON_X.load(Ordering::Relaxed);
    let my = EDGE_MON_Y.load(Ordering::Relaxed);
    let mw = EDGE_MON_W.load(Ordering::Relaxed).max(1);
    let mh = EDGE_MON_H.load(Ordering::Relaxed).max(1);
    let side = EDGE_SIDE_CODE.load(Ordering::Relaxed);

    let left = mx;
    let right = mx + mw - 1;
    let top = my;
    let bottom = my + mh - 1;
    let ax = mx + mw / 2;
    let ay = my + mh / 2;

    match side {
        // right
        0 => {
            if dx > 0 && y >= top && y <= bottom && x >= right - 1 {
                let ratio = ((y - top) as f64 / (mh as f64)).clamp(0.0, 1.0);
                let ex = (right - 6).max(left);
                let ey = y.clamp(top + 2, (bottom - 2).max(top));
                return Some((ratio, ax, ay, ex, ey));
            }
        }
        // left
        1 => {
            if dx < 0 && y >= top && y <= bottom && x <= left + 1 {
                let ratio = ((y - top) as f64 / (mh as f64)).clamp(0.0, 1.0);
                let ex = (left + 6).min(right);
                let ey = y.clamp(top + 2, (bottom - 2).max(top));
                return Some((ratio, ax, ay, ex, ey));
            }
        }
        // top
        2 => {
            if dy < 0 && x >= left && x <= right && y <= top + 1 {
                let ratio = ((x - left) as f64 / (mw as f64)).clamp(0.0, 1.0);
                let ex = x.clamp(left + 2, (right - 2).max(left));
                let ey = (top + 6).min(bottom);
                return Some((ratio, ax, ay, ex, ey));
            }
        }
        // bottom
        3 => {
            if dy > 0 && x >= left && x <= right && y >= bottom - 1 {
                let ratio = ((x - left) as f64 / (mw as f64)).clamp(0.0, 1.0);
                let ex = x.clamp(left + 2, (right - 2).max(left));
                let ey = (bottom - 6).max(top);
                return Some((ratio, ax, ay, ex, ey));
            }
        }
        _ => {}
    }
    None
}

#[cfg(windows)]
mod win_capture {
    use super::*;

    pub fn is_capture_started() -> bool {
        HOOK_THREAD_ID.load(Ordering::SeqCst) != 0
    }

    pub fn os_start_capture() {
        std::thread::spawn(|| unsafe {
            let tid = GetCurrentThreadId();
            HOOK_THREAD_ID.store(tid, Ordering::SeqCst);

            let mut pt = POINT::default();
            if GetCursorPos(&mut pt).is_ok() {
                PREV_X.store(pt.x, Ordering::SeqCst);
                PREV_Y.store(pt.y, Ordering::SeqCst);
            }

            let mouse_hook = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_ll_proc), HINSTANCE::default(), 0);
            let kbd_hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_ll_proc), HINSTANCE::default(), 0);

            if mouse_hook.is_err() || kbd_hook.is_err() {
                if let Ok(h) = mouse_hook {
                    let _ = UnhookWindowsHookEx(h);
                }
                if let Ok(h) = kbd_hook {
                    let _ = UnhookWindowsHookEx(h);
                }
                HOOK_THREAD_ID.store(0, Ordering::SeqCst);
                crate::core::log_launch("kvm failed to install WH_MOUSE_LL / WH_KEYBOARD_LL hooks");
                return;
            }

            let mh = mouse_hook.unwrap();
            let kh = kbd_hook.unwrap();

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            let _ = UnhookWindowsHookEx(mh);
            let _ = UnhookWindowsHookEx(kh);
            HOOK_THREAD_ID.store(0, Ordering::SeqCst);
        });
    }

    pub fn os_stop_capture() {
        let tid = HOOK_THREAD_ID.swap(0, Ordering::SeqCst);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn engage_local_cursor_trap(anchor_x: i32, anchor_y: i32) {
        unsafe {
            // The hook swallows every move, so the cursor stays on the anchor; the clip only keeps it from leaving if a
            // move slips past the hook. It must be wide: Windows clips the position the hook sees too, and a 5x5 box
            // capped each move at 2 px (a fast swipe crawled, as if the mouse's DPI had dropped).
            let clip = RECT {
                left: anchor_x - CLIP_HALF,
                top: anchor_y - CLIP_HALF,
                right: anchor_x + CLIP_HALF + 1,
                bottom: anchor_y + CLIP_HALF + 1,
            };
            let _ = SetCursorPos(anchor_x, anchor_y);
            let _ = ClipCursor(Some(&clip));
        }
        TRAP_READY.store(true, Ordering::SeqCst);
        hide_system_cursors();
    }

    pub fn os_ungrab_trap() {
        unsafe {
            let _ = ClipCursor(None);
        }
    }

    fn hide_system_cursors() {
        if CURSOR_HIDDEN.swap(true, Ordering::SeqCst) {
            return;
        }
        crate::kvm::diag_log("cursors: hidden");
        unsafe {
            // 32x32 all-transparent cursor (AND mask = 0xFF, XOR mask = 0x00)
            let and_mask = [0xFFu8; 128];
            let xor_mask = [0x00u8; 128];
            for id in [OCR_NORMAL, OCR_IBEAM, OCR_HAND] {
                if let Ok(hcur) = CreateCursor(
                    HINSTANCE::default(),
                    0,
                    0,
                    32,
                    32,
                    and_mask.as_ptr() as *const _,
                    xor_mask.as_ptr() as *const _,
                ) {
                    if SetSystemCursor(hcur, id).is_err() {
                        let _ = DestroyCursor(hcur);
                    }
                }
            }
        }
    }

    pub fn os_show_cursors() {
        unsafe {
            let _ = SystemParametersInfoW(
                SPI_SETCURSORS,
                0,
                None,
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            );
        }
    }

unsafe extern "system" fn mouse_ll_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code < 0 {
        return CallNextHookEx(HHOOK::default(), code, wparam, lparam);
    }

    let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
    let msg = wparam.0 as u32;

    if info.dwExtraInfo == HAWK_CATCHER_LUP_TAG {
        return CallNextHookEx(HHOOK::default(), code, wparam, lparam);
    }

    // Ignore events injected by Hawk itself
    if info.dwExtraInfo == HAWK_INJECT_TAG
        || (info.flags & LLMHF_INJECTED) != 0
        || inject::is_warping_cursor()
    {
        if msg == WM_MOUSEMOVE {
            PREV_X.store(info.pt.x, Ordering::Relaxed);
            PREV_Y.store(info.pt.y, Ordering::Relaxed);
        }
        return CallNextHookEx(HHOOK::default(), code, wparam, lparam);
    }

    if CONTROLLING_REMOTE.load(Ordering::Relaxed) && !link::has_session() {
        // The link dropped while this PC was controlling the other one: never keep the mouse and keyboard swallowed.
        CONTROLLING_REMOTE.store(false, Ordering::SeqCst);
        send_event(HookEvent::LostSession);
        return CallNextHookEx(HHOOK::default(), code, wparam, lparam);
    }

    if CONTROLLING_REMOTE.load(Ordering::Relaxed) {
        match msg {
            WM_MOUSEMOVE => {
                if !TRAP_READY.load(Ordering::Relaxed) {
                    return LRESULT(1);
                }
                let ax = ANCHOR_X.load(Ordering::Relaxed);
                let ay = ANCHOR_Y.load(Ordering::Relaxed);
                let dx = info.pt.x - ax;
                let dy = info.pt.y - ay;
                if dx != 0 || dy != 0 {
                    send_event(HookEvent::Move { dx, dy });
                }
                return LRESULT(1);
            }
            WM_LBUTTONDOWN => {
                send_event(HookEvent::Button {
                    button: "left",
                    down: true,
                });
                return LRESULT(1);
            }
            WM_LBUTTONUP => {
                LOCAL_BUTTONS_MASK.fetch_and(!0x01, Ordering::Relaxed);
                send_event(HookEvent::Button {
                    button: "left",
                    down: false,
                });
                return LRESULT(1);
            }
            WM_RBUTTONDOWN => {
                send_event(HookEvent::Button {
                    button: "right",
                    down: true,
                });
                return LRESULT(1);
            }
            WM_RBUTTONUP => {
                send_event(HookEvent::Button {
                    button: "right",
                    down: false,
                });
                return LRESULT(1);
            }
            WM_MBUTTONDOWN => {
                send_event(HookEvent::Button {
                    button: "middle",
                    down: true,
                });
                return LRESULT(1);
            }
            WM_MBUTTONUP => {
                send_event(HookEvent::Button {
                    button: "middle",
                    down: false,
                });
                return LRESULT(1);
            }
            WM_XBUTTONDOWN | WM_XBUTTONUP => {
                let down = msg == WM_XBUTTONDOWN;
                let hi = (info.mouseData >> 16) & 0xFFFF;
                let btn = if hi == 1 { "x1" } else { "x2" };
                send_event(HookEvent::Button { button: btn, down });
                return LRESULT(1);
            }
            WM_MOUSEWHEEL => {
                let delta = ((info.mouseData >> 16) as i16) as i32;
                send_event(HookEvent::Wheel {
                    delta,
                    horizontal: false,
                });
                return LRESULT(1);
            }
            WM_MOUSEHWHEEL => {
                let delta = ((info.mouseData >> 16) as i16) as i32;
                send_event(HookEvent::Wheel {
                    delta,
                    horizontal: true,
                });
                return LRESULT(1);
            }
            _ => return LRESULT(1),
        }
    }

    // While the remote PC is dragging on this PC in simultaneous mode, ignore local mouse movement
    if msg == WM_MOUSEMOVE && inject::is_remote_dragging() {
        return LRESULT(1);
    }

    let is_recent_warp_move = msg == WM_MOUSEMOVE
        && inject::is_being_controlled()
        && inject::is_recent_warp(info.pt.x, info.pt.y);

    // The owner moving or clicking their own mouse takes priority over the other PC (Ver tela and the edge)
    if !CONTROLLING_REMOTE.load(Ordering::Relaxed)
        && inject::is_being_controlled()
        && (msg != WM_MOUSEMOVE || !is_recent_warp_move)
        && inject::mark_owner_input()
    {
        send_event(HookEvent::OwnerInput);
    }

    // Track local physical buttons so we never cross an edge with a button held down (Phase 1 rule)
    match msg {
        WM_LBUTTONDOWN => {
            LOCAL_BUTTONS_MASK.fetch_or(0x01, Ordering::Relaxed);
        }
        WM_LBUTTONUP => {
            LOCAL_BUTTONS_MASK.fetch_and(!0x01, Ordering::Relaxed);
            send_event(HookEvent::UpdateCatcher {
                x: info.pt.x,
                y: info.pt.y,
                left_down: false,
            });
        }
        WM_RBUTTONDOWN => {
            LOCAL_BUTTONS_MASK.fetch_or(0x02, Ordering::Relaxed);
        }
        WM_RBUTTONUP => {
            LOCAL_BUTTONS_MASK.fetch_and(!0x02, Ordering::Relaxed);
        }
        WM_MBUTTONDOWN => {
            LOCAL_BUTTONS_MASK.fetch_or(0x04, Ordering::Relaxed);
        }
        WM_MBUTTONUP => {
            LOCAL_BUTTONS_MASK.fetch_and(!0x04, Ordering::Relaxed);
        }
        WM_MOUSEMOVE => {
            let px = PREV_X.swap(info.pt.x, Ordering::Relaxed);
            let py = PREV_Y.swap(info.pt.y, Ordering::Relaxed);
            if px == -99999 || is_recent_warp_move {
                return CallNextHookEx(HHOOK::default(), code, wparam, lparam);
            }
            let dx = info.pt.x - px;
            let dy = info.pt.y - py;

            let btn_mask = LOCAL_BUTTONS_MASK.load(Ordering::Relaxed);
            if (btn_mask & 0x01) != 0 && !inject::is_controlled_active() {
                send_event(HookEvent::UpdateCatcher {
                    x: info.pt.x,
                    y: info.pt.y,
                    left_down: true,
                });
            }

            if btn_mask == 0
                && !CONTROLLING_REMOTE.load(Ordering::Relaxed)
                && !inject::is_controlled_active()
                && !crate::kvm::screen::is_edge_suspended()
                && link::has_session()
                && link::control_role() == ControlRole::Idle
                && crate::core::now_ms() >= RETURN_COOLDOWN_UNTIL_MS.load(Ordering::Relaxed)
            {
                if let Some((ratio, ax, ay, ex, ey)) =
                    fast_check_edge_cross(info.pt.x, info.pt.y, dx, dy)
                {
                    ANCHOR_X.store(ax, Ordering::SeqCst);
                    ANCHOR_Y.store(ay, Ordering::SeqCst);
                    EXIT_X.store(ex, Ordering::SeqCst);
                    EXIT_Y.store(ey, Ordering::SeqCst);
                    TRAP_READY.store(false, Ordering::SeqCst);
                    CONTROLLING_REMOTE.store(true, Ordering::SeqCst);
                    send_event(HookEvent::EnterRemote {
                        pos: ratio,
                        anchor_x: ax,
                        anchor_y: ay,
                    });
                    return LRESULT(1);
                }
            }
        }
        _ => {}
    }

    CallNextHookEx(HHOOK::default(), code, wparam, lparam)
}

unsafe extern "system" fn keyboard_ll_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code < 0 {
        return CallNextHookEx(HHOOK::default(), code, wparam, lparam);
    }

    let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
    if info.dwExtraInfo == HAWK_INJECT_TAG || (info.flags.0 & LLKHF_INJECTED.0) != 0 {
        return CallNextHookEx(HHOOK::default(), code, wparam, lparam);
    }

    let msg = wparam.0 as u32;
    let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
    let up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
    let vk = info.vkCode as u16;

    // Track Ctrl (0x11 / 0xA2 / 0xA3) and Alt (0x12 / 0xA4 / 0xA5)
    if vk == 0x11 || vk == 0xA2 || vk == 0xA3 {
        if down {
            CTRL_DOWN.store(true, Ordering::Relaxed);
        } else if up {
            CTRL_DOWN.store(false, Ordering::Relaxed);
        }
    } else if vk == 0x12 || vk == 0xA4 || vk == 0xA5 {
        if down {
            ALT_DOWN.store(true, Ordering::Relaxed);
        } else if up {
            ALT_DOWN.store(false, Ordering::Relaxed);
        }
    }

    // Emergency release shortcut: Ctrl + Alt + Esc (0x1B)
    if down && vk == 0x1B && CTRL_DOWN.load(Ordering::Relaxed) && ALT_DOWN.load(Ordering::Relaxed) {
        if CONTROLLING_REMOTE.swap(false, Ordering::SeqCst) || inject::is_controlled_active() {
            let _ = ClipCursor(None);
            send_event(HookEvent::EmergencyRelease);
            return LRESULT(1);
        }
    }

    // Pressing Esc during an active file drag cancels the drag on both sides
    if down && vk == 0x1B && (dragdrop::is_incoming_drag_active() || (LOCAL_BUTTONS_MASK.load(Ordering::Relaxed) & 0x01) != 0) {
        send_event(HookEvent::CancelDrag);
    }

    if CONTROLLING_REMOTE.load(Ordering::Relaxed) && !link::has_session() {
        CONTROLLING_REMOTE.store(false, Ordering::SeqCst);
        send_event(HookEvent::LostSession);
        return CallNextHookEx(HHOOK::default(), code, wparam, lparam);
    }

    // "Ver tela" with Controlar on and its window in front: every key (Windows, Alt+Tab...) goes to the other PC.
    // With the window in back, keys stay here; a key that went down there still sends its key-up there.
    if !CONTROLLING_REMOTE.load(Ordering::Relaxed) && (down || up) {
        let scan = info.scanCode as u16;
        let extended = (info.flags.0 & LLKHF_EXTENDED.0) != 0;
        let slot = (vk & 0xFF) as usize;
        if crate::kvm::screen::viewer_keys_active() {
            if down && vk == 0x1B && CTRL_DOWN.load(Ordering::Relaxed) && ALT_DOWN.load(Ordering::Relaxed) {
                send_event(HookEvent::ViewerControlOff);
                return LRESULT(1);
            }
            VIEWER_HELD[slot].store(if down { 1 } else { 0 }, Ordering::Relaxed);
            send_event(HookEvent::ViewerKey { vk, scan, down, extended });
            return LRESULT(1);
        }
        if up && VIEWER_HELD[slot].swap(0, Ordering::Relaxed) != 0 {
            send_event(HookEvent::ViewerKey { vk, scan, down: false, extended });
        }
    }

    // The owner typing on their own keyboard takes priority over the other PC
    if !CONTROLLING_REMOTE.load(Ordering::Relaxed) && inject::is_being_controlled() && inject::mark_owner_input() {
        send_event(HookEvent::OwnerInput);
    }

    let slot = (vk & 0xFF) as usize;
    if CONTROLLING_REMOTE.load(Ordering::Relaxed) {
        if up && SENT_HELD[slot].swap(0, Ordering::Relaxed) == 0 {
            // pressed here before control began: its key-up belongs to this PC
            return CallNextHookEx(HHOOK::default(), code, wparam, lparam);
        }
        if down || up {
            if down {
                SENT_HELD[slot].store(1, Ordering::Relaxed);
            }
            let scan = info.scanCode as u16;
            let extended = (info.flags.0 & LLKHF_EXTENDED.0) != 0;
            send_event(HookEvent::Key {
                vk,
                scan,
                down,
                extended,
            });
        }
        return LRESULT(1);
    }
    if up {
        // control ended while this key was held: the other PC already let it go; nothing to keep here
        SENT_HELD[slot].store(0, Ordering::Relaxed);
    }

    CallNextHookEx(HHOOK::default(), code, wparam, lparam)
}
} // mod win_capture

#[cfg(windows)]
use win_capture::{
    engage_local_cursor_trap, is_capture_started, os_show_cursors, os_start_capture,
    os_stop_capture, os_ungrab_trap,
};

#[cfg(target_os = "linux")]
mod linux_capture {
    use super::*;
    use crate::kvm::keycodes;
    use crate::kvm::linux_input::{self, LinuxBackend};
    use std::sync::atomic::AtomicU64;
    use std::time::Duration;

    static CAPTURE_RUNNING: AtomicBool = AtomicBool::new(false);
    static EVDEV_LOOP_ACTIVE: AtomicBool = AtomicBool::new(false);
    static CAPTURE_GEN: AtomicU64 = AtomicU64::new(1);
    static X11_GRAB_HELD: AtomicBool = AtomicBool::new(false);
    static WAYLAND_RELEASE_TX: OnceLock<Mutex<Option<tokio::sync::mpsc::UnboundedSender<Option<(f64, f64)>>>>> =
        OnceLock::new();

    fn wayland_rel_mutex() -> &'static Mutex<Option<tokio::sync::mpsc::UnboundedSender<Option<(f64, f64)>>>> {
        WAYLAND_RELEASE_TX.get_or_init(|| Mutex::new(None))
    }

    pub fn is_capture_started() -> bool {
        CAPTURE_RUNNING.load(Ordering::SeqCst)
    }

    pub fn os_start_capture() {
        if CAPTURE_RUNNING.swap(true, Ordering::SeqCst) {
            return;
        }
        let gen = CAPTURE_GEN.fetch_add(1, Ordering::SeqCst) + 1;
        std::thread::spawn(move || {
            let backend = linux_input::active_backend();
            crate::kvm::diag_log(&format!("linux capture started with backend={backend:?}"));
            match backend {
                LinuxBackend::CompatEvdev => run_evdev_compat_loop(gen),
                LinuxBackend::WaylandPortal => run_wayland_input_capture_loop(gen),
                LinuxBackend::X11 => run_x11_capture_loop(gen),
            }
            CAPTURE_RUNNING.store(false, Ordering::SeqCst);
        });
    }

    pub fn os_stop_capture() {
        CAPTURE_GEN.fetch_add(1, Ordering::SeqCst);
        CAPTURE_RUNNING.store(false, Ordering::SeqCst);
        os_ungrab_trap();
        os_show_cursors();
        if let Some(tx) = wayland_rel_mutex().lock().unwrap().take() {
            let _ = tx.send(None);
        }
        // Wait briefly so any open evdev device handles are ungrabbed and dropped synchronously.
        for _ in 0..15 {
            if !EVDEV_LOOP_ACTIVE.load(Ordering::SeqCst) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub fn engage_local_cursor_trap(anchor_x: i32, anchor_y: i32) {
        ANCHOR_X.store(anchor_x, Ordering::SeqCst);
        ANCHOR_Y.store(anchor_y, Ordering::SeqCst);
        if matches!(linux_input::active_backend(), LinuxBackend::X11) {
            linux_input::x11_warp_pointer(anchor_x, anchor_y);
        }
        TRAP_READY.store(true, Ordering::SeqCst);
    }

    pub fn os_ungrab_trap() {
        if let Some(tx) = wayland_rel_mutex().lock().unwrap().as_ref() {
            let _ = tx.send(None);
        }
        if X11_GRAB_HELD.swap(false, Ordering::SeqCst) {
            release_x11_grab_now();
        }
    }

    pub fn os_show_cursors() {
        use x11rb::connection::Connection as _;
        use x11rb::protocol::xfixes::ConnectionExt as _;
        if let Ok((conn, scr)) = x11rb::rust_connection::RustConnection::connect(None) {
            let root = conn.setup().roots[scr].root;
            let _ = conn.xfixes_query_version(4, 0);
            let _ = conn.xfixes_show_cursor(root);
            let _ = conn.flush();
        }
    }

    fn release_x11_grab_now() {
        use x11rb::connection::Connection as _;
        use x11rb::protocol::xfixes::ConnectionExt as _;
        use x11rb::protocol::xproto::ConnectionExt as _;
        if let Ok((conn, scr)) = x11rb::rust_connection::RustConnection::connect(None) {
            let root = conn.setup().roots[scr].root;
            let _ = conn.xfixes_query_version(4, 0);
            let _ = conn.ungrab_pointer(x11rb::CURRENT_TIME);
            let _ = conn.ungrab_keyboard(x11rb::CURRENT_TIME);
            let _ = conn.xfixes_show_cursor(root);
            let _ = conn.flush();
        }
    }

    // ------------------------------------------------------------------------
    // 1. X11 Backend (XInput2 raw motion/keys + XGrabPointer/Keyboard + XFixesHideCursor)
    // ------------------------------------------------------------------------

    struct X11GrabGuard<'a> {
        conn: &'a x11rb::rust_connection::RustConnection,
        root: u32,
        active: bool,
        cursor_hidden: bool,
    }

    impl<'a> X11GrabGuard<'a> {
        fn engage(&mut self, ax: i32, ay: i32) {
            use x11rb::connection::Connection as _;
            use x11rb::protocol::xfixes::ConnectionExt as _;
            use x11rb::protocol::xproto::{ConnectionExt as _, EventMask, GrabMode};

            if !self.active {
                let mask = EventMask::POINTER_MOTION
                    | EventMask::BUTTON_PRESS
                    | EventMask::BUTTON_RELEASE;
                let _ = self.conn.grab_pointer(
                    true,
                    self.root,
                    mask,
                    GrabMode::ASYNC,
                    GrabMode::ASYNC,
                    self.root,
                    x11rb::NONE,
                    x11rb::CURRENT_TIME,
                );
                let _ = self.conn.grab_keyboard(
                    true,
                    self.root,
                    x11rb::CURRENT_TIME,
                    GrabMode::ASYNC,
                    GrabMode::ASYNC,
                );
                self.active = true;
                X11_GRAB_HELD.store(true, Ordering::SeqCst);
            }
            if !self.cursor_hidden {
                if self.conn.xfixes_hide_cursor(self.root).is_ok() {
                    self.cursor_hidden = true;
                    CURSOR_HIDDEN.store(true, Ordering::SeqCst);
                }
            }
            let _ = self
                .conn
                .warp_pointer(x11rb::NONE, self.root, 0, 0, 0, 0, ax as i16, ay as i16);
            let _ = self.conn.flush();
        }

        fn release(&mut self) {
            use x11rb::connection::Connection as _;
            use x11rb::protocol::xfixes::ConnectionExt as _;
            use x11rb::protocol::xproto::ConnectionExt as _;

            if self.active {
                let _ = self.conn.ungrab_pointer(x11rb::CURRENT_TIME);
                let _ = self.conn.ungrab_keyboard(x11rb::CURRENT_TIME);
                self.active = false;
                X11_GRAB_HELD.store(false, Ordering::SeqCst);
            }
            if self.cursor_hidden {
                let _ = self.conn.xfixes_show_cursor(self.root);
                self.cursor_hidden = false;
                CURSOR_HIDDEN.store(false, Ordering::SeqCst);
            }
            let _ = self.conn.flush();
        }
    }

    impl<'a> Drop for X11GrabGuard<'a> {
        fn drop(&mut self) {
            self.release();
        }
    }

    fn x11_button_to_name(detail: u8) -> Option<&'static str> {
        match detail {
            1 => Some("left"),
            2 => Some("middle"),
            3 => Some("right"),
            8 => Some("x1"),
            9 => Some("x2"),
            _ => None,
        }
    }

    fn run_x11_capture_loop(gen: u64) {
        use std::os::unix::io::AsRawFd;
        use x11rb::connection::Connection as _;
        use x11rb::protocol::xfixes::ConnectionExt as _;
        use x11rb::protocol::xinput::{self, ConnectionExt as _, XIEventMask};
        use x11rb::protocol::xproto::ConnectionExt as _;
        use x11rb::protocol::Event;

        let Ok((conn, screen_num)) = x11rb::rust_connection::RustConnection::connect(None) else {
            crate::kvm::diag_log("x11 capture: DISPLAY unavailable");
            return;
        };
        let root = conn.setup().roots[screen_num].root;
        let _ = conn.xfixes_query_version(4, 0).ok().and_then(|c| c.reply().ok());

        let has_xi2 = conn
            .xinput_xi_query_version(2, 2)
            .ok()
            .and_then(|c| c.reply().ok())
            .is_some();
        if has_xi2 {
            let mask = XIEventMask::RAW_MOTION
                | XIEventMask::RAW_KEY_PRESS
                | XIEventMask::RAW_KEY_RELEASE
                | XIEventMask::RAW_BUTTON_PRESS
                | XIEventMask::RAW_BUTTON_RELEASE;
            let em = xinput::EventMask {
                deviceid: 1, // XIAllMasterDevices
                mask: vec![mask],
            };
            let _ = conn.xinput_xi_select_events(root, &[em]);
            let _ = conn.flush();
        }

        if let Ok(qp) = conn.query_pointer(root).ok().and_then(|c| c.reply().ok()).ok_or(()) {
            PREV_X.store(qp.root_x as i32, Ordering::Relaxed);
            PREV_Y.store(qp.root_y as i32, Ordering::Relaxed);
        }

        let mut grab = X11GrabGuard {
            conn: &conn,
            root,
            active: false,
            cursor_hidden: false,
        };
        let mut last_poll = std::time::Instant::now();

        while CAPTURE_GEN.load(Ordering::Relaxed) == gen && CAPTURE_RUNNING.load(Ordering::Relaxed) {
            let want_ctl = CONTROLLING_REMOTE.load(Ordering::SeqCst);
            if want_ctl && !link::has_session() {
                CONTROLLING_REMOTE.store(false, Ordering::SeqCst);
                grab.release();
                send_event(HookEvent::LostSession);
                continue;
            }
            if want_ctl && !grab.active {
                let ax = ANCHOR_X.load(Ordering::SeqCst);
                let ay = ANCHOR_Y.load(Ordering::SeqCst);
                grab.engage(ax, ay);
                TRAP_READY.store(true, Ordering::SeqCst);
            } else if !want_ctl && grab.active {
                grab.release();
            }

            let fd = conn.stream().as_raw_fd();
            let mut pfd = libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            };
            unsafe {
                libc::poll(&mut pfd, 1, 10);
            }

            while let Ok(Some(ev)) = conn.poll_for_event() {
                match ev {
                    Event::MotionNotify(m) if grab.active => {
                        if !TRAP_READY.load(Ordering::Relaxed) {
                            continue;
                        }
                        let ax = ANCHOR_X.load(Ordering::Relaxed);
                        let ay = ANCHOR_Y.load(Ordering::Relaxed);
                        let dx = (m.root_x as i32) - ax;
                        let dy = (m.root_y as i32) - ay;
                        if dx != 0 || dy != 0 {
                            send_event(HookEvent::Move { dx, dy });
                            let _ = conn.warp_pointer(
                                x11rb::NONE,
                                root,
                                0,
                                0,
                                0,
                                0,
                                ax as i16,
                                ay as i16,
                            );
                            let _ = conn.flush();
                        }
                    }
                    Event::ButtonPress(b) | Event::ButtonRelease(b) if grab.active => {
                        let down = matches!(ev, Event::ButtonPress(_));
                        match b.detail {
                            4 | 5 | 6 | 7 if down => {
                                let (delta, horiz) = match b.detail {
                                    4 => (120, false),
                                    5 => (-120, false),
                                    6 => (-120, true),
                                    _ => (120, true),
                                };
                                send_event(HookEvent::Wheel {
                                    delta,
                                    horizontal: horiz,
                                });
                            }
                            d => {
                                if let Some(name) = x11_button_to_name(d) {
                                    if name == "left" && !down {
                                        LOCAL_BUTTONS_MASK.fetch_and(!0x01, Ordering::Relaxed);
                                    }
                                    send_event(HookEvent::Button { button: name, down });
                                }
                            }
                        }
                    }
                    Event::KeyPress(k) | Event::KeyRelease(k) if grab.active => {
                        let down = matches!(ev, Event::KeyPress(_));
                        let ev_code = keycodes::x11_keycode_to_evdev(k.detail);
                        handle_modifier_and_key(ev_code, down, true);
                    }
                    Event::XinputRawKeyPress(rk) => {
                        let ev_code = keycodes::x11_keycode_to_evdev(rk.detail as u8);
                        if !grab.active {
                            handle_modifier_and_key(ev_code, true, false);
                        }
                    }
                    Event::XinputRawKeyRelease(rk) => {
                        let ev_code = keycodes::x11_keycode_to_evdev(rk.detail as u8);
                        if !grab.active {
                            handle_modifier_and_key(ev_code, false, false);
                        }
                    }
                    Event::XinputRawMotion(_) | Event::XinputRawButtonPress(_) if !grab.active => {
                        sample_x11_idle_pointer(&conn, root);
                    }
                    _ => {}
                }
            }

            if !grab.active && last_poll.elapsed() >= Duration::from_millis(12) {
                last_poll = std::time::Instant::now();
                sample_x11_idle_pointer(&conn, root);
            }
        }
        grab.release();
    }

    fn handle_modifier_and_key(ev_code: u16, down: bool, grabbed_for_remote: bool) {
        if keycodes::is_ctrl_evdev(ev_code) {
            CTRL_DOWN.store(down, Ordering::Relaxed);
        } else if keycodes::is_alt_evdev(ev_code) {
            ALT_DOWN.store(down, Ordering::Relaxed);
        }

        if down
            && keycodes::is_esc_evdev(ev_code)
            && CTRL_DOWN.load(Ordering::Relaxed)
            && ALT_DOWN.load(Ordering::Relaxed)
        {
            if CONTROLLING_REMOTE.swap(false, Ordering::SeqCst) || inject::is_controlled_active() {
                send_event(HookEvent::EmergencyRelease);
                return;
            }
            if crate::kvm::screen::viewer_keys_active() {
                send_event(HookEvent::ViewerControlOff);
                return;
            }
        }

        if !grabbed_for_remote
            && !CONTROLLING_REMOTE.load(Ordering::Relaxed)
            && inject::is_being_controlled()
            && down
            && inject::mark_owner_input()
        {
            send_event(HookEvent::OwnerInput);
        }

        if grabbed_for_remote {
            if let Some((scan, extended, vk)) = keycodes::evdev_to_scancode(ev_code) {
                send_event(HookEvent::Key {
                    vk,
                    scan,
                    down,
                    extended,
                });
            }
        }
    }

    fn sample_x11_idle_pointer(conn: &x11rb::rust_connection::RustConnection, root: u32) {
        use x11rb::protocol::xproto::ConnectionExt as _;
        let Ok(cookie) = conn.query_pointer(root) else { return };
        let Ok(qp) = cookie.reply() else { return };
        let x = qp.root_x as i32;
        let y = qp.root_y as i32;
        let mask_u16: u16 = qp.mask.into();
        let any_btn = (mask_u16 & 0x1F00) != 0; // Button1Mask..Button5Mask

        let recent_warp = inject::is_being_controlled() && inject::is_recent_warp(x, y);
        let px = PREV_X.swap(x, Ordering::Relaxed);
        let py = PREV_Y.swap(y, Ordering::Relaxed);
        if px == -99999 || recent_warp {
            return;
        }
        let dx = x - px;
        let dy = y - py;

        if inject::is_being_controlled() && ((dx != 0 || dy != 0) || any_btn) {
            if inject::mark_owner_input() {
                send_event(HookEvent::OwnerInput);
            }
            return;
        }

        if !any_btn
            && (dx != 0 || dy != 0)
            && !CONTROLLING_REMOTE.load(Ordering::Relaxed)
            && !inject::is_controlled_active()
            && !crate::kvm::screen::is_edge_suspended()
            && link::has_session()
            && link::control_role() == ControlRole::Idle
            && crate::core::now_ms() >= RETURN_COOLDOWN_UNTIL_MS.load(Ordering::Relaxed)
        {
            if let Some((ratio, ax, ay, ex, ey)) = fast_check_edge_cross(x, y, dx, dy) {
                ANCHOR_X.store(ax, Ordering::SeqCst);
                ANCHOR_Y.store(ay, Ordering::SeqCst);
                EXIT_X.store(ex, Ordering::SeqCst);
                EXIT_Y.store(ey, Ordering::SeqCst);
                TRAP_READY.store(false, Ordering::SeqCst);
                CONTROLLING_REMOTE.store(true, Ordering::SeqCst);
                send_event(HookEvent::EnterRemote {
                    pos: ratio,
                    anchor_x: ax,
                    anchor_y: ay,
                });
            }
        }
    }

    // ------------------------------------------------------------------------
    // 2. Wayland Portals Backend (`InputCapture` + `ConnectToEIS` via `reis`)
    // ------------------------------------------------------------------------

    fn run_wayland_input_capture_loop(gen: u64) {
        use ashpd::desktop::input_capture::{
            Barrier, Capabilities, InputCapture,
        };
        use ashpd::WindowIdentifier;
        use futures_util::StreamExt;
        use reis::ei;
        use reis::ei::handshake::ContextType;
        use reis::event::{DeviceCapability, EiEvent};
        use std::num::NonZero;
        use std::os::unix::net::UnixStream;

        let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else {
            return;
        };
        let (rel_tx, mut rel_rx) = tokio::sync::mpsc::unbounded_channel::<Option<(f64, f64)>>();
        *wayland_rel_mutex().lock().unwrap() = Some(rel_tx);

        let res: Result<(), String> = rt.block_on(async move {
            let ic = InputCapture::new()
                .await
                .map_err(|e| format!("InputCapture portal: {e}"))?;
            let (session, _caps) = ic
                .create_session(
                    &WindowIdentifier::default(),
                    Capabilities::Keyboard | Capabilities::Pointer,
                )
                .await
                .map_err(|e| format!("InputCapture create_session: {e}"))?;

            let zones = ic
                .zones(&session)
                .await
                .map_err(|e| format!("zones: {e}"))?
                .response()
                .map_err(|e| format!("zones response: {e}"))?;

            let edge = store::edge_config();
            let barriers: Vec<Barrier> = zones
                .regions()
                .iter()
                .enumerate()
                .filter_map(|(i, r)| {
                    let id = NonZero::new((i as u32) + 1)?;
                    let x = r.x_offset();
                    let y = r.y_offset();
                    let w = r.width() as i32;
                    let h = r.height() as i32;
                    let pos = match edge.side.as_str() {
                        "left" => (x, y, x, y + h - 1),
                        "top" => (x, y, x + w - 1, y),
                        "bottom" => (x, y + h - 1, x + w - 1, y + h - 1),
                        _ => (x + w - 1, y, x + w - 1, y + h - 1),
                    };
                    Some(Barrier::new(id.into(), pos))
                })
                .collect();

            if !barriers.is_empty() {
                let _ = ic
                    .set_pointer_barriers(&session, &barriers, zones.zone_set())
                    .await;
            }
            let fd = ic
                .connect_to_eis(&session)
                .await
                .map_err(|e| format!("connect_to_eis: {e}"))?;
            ic.enable(&session)
                .await
                .map_err(|e| format!("enable: {e}"))?;

            let context = ei::Context::new(UnixStream::from(fd))
                .map_err(|e| format!("ei context: {e}"))?;
            let (_conn, mut ei_events) = context
                .handshake_tokio("hawk-kvm-capture", ContextType::Receiver)
                .await
                .map_err(|e| format!("ei handshake: {e}"))?;

            let mut act_stream = ic
                .receive_activated()
                .await
                .map_err(|e| format!("receive_activated: {e}"))?;
            let mut deact_stream = ic
                .receive_deactivated()
                .await
                .map_err(|e| format!("receive_deactivated: {e}"))?;

            let mut active_activation_id: Option<u32> = None;

            loop {
                if CAPTURE_GEN.load(Ordering::Relaxed) != gen
                    || !CAPTURE_RUNNING.load(Ordering::Relaxed)
                {
                    let _ = ic.disable(&session).await;
                    let _ = session.close().await;
                    return Ok(());
                }

                tokio::select! {
                    Some(act) = act_stream.next() => {
                        active_activation_id = act.activation_id();
                        let pos_ratio = act.cursor_position().map_or(0.5, |(cx, cy)| {
                            let mon = monitors::resolve_edge_monitor(&store::edge_config());
                            match store::edge_config().side.as_str() {
                                "top" | "bottom" => ((cx as f64 - mon.x as f64) / (mon.width.max(1) as f64)).clamp(0.0, 1.0),
                                _ => ((cy as f64 - mon.y as f64) / (mon.height.max(1) as f64)).clamp(0.0, 1.0),
                            }
                        });
                        if link::has_session() && !crate::kvm::screen::is_edge_suspended() {
                            CONTROLLING_REMOTE.store(true, Ordering::SeqCst);
                            send_event(HookEvent::EnterRemote { pos: pos_ratio, anchor_x: 500, anchor_y: 500 });
                        } else {
                            let _ = ic.release(&session, active_activation_id, None).await;
                        }
                    }
                    Some(_deact) = deact_stream.next() => {
                        active_activation_id = None;
                        if CONTROLLING_REMOTE.load(Ordering::SeqCst) {
                            release_local_control_reason(None, "wayland-deactivated");
                        }
                    }
                    Some(req) = rel_rx.recv() => {
                        if let Some(aid) = active_activation_id.take() {
                            let _ = ic.release(&session, Some(aid), req).await;
                        }
                    }
                    Some(ev_res) = ei_events.next() => {
                        let Ok(ev) = ev_res else { break; };
                        match ev {
                            EiEvent::SeatAdded(evt) => {
                                evt.seat.bind_capabilities(
                                    DeviceCapability::Pointer
                                        | DeviceCapability::Keyboard
                                        | DeviceCapability::Button
                                        | DeviceCapability::Scroll,
                                );
                                let _ = context.flush();
                            }
                            EiEvent::PointerMotion(m) => {
                                if CONTROLLING_REMOTE.load(Ordering::Relaxed) {
                                    send_event(HookEvent::Move {
                                        dx: m.dx.round() as i32,
                                        dy: m.dy.round() as i32,
                                    });
                                }
                            }
                            EiEvent::Button(b) => {
                                if CONTROLLING_REMOTE.load(Ordering::Relaxed) {
                                    let down = matches!(b.state, ei::button::ButtonState::Press);
                                    let btn = match b.button {
                                        0x110 => Some("left"),
                                        0x111 => Some("right"),
                                        0x112 => Some("middle"),
                                        0x113 => Some("x1"),
                                        0x114 => Some("x2"),
                                        _ => None,
                                    };
                                    if let Some(name) = btn {
                                        send_event(HookEvent::Button { button: name, down });
                                    }
                                }
                            }
                            EiEvent::ScrollDiscrete(s) => {
                                if CONTROLLING_REMOTE.load(Ordering::Relaxed) {
                                    if s.discrete_dy != 0 {
                                        send_event(HookEvent::Wheel {
                                            delta: -s.discrete_dy,
                                            horizontal: false,
                                        });
                                    }
                                    if s.discrete_dx != 0 {
                                        send_event(HookEvent::Wheel {
                                            delta: s.discrete_dx,
                                            horizontal: true,
                                        });
                                    }
                                }
                            }
                            EiEvent::KeyboardKey(k) => {
                                let down = matches!(k.state, ei::keyboard::KeyState::Press);
                                handle_modifier_and_key(k.key as u16, down, CONTROLLING_REMOTE.load(Ordering::Relaxed));
                                if down && keycodes::is_esc_evdev(k.key as u16)
                                    && CTRL_DOWN.load(Ordering::Relaxed)
                                    && ALT_DOWN.load(Ordering::Relaxed)
                                {
                                    if let Some(aid) = active_activation_id.take() {
                                        let _ = ic.release(&session, Some(aid), None).await;
                                    }
                                }
                            }
                            EiEvent::Disconnected(_) => return Ok(()),
                            _ => {}
                        }
                    }
                    _ = tokio::time::sleep(Duration::from_millis(50)) => {}
                }
            }
            Ok(())
        });

        *wayland_rel_mutex().lock().unwrap() = None;
        if let Err(e) = res {
            crate::kvm::diag_log(&format!("wayland InputCapture fallback notice: {e}"));
        }
    }

    // ------------------------------------------------------------------------
    // 3. Opt-in Compatibility Mode (`evdev` reading + grabbing on edge cross)
    // ------------------------------------------------------------------------

    fn run_evdev_compat_loop(gen: u64) {
        use evdev::{EventType, RelativeAxisCode};
        use std::os::unix::io::AsRawFd;

        struct EvdevActiveGuard;
        impl Drop for EvdevActiveGuard {
            fn drop(&mut self) {
                EVDEV_LOOP_ACTIVE.store(false, Ordering::SeqCst);
            }
        }
        EVDEV_LOOP_ACTIVE.store(true, Ordering::SeqCst);
        let _active_guard = EvdevActiveGuard;

        let mut devs: Vec<evdev::Device> = evdev::enumerate()
            .map(|(_, d)| d)
            .filter(|d| {
                d.supported_keys().is_some()
                    || d.supported_relative_axes().map_or(false, |a| a.contains(RelativeAxisCode::REL_X))
            })
            .collect();

        if devs.is_empty() {
            crate::kvm::diag_log("compat evdev: no readable /dev/input/event* devices");
            return;
        }
        for d in &devs {
            let fd = d.as_raw_fd();
            unsafe {
                let flags = libc::fcntl(fd, libc::F_GETFL);
                libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK);
            }
        }

        let mut grabbed = false;
        let mut cursor_x = 500i32;
        let mut cursor_y = 500i32;
        if let Some((px, py, _)) = linux_input::x11_query_pointer() {
            cursor_x = px;
            cursor_y = py;
        }

        while CAPTURE_GEN.load(Ordering::Relaxed) == gen && CAPTURE_RUNNING.load(Ordering::Relaxed) {
            let want_ctl = CONTROLLING_REMOTE.load(Ordering::SeqCst);
            if want_ctl && !grabbed {
                for d in &mut devs {
                    let _ = d.grab();
                }
                grabbed = true;
            } else if !want_ctl && grabbed {
                for d in &mut devs {
                    let _ = d.ungrab();
                }
                grabbed = false;
            }

            let mut did_read = false;
            for d in &mut devs {
                if let Ok(events) = d.fetch_events() {
                    did_read = true;
                    let mut rel_x = 0i32;
                    let mut rel_y = 0i32;
                    for ev in events {
                        match ev.event_type() {
                            EventType::RELATIVE => {
                                let code = RelativeAxisCode(ev.code());
                                if code == RelativeAxisCode::REL_X {
                                    rel_x += ev.value();
                                } else if code == RelativeAxisCode::REL_Y {
                                    rel_y += ev.value();
                                } else if grabbed && code == RelativeAxisCode::REL_WHEEL {
                                    send_event(HookEvent::Wheel {
                                        delta: ev.value() * 120,
                                        horizontal: false,
                                    });
                                } else if grabbed && code == RelativeAxisCode::REL_HWHEEL {
                                    send_event(HookEvent::Wheel {
                                        delta: ev.value() * 120,
                                        horizontal: true,
                                    });
                                }
                            }
                            EventType::KEY => {
                                let down = ev.value() != 0;
                                let c = ev.code();
                                match c {
                                    0x110..=0x114 if grabbed => {
                                        let btn = match c {
                                            0x110 => "left",
                                            0x111 => "right",
                                            0x112 => "middle",
                                            0x113 => "x1",
                                            _ => "x2",
                                        };
                                        send_event(HookEvent::Button { button: btn, down });
                                    }
                                    key_c if key_c < 256 => {
                                        handle_modifier_and_key(key_c, down, grabbed);
                                    }
                                    _ => {}
                                }
                            }
                            _ => {}
                        }
                    }

                    if rel_x != 0 || rel_y != 0 {
                        if grabbed {
                            send_event(HookEvent::Move { dx: rel_x, dy: rel_y });
                        } else {
                            let (nx, ny) = monitors::clamp_to_monitors(cursor_x + rel_x, cursor_y + rel_y);
                            cursor_x = nx;
                            cursor_y = ny;
                            if inject::is_being_controlled() && inject::mark_owner_input() {
                                send_event(HookEvent::OwnerInput);
                            } else if link::has_session()
                                && link::control_role() == ControlRole::Idle
                                && !inject::is_controlled_active()
                                && !crate::kvm::screen::is_edge_suspended()
                                && crate::core::now_ms() >= RETURN_COOLDOWN_UNTIL_MS.load(Ordering::Relaxed)
                            {
                                if let Some((ratio, ax, ay, ex, ey)) =
                                    fast_check_edge_cross(cursor_x, cursor_y, rel_x, rel_y)
                                {
                                    ANCHOR_X.store(ax, Ordering::SeqCst);
                                    ANCHOR_Y.store(ay, Ordering::SeqCst);
                                    EXIT_X.store(ex, Ordering::SeqCst);
                                    EXIT_Y.store(ey, Ordering::SeqCst);
                                    CONTROLLING_REMOTE.store(true, Ordering::SeqCst);
                                    send_event(HookEvent::EnterRemote {
                                        pos: ratio,
                                        anchor_x: ax,
                                        anchor_y: ay,
                                    });
                                }
                            }
                        }
                    }
                }
            }

            if !did_read {
                std::thread::sleep(Duration::from_millis(4));
            }
        }
        if grabbed {
            for d in &mut devs {
                let _ = d.ungrab();
            }
        }
    }
}

#[cfg(target_os = "linux")]
use linux_capture::{
    engage_local_cursor_trap, is_capture_started, os_show_cursors, os_start_capture,
    os_stop_capture, os_ungrab_trap,
};
