//! Cross-PC file drag-and-drop:
//! - Windows: transparent edge catcher receiving `CF_HDROP` -> `drag-begin`, plus `DoDragDrop` for incoming drags.
//! - Linux: receive-only (downloads incoming `drag-begin` offers into `Downloads/Hawk/` with Transfers progress).

use crate::kvm::link;
use crate::kvm::vfiles::{self, VirtualFileEntry};
use serde_json::{json, Value};

#[cfg(windows)]
mod win_dragdrop {
use crate::kvm::inject::HAWK_INJECT_TAG;
use crate::kvm::link::ControlRole;
use crate::kvm::vfiles::VirtualDataObject;
use crate::kvm::{capture, inject, monitors, store};
use super::*;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::core::{implement, Result as WinResult, HRESULT, PCWSTR};
use windows::Win32::Foundation::{
    BOOL, COLORREF, DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, HWND, LPARAM,
    LRESULT, POINT, POINTL, S_OK, WPARAM,
};
use windows::Win32::System::Com::{
    IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{
    DoDragDrop, IDropSource, IDropSource_Impl, IDropTarget, IDropTarget_Impl, OleInitialize,
    OleUninitialize, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop, CF_HDROP, DROPEFFECT,
    DROPEFFECT_COPY, DROPEFFECT_NONE,
};
use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEINPUT,
};
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, PostMessageW,
    RegisterClassW, SetLayeredWindowAttributes, SetWindowPos, ShowWindow, TranslateMessage,
    HWND_TOPMOST, LWA_ALPHA, MSG, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WM_APP, WM_QUIT,
    WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

/// Tag on the synthetic Left-Button-Up that releases the local OLE drag onto our catcher window
/// without tricking `capture.rs` into thinking the user lifted their physical finger.
pub const HAWK_CATCHER_LUP_TAG: usize = 0x4841_574C;

const WM_CATCHER_SYNC: u32 = WM_APP + 61;
const WM_CATCHER_HANDOFF: u32 = WM_APP + 62;

struct PendingHandoff {
    seq: u64,
    pos: f64,
    files: Vec<VirtualFileEntry>,
    was_controlled: bool,
}

static CATCHER_HWND: AtomicIsize = AtomicIsize::new(0);
static CATCHER_VISIBLE: AtomicBool = AtomicBool::new(false);
static CATCHER_X: AtomicI32 = AtomicI32::new(0);
static CATCHER_Y: AtomicI32 = AtomicI32::new(0);
static CATCHER_W: AtomicI32 = AtomicI32::new(6);
static CATCHER_H: AtomicI32 = AtomicI32::new(600);

static INCOMING_DRAG_ACTIVE: AtomicBool = AtomicBool::new(false);
static DRAG_CANCELED: AtomicBool = AtomicBool::new(false);
static PENDING_HANDOFF: OnceLock<Mutex<Option<PendingHandoff>>> = OnceLock::new();

fn handoff_mutex() -> &'static Mutex<Option<PendingHandoff>> {
    PENDING_HANDOFF.get_or_init(|| Mutex::new(None))
}

pub fn is_incoming_drag_active() -> bool {
    INCOMING_DRAG_ACTIVE.load(Ordering::SeqCst)
}

pub fn start() {
    if CATCHER_HWND.load(Ordering::SeqCst) != 0 {
        return;
    }

    std::thread::spawn(|| unsafe {
        let _ = OleInitialize(None);

        let class_name: Vec<u16> = "HawkKvmEdgeCatcher\0".encode_utf16().collect();
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(catcher_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let ex_style = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let Ok(hwnd) = CreateWindowExW(
            ex_style,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(class_name.as_ptr()),
            WS_POPUP,
            0,
            0,
            6,
            400,
            HWND::default(),
            None,
            hinstance,
            None,
        ) else {
            OleUninitialize();
            return;
        };

        // Alpha = 1/255: invisible to the eye, yet receives OLE DragEnter/Drop hit-testing
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 1, LWA_ALPHA);

        let target: IDropTarget = CatcherDropTarget::new().into();
        let _ = RegisterDragDrop(hwnd, &target);

        CATCHER_HWND.store(hwnd.0 as isize, Ordering::SeqCst);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = RevokeDragDrop(hwnd);
        let _ = DestroyWindow(hwnd);
        CATCHER_HWND.store(0, Ordering::SeqCst);
        OleUninitialize();
    });
}

pub fn stop() {
    cancel_active_drag(false);
    hide_catcher();
    let raw = CATCHER_HWND.swap(0, Ordering::SeqCst);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(HWND(raw as *mut _), WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

/// Called from `capture.rs` (local cursor) or `inject.rs` (remote cursor on this PC) whenever the mouse moves.
/// Shows the 6px edge catcher strip if and only if the left mouse button is pressed and the cursor is within
/// 5 px of the configured edge (and we are not already running an incoming virtual `DoDragDrop`).
pub fn update_catcher_for_cursor(x: i32, y: i32, left_button_down: bool) {
    if !left_button_down
        || !crate::kvm::is_active()
        || link::active_session().is_none()
        || INCOMING_DRAG_ACTIVE.load(Ordering::Relaxed)
    {
        hide_catcher();
        return;
    }

    let snap = store::snapshot();
    let mon = monitors::resolve_edge_monitor(&snap.edge);
    let left = mon.x;
    let right = mon.x + mon.width;
    let top = mon.y;
    let bottom = mon.y + mon.height;
    let strip = 6;
    let trigger_dist = 8;

    let geom: Option<(i32, i32, i32, i32)> = match snap.edge.side.as_str() {
        "left" => {
            if y >= top && y < bottom && (x - left).abs() <= trigger_dist {
                Some((left, top, strip, mon.height))
            } else {
                None
            }
        }
        "right" => {
            if y >= top && y < bottom && (right - x).abs() <= trigger_dist {
                Some((right - strip, top, strip, mon.height))
            } else {
                None
            }
        }
        "top" => {
            if x >= left && x < right && (y - top).abs() <= trigger_dist {
                Some((left, top, mon.width, strip))
            } else {
                None
            }
        }
        "bottom" => {
            if x >= left && x < right && (bottom - y).abs() <= trigger_dist {
                Some((left, bottom - strip, mon.width, strip))
            } else {
                None
            }
        }
        _ => None,
    };

    if let Some((gx, gy, gw, gh)) = geom {
        CATCHER_X.store(gx, Ordering::SeqCst);
        CATCHER_Y.store(gy, Ordering::SeqCst);
        CATCHER_W.store(gw.max(4), Ordering::SeqCst);
        CATCHER_H.store(gh.max(4), Ordering::SeqCst);
        if !CATCHER_VISIBLE.swap(true, Ordering::SeqCst) {
            post_catcher_msg(WM_CATCHER_SYNC);
        }
    } else if CATCHER_VISIBLE.load(Ordering::Relaxed) {
        hide_catcher();
    }
}

pub fn hide_catcher() {
    if CATCHER_VISIBLE.swap(false, Ordering::SeqCst) {
        post_catcher_msg(WM_CATCHER_SYNC);
    }
}

fn post_catcher_msg(msg: u32) {
    let raw = CATCHER_HWND.load(Ordering::SeqCst);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(HWND(raw as *mut _), msg, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe extern "system" fn catcher_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CATCHER_SYNC => {
            if CATCHER_VISIBLE.load(Ordering::SeqCst) {
                let x = CATCHER_X.load(Ordering::SeqCst);
                let y = CATCHER_Y.load(Ordering::SeqCst);
                let w = CATCHER_W.load(Ordering::SeqCst);
                let h = CATCHER_H.load(Ordering::SeqCst);
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    x,
                    y,
                    w,
                    h,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            } else {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            LRESULT(0)
        }
        WM_CATCHER_HANDOFF => {
            let _ = ShowWindow(hwnd, SW_HIDE);
            CATCHER_VISIBLE.store(false, Ordering::SeqCst);
            if let Some(h) = handoff_mutex().lock().unwrap().take() {
                execute_drag_handoff(h);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn execute_drag_handoff(h: PendingHandoff) {
    if h.was_controlled {
        // Direction 2: O outro PC -> o meu PC (returning home across the remote PC's edge)
        inject::stop_controlled_session();
        link::send_high_json(&json!({
            "type": "leave",
            "pos": h.pos,
        }));
        link::send_high_json(&json!({
            "type": "drag-begin",
            "seq": h.seq,
            "pos": h.pos,
            "files": h.files,
        }));
    } else {
        // Direction 1: Meu PC -> o outro PC (leaving our PC across our configured edge)
        capture::engage_control_from_drag_catcher(h.pos);
        link::send_high_json(&json!({
            "type": "drag-begin",
            "seq": h.seq,
            "pos": h.pos,
            "files": h.files,
        }));
    }
}

/// Handles `drag-begin { seq, pos, files }` received from the other PC (either alongside `enter` or `leave`).
pub fn handle_incoming_drag_begin(msg: &Value) {
    if !crate::kvm::is_active() {
        return;
    }
    let seq = msg.get("seq").and_then(Value::as_u64).unwrap_or(0);
    let pos = msg.get("pos").and_then(Value::as_f64).unwrap_or(0.5);
    let Some(arr) = msg.get("files").and_then(Value::as_array) else { return };
    if seq == 0 || arr.is_empty() {
        return;
    }

    let mut files = Vec::with_capacity(arr.len());
    for item in arr {
        let Ok(mut entry) = serde_json::from_value::<VirtualFileEntry>(item.clone()) else {
            continue;
        };
        let Some(clean_rel) = vfiles::sanitize_incoming_rel_path(&entry.name) else {
            continue;
        };
        entry.name = clean_rel;
        files.push(entry);
    }
    if files.is_empty() {
        return;
    }

    let snap = store::snapshot();
    let mon = monitors::resolve_edge_monitor(&snap.edge);
    let (entry_x, entry_y) = monitors::entry_point_for_edge(&mon, &snap.edge.side, pos, 10);

    DRAG_CANCELED.store(false, Ordering::SeqCst);
    INCOMING_DRAG_ACTIVE.store(true, Ordering::SeqCst);

    // Position the cursor at the entry point and press the left mouse button so DoDragDrop tracks the drag
    if link::control_role() == ControlRole::Controlled {
        inject::begin_remote_file_drag_at(entry_x, entry_y);
    } else {
        inject::warp_cursor_pos(entry_x, entry_y);
        inject_synthetic_left_button(true, HAWK_INJECT_TAG);
    }

    std::thread::spawn(move || unsafe {
        let _ = OleInitialize(None);

        let data_obj: IDataObject = VirtualDataObject::new(seq, files).into();
        let drop_src: IDropSource = VirtualDropSource.into();
        let mut effect = DROPEFFECT_NONE;

        let _ = DoDragDrop(&data_obj, &drop_src, DROPEFFECT_COPY, &mut effect);

        INCOMING_DRAG_ACTIVE.store(false, Ordering::SeqCst);
        inject::ensure_left_button_released();

        OleUninitialize();
    });
}

pub fn handle_incoming_drag_cancel() {
    cancel_active_drag(false);
}

pub fn cancel_active_drag(notify_peer: bool) {
    let was_active = INCOMING_DRAG_ACTIVE.swap(false, Ordering::SeqCst);
    DRAG_CANCELED.store(true, Ordering::SeqCst);
    hide_catcher();
    inject::ensure_left_button_released();
    if was_active && notify_peer {
        link::send_high_json(&json!({ "type": "drag-cancel" }));
    }
}

pub fn inject_synthetic_left_button(down: bool, tag: usize) {
    let flags = if down {
        MOUSEEVENTF_LEFTDOWN
    } else {
        MOUSEEVENTF_LEFTUP
    };
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: tag,
            },
        },
    };
    unsafe {
        let _ = SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
    }
}

fn compute_edge_ratio(pt: POINT) -> f64 {
    let snap = store::snapshot();
    let mon = monitors::resolve_edge_monitor(&snap.edge);
    match snap.edge.side.as_str() {
        "left" | "right" => {
            ((pt.y - mon.y) as f64 / (mon.height.max(1) as f64)).clamp(0.0, 1.0)
        }
        "top" | "bottom" => {
            ((pt.x - mon.x) as f64 / (mon.width.max(1) as f64)).clamp(0.0, 1.0)
        }
        _ => 0.5,
    }
}

// ============================================================================
// COM Implementation: CatcherDropTarget (IDropTarget)
// ============================================================================

#[implement(IDropTarget)]
struct CatcherDropTarget {
    accepting: AtomicBool,
}

impl CatcherDropTarget {
    fn new() -> Self {
        Self {
            accepting: AtomicBool::new(false),
        }
    }

    unsafe fn extract_hdrop_files(data_obj: &IDataObject) -> Vec<PathBuf> {
        // Ignore our own virtual data objects
        let marker_fmt = FORMATETC {
            cfFormat: vfiles::cf_hawk_marker(),
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        };
        if data_obj.QueryGetData(&marker_fmt) == S_OK {
            return Vec::new();
        }

        let fmt = FORMATETC {
            cfFormat: CF_HDROP.0,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        };
        if data_obj.QueryGetData(&fmt) != S_OK {
            return Vec::new();
        }

        let Ok(mut stg) = data_obj.GetData(&fmt) else {
            return Vec::new();
        };

        let mut paths = Vec::new();
        let hdrop = HDROP(stg.u.hGlobal.0);
        if !hdrop.0.is_null() {
            let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, None);
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, None);
                if len > 0 {
                    let mut buf = vec![0u16; (len + 1) as usize];
                    let copied = DragQueryFileW(hdrop, i, Some(&mut buf));
                    if copied > 0 {
                        let s = String::from_utf16_lossy(&buf[..copied as usize]);
                        paths.push(PathBuf::from(s));
                    }
                }
            }
        }
        ReleaseStgMedium(&mut stg);
        paths
    }
}

#[allow(non_snake_case)]
impl IDropTarget_Impl for CatcherDropTarget_Impl {
    fn DragEnter(
        &self,
        pdataobj: Option<&IDataObject>,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> WinResult<()> {
        let Some(data_obj) = pdataobj else {
            self.accepting.store(false, Ordering::SeqCst);
            if !pdweffect.is_null() {
                unsafe {
                    *pdweffect = DROPEFFECT_NONE;
                }
            }
            hide_catcher();
            return Ok(());
        };

        let paths = unsafe { CatcherDropTarget::extract_hdrop_files(data_obj) };
        if paths.is_empty() {
            // Non-file drag (text, selection, window): reject and hide catcher so it never crosses the edge
            self.accepting.store(false, Ordering::SeqCst);
            if !pdweffect.is_null() {
                unsafe {
                    *pdweffect = DROPEFFECT_NONE;
                }
            }
            hide_catcher();
            return Ok(());
        }

        let Some((seq, files)) = vfiles::build_local_offer(&paths) else {
            self.accepting.store(false, Ordering::SeqCst);
            if !pdweffect.is_null() {
                unsafe {
                    *pdweffect = DROPEFFECT_NONE;
                }
            }
            hide_catcher();
            return Ok(());
        };

        self.accepting.store(true, Ordering::SeqCst);
        if !pdweffect.is_null() {
            unsafe {
                *pdweffect = DROPEFFECT_COPY;
            }
        }

        let pos = compute_edge_ratio(POINT { x: pt.x, y: pt.y });
        let was_controlled = link::control_role() == ControlRole::Controlled;
        *handoff_mutex().lock().unwrap() = Some(PendingHandoff {
            seq,
            pos,
            files,
            was_controlled,
        });

        // Release the local drag right here on the catcher by injecting Left-Button-Up
        inject_synthetic_left_button(false, HAWK_CATCHER_LUP_TAG);
        Ok(())
    }

    fn DragOver(
        &self,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        _pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> WinResult<()> {
        if !pdweffect.is_null() {
            unsafe {
                *pdweffect = if self.accepting.load(Ordering::SeqCst) {
                    DROPEFFECT_COPY
                } else {
                    DROPEFFECT_NONE
                };
            }
        }
        Ok(())
    }

    fn DragLeave(&self) -> WinResult<()> {
        self.accepting.store(false, Ordering::SeqCst);
        Ok(())
    }

    fn Drop(
        &self,
        _pdataobj: Option<&IDataObject>,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        _pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> WinResult<()> {
        let accepted = self.accepting.swap(false, Ordering::SeqCst);
        if !pdweffect.is_null() {
            unsafe {
                *pdweffect = if accepted {
                    DROPEFFECT_COPY
                } else {
                    DROPEFFECT_NONE
                };
            }
        }
        if accepted {
            post_catcher_msg(WM_CATCHER_HANDOFF);
        } else {
            hide_catcher();
        }
        Ok(())
    }
}

// ============================================================================
// COM Implementation: VirtualDropSource (IDropSource)
// ============================================================================

#[implement(IDropSource)]
struct VirtualDropSource;

#[allow(non_snake_case)]
impl IDropSource_Impl for VirtualDropSource_Impl {
    fn QueryContinueDrag(
        &self,
        fescapepressed: BOOL,
        grfkeystate: MODIFIERKEYS_FLAGS,
    ) -> HRESULT {
        if fescapepressed.as_bool()
            || DRAG_CANCELED.load(Ordering::SeqCst)
            || !crate::kvm::is_active()
            || link::active_session().is_none()
        {
            DRAG_CANCELED.store(true, Ordering::SeqCst);
            link::send_high_json(&json!({ "type": "drag-cancel" }));
            return DRAGDROP_S_CANCEL;
        }
        if (grfkeystate.0 & MK_LBUTTON.0) == 0 {
            return DRAGDROP_S_DROP;
        }
        S_OK
    }

    fn GiveFeedback(&self, _dweffect: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}
} // mod win_dragdrop

#[cfg(windows)]
pub use win_dragdrop::{
    cancel_active_drag, handle_incoming_drag_begin, handle_incoming_drag_cancel,
    hide_catcher, is_incoming_drag_active, start, stop, update_catcher_for_cursor,
    HAWK_CATCHER_LUP_TAG,
};

#[cfg(target_os = "linux")]
mod linux_dragdrop {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};

    static INCOMING_DRAG_ACTIVE: AtomicBool = AtomicBool::new(false);

    #[allow(dead_code)]
    pub const HAWK_CATCHER_LUP_TAG: usize = 0x4841_574C;

    #[allow(dead_code)]
    pub fn is_incoming_drag_active() -> bool {
        INCOMING_DRAG_ACTIVE.load(Ordering::Relaxed)
    }

    pub fn start() {}

    pub fn stop() {
        INCOMING_DRAG_ACTIVE.store(false, Ordering::SeqCst);
    }

    #[allow(dead_code)]
    pub fn update_catcher_for_cursor(_x: i32, _y: i32, _left_button_down: bool) {}

    pub fn hide_catcher() {}

    fn downloads_hawk_dir() -> PathBuf {
        dirs::download_dir()
            .unwrap_or_else(|| crate::core::home().join("Downloads"))
            .join("Hawk")
    }

    /// Linux receive-only handler: saves incoming dragged files into `~/Downloads/Hawk/`
    /// with live progress in the Transfers panel.
    pub fn handle_incoming_drag_begin(msg: &Value) {
        if !crate::kvm::is_active() {
            return;
        }
        let seq = msg.get("seq").and_then(Value::as_u64).unwrap_or(0);
        let Some(arr) = msg.get("files").and_then(Value::as_array) else { return };
        if seq == 0 || arr.is_empty() {
            return;
        }

        let mut files = Vec::with_capacity(arr.len());
        for item in arr {
            let Ok(mut entry) = serde_json::from_value::<VirtualFileEntry>(item.clone()) else {
                continue;
            };
            let Some(clean_rel) = vfiles::sanitize_incoming_rel_path(&entry.name) else {
                continue;
            };
            entry.name = clean_rel;
            files.push(entry);
        }
        if files.is_empty() {
            return;
        }

        INCOMING_DRAG_ACTIVE.store(true, Ordering::SeqCst);
        std::thread::spawn(move || {
            let dest = downloads_hawk_dir();
            if let Err(e) = vfiles::pull_offer_to_dir(seq, &files, &dest, true) {
                crate::kvm::diag_log(&format!("drag-drop Linux download failed: {e}"));
            }
            INCOMING_DRAG_ACTIVE.store(false, Ordering::SeqCst);
        });
    }

    pub fn handle_incoming_drag_cancel() {
        INCOMING_DRAG_ACTIVE.store(false, Ordering::SeqCst);
    }

    pub fn cancel_active_drag(notify_peer: bool) {
        let was = INCOMING_DRAG_ACTIVE.swap(false, Ordering::SeqCst);
        if was && notify_peer {
            link::send_high_json(&json!({ "type": "drag-cancel" }));
        }
    }
}

#[cfg(target_os = "linux")]
pub use linux_dragdrop::{
    cancel_active_drag, handle_incoming_drag_begin, handle_incoming_drag_cancel, hide_catcher,
    start, stop,
};
