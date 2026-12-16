//! The notch window: where it docks (the top or the bottom of a screen), dragging it, its height (Ajustes
//! grows it), and catching the mouse only over the island. WebView2 cannot pass clicks through its
//! transparent parts by itself, so a 30 Hz poll compares the cursor with the island's box (reported by the
//! page) and turns "ignore the mouse" on and off.

use crate::core::{self, emit, settings, WIN_H, WIN_W};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

pub const PANEL_H: f64 = 262.0;
static WIN_H_NOW: Mutex<f64> = Mutex::new(WIN_H); // logical; grows with the Ajustes panel
static DOCK: Mutex<Option<(f64, f64)>> = Mutex::new(None); // physical point where the notch was dropped
static ISLAND: Mutex<Vec<(f64, f64, f64, f64)>> = Mutex::new(Vec::new()); // clickable css px boxes in the window
static WANTS: AtomicBool = AtomicBool::new(false); // the page asked to keep the mouse (hovering, panel open)
static DRAGGING: AtomicBool = AtomicBool::new(false);
static GAME_HIDDEN: AtomicBool = AtomicBool::new(false); // behind a fullscreen app while gameMode is on

pub fn main_window() -> Option<WebviewWindow> { core::app().get_webview_window("main") }

/// Makes a window a plain borderless popup. Built with "no decorations", the windows still came out with a
/// title bar style (caption, system menu, min / max boxes); on a transparent window Windows 11 then paints
/// its caption buttons and a frosted system backdrop over the whole window. The window library puts that
/// style back whenever it touches the window (moving it, mouse pass-through), so a subclass takes the bits
/// out of every style change too. resizable: keep the resize border.
pub fn strip_frame(win: &WebviewWindow, resizable: bool) {
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_SYSTEMBACKDROP_TYPE};
    use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongW, SetWindowLongW, SetWindowPos, GWL_STYLE, STYLESTRUCT, SWP_FRAMECHANGED, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WM_NCACTIVATE, WM_NCPAINT, WM_STYLECHANGING, WS_CAPTION, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP,
        WS_SYSMENU, WS_THICKFRAME,
    };
    use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, WM_SIZE};
    /// rounded corners: Windows 11 does not round a borderless popup, so the window is cut to a rounded shape
    /// (radius in physical px); redone on every resize
    unsafe fn round(hwnd: HWND, radius: i32) {
        let mut r = windows::Win32::Foundation::RECT::default();
        if GetWindowRect(hwnd, &mut r).is_err() { return; }
        let rgn = CreateRoundRectRgn(0, 0, r.right - r.left + 1, r.bottom - r.top + 1, radius * 2, radius * 2);
        let _ = SetWindowRgn(hwnd, rgn, true); // Windows owns the region from here
    }
    // dwRefData: 0 = the notch; otherwise a WhatsApp / reply window (keeps the resize border) and its corner
    // radius in physical px
    unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, keep_resize: usize) -> LRESULT {
        if keep_resize != 0 && msg == WM_SIZE {
            let r = DefSubclassProc(hwnd, msg, wp, lp);
            round(hwnd, keep_resize as i32);
            return r;
        }
        if msg == WM_STYLECHANGING && wp.0 as i32 == GWL_STYLE.0 {
            let s = &mut *(lp.0 as *mut STYLESTRUCT);
            s.styleNew &= !(WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0);
            if keep_resize == 0 { s.styleNew &= !WS_THICKFRAME.0; }
            s.styleNew |= WS_POPUP.0;
        }
        // Another app taking the focus (opening WhatsApp, say) sends WM_NCACTIVATE; the default handling then
        // paints an old-style "Hawk" caption over the top of the window. lParam -1 = change the state, don't
        // paint; the two undocumented theme caption/frame messages are swallowed for the same reason.
        // Only the notch needs this: the WhatsApp / reply windows keep the normal handling, or they stop
        // taking the keyboard when opened.
        if keep_resize == 0 {
            if msg == WM_NCACTIVATE { return DefSubclassProc(hwnd, msg, wp, LPARAM(-1)); }
            if msg == 0x00AE || msg == 0x00AF { return LRESULT(0); } // WM_NCUAHDRAWCAPTION / WM_NCUAHDRAWFRAME
            if msg == WM_NCPAINT { return LRESULT(0); }
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    }
    let Ok(h) = win.hwnd() else { return };
    let hwnd = HWND(h.0 as _);
    unsafe {
        // 12 px corners at the window's scale (the pages round their border to match)
        let radius = if resizable { ((12.0 * win.scale_factor().unwrap_or(1.0)).round() as usize).max(1) } else { 0 };
        let _ = SetWindowSubclass(hwnd, Some(proc), 0x4841_4c4f, radius);
        let mut style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        style &= !(WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0);
        if !resizable { style &= !WS_THICKFRAME.0; }
        style |= WS_POPUP.0;
        SetWindowLongW(hwnd, GWL_STYLE, style as i32);
        let none: i32 = 1; // DWMSBT_NONE: no Mica / acrylic behind the window
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &none as *const i32 as *const _, 4);
        let _ = SetWindowPos(hwnd, HWND::default(), 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        if radius > 0 { round(hwnd, radius as i32); }
    }
    // The subclass above does not see the resizes (the window library's own subclass takes WM_SIZE first), so
    // dragging the border kept the old cut and the grown part of the page was invisible. Tauri's Resized event
    // always comes: the cut is redone there. A window with no cut (maximized by devkit::place) is left alone.
    if resizable {
        let raw = hwnd.0 as isize;
        let radius = ((12.0 * win.scale_factor().unwrap_or(1.0)).round() as i32).max(1);
        win.on_window_event(move |e| {
            if let tauri::WindowEvent::Resized(_) = e {
                use windows::Win32::Graphics::Gdi::{CreateRectRgn, DeleteObject, GetWindowRgn, RGN_ERROR};
                unsafe {
                    let hwnd = HWND(raw as _);
                    let probe = CreateRectRgn(0, 0, 0, 0);
                    let kind = GetWindowRgn(hwnd, probe);
                    let _ = DeleteObject(probe);
                    if kind != RGN_ERROR { round(hwnd, radius); }
                }
            }
        });
    }
}

/// Brings a window to the front with the keyboard, even when another app is in front (Windows only lets the
/// app the user is typing in hand the focus over, so Hawk joins that app's input for a moment). Retried a
/// moment later: a new WebView2 window is still loading its page when it is first shown.
pub fn take_focus(win: &WebviewWindow) {
    fn once(win: &WebviewWindow) {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
        use windows::Win32::UI::WindowsAndMessaging::{
            BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow, ShowWindow, SW_SHOW,
        };
        let Ok(h) = win.hwnd() else { return };
        let hwnd = HWND(h.0 as _);
        unsafe {
            let fg = GetForegroundWindow();
            if fg != hwnd {
                let me = GetCurrentThreadId();
                let them = GetWindowThreadProcessId(fg, None);
                let joined = them != 0 && them != me && AttachThreadInput(me, them, true).as_bool();
                let _ = ShowWindow(hwnd, SW_SHOW);
                let _ = BringWindowToTop(hwnd);
                let _ = SetForegroundWindow(hwnd);
                if joined { let _ = AttachThreadInput(me, them, false); }
            }
        }
        let _ = win.set_focus();
    }
    once(win);
    let w = win.clone();
    std::thread::spawn(move || {
        for ms in [150u64, 400] {
            std::thread::sleep(Duration::from_millis(ms));
            let w2 = w.clone();
            let _ = w.run_on_main_thread(move || once(&w2));
        }
    });
}

pub fn load_dock() {
    let p = std::fs::read_to_string(core::user_file("dock.json")).ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| Some((v.get("x")?.as_f64()?, v.get("y")?.as_f64()?)));
    *DOCK.lock().unwrap() = p;
}

pub(crate) struct Area { pub x: f64, pub y: f64, pub w: f64, pub h: f64, pub scale: f64 }

pub(crate) fn monitor_at(x: f64, y: f64) -> Option<tauri::Monitor> {
    let app = core::app();
    app.monitor_from_point(x, y).ok().flatten().or_else(|| app.primary_monitor().ok().flatten())
}
pub(crate) fn work_area(m: &tauri::Monitor) -> Area {
    let wa = m.work_area();
    Area { x: wa.position.x as f64, y: wa.position.y as f64, w: wa.size.width as f64, h: wa.size.height as f64, scale: m.scale_factor() }
}
/// Snaps a drop point to the top or the bottom of a work area (the bottom sits right above the Windows taskbar),
/// whichever is nearer: (edge, x, y) of the window there, centred on the drop point across.
fn dock_bounds(pt: (f64, f64), wa: &Area, w: f64, h: f64) -> (&'static str, f64, f64) {
    let edge = if pt.1 - wa.y <= wa.y + wa.h - pt.1 { "top" } else { "bottom" };
    let clamp = |v: f64, lo: f64, hi: f64| v.max(lo).min(hi.max(lo)).round();
    let x = clamp(pt.0 - w / 2.0, wa.x, wa.x + wa.w - w);
    let y = if edge == "top" { wa.y } else { wa.y + wa.h - h };
    (edge, x, y)
}

/// Snapped to the top or the bottom of the screen where it was dropped.
pub fn place_window() { place(false); }
/// slide: after a drag, the window glides to its edge (the rope pulling Hawk back) instead of jumping there
fn place(slide: bool) {
    let Some(win) = main_window() else { return };
    let h_logical = *WIN_H_NOW.lock().unwrap();
    let dock = DOCK.lock().unwrap().or_else(|| {
        let m = core::app().primary_monitor().ok().flatten()?;
        let wa = work_area(&m);
        Some((wa.x + wa.w / 2.0, wa.y))
    });
    let Some(pt) = dock else { return };
    let Some(m) = monitor_at(pt.0, pt.1) else { return };
    let wa = work_area(&m);
    let (w, h) = (WIN_W * wa.scale, (h_logical * wa.scale).min(wa.h));
    let (edge, x, y) = dock_bounds(pt, &wa, w, h);
    let _ = win.set_size(PhysicalSize::new(w as u32, h as u32));
    emit("edge", json!({ "edge": edge }));
    let from = win.outer_position().ok().filter(|_| slide);
    let Some(from) = from else {
        let _ = win.set_position(PhysicalPosition::new(x as i32, y as i32));
        return;
    };
    // ~0.32 s, easing out with a small overshoot: pulled in, it settles against the edge
    std::thread::spawn(move || {
        let (fx, fy) = (from.x as f64, from.y as f64);
        const STEPS: u32 = 20;
        for i in 1..=STEPS {
            let t = i as f64 / STEPS as f64;
            let (c1, c3) = (1.2, 2.2); // easeOutBack
            let e = 1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2);
            let _ = win.set_position(PhysicalPosition::new((fx + (x - fx) * e) as i32, (fy + (y - fy) * e) as i32));
            std::thread::sleep(Duration::from_millis(16));
        }
        let _ = win.set_position(PhysicalPosition::new(x as i32, y as i32));
    });
}

/// Ajustes asks for a taller panel (all its rows): the window grows with it, up to the screen.
/// Returns the panel height that fits (logical px).
pub fn panel_height(want: f64) -> f64 {
    let extra = WIN_H - PANEL_H; // room around the panel for its margin and glow
    let screen_h = main_window().and_then(|w| w.current_monitor().ok().flatten()).map(|m| work_area(&m)).map(|a| a.h / a.scale)
        .unwrap_or(1000.0);
    let panel = want.max(PANEL_H).min(screen_h - extra).round();
    let next = panel + extra;
    let changed = { let mut h = WIN_H_NOW.lock().unwrap(); let c = (*h - next).abs() > 0.5; *h = next; c };
    if changed { place_window(); }
    panel
}

pub fn set_island_rect(v: &Value) {
    let parse_box = |obj: &Value| {
        let g = |k: &str| obj.get(k).and_then(Value::as_f64).unwrap_or(0.0);
        (g("x"), g("y"), g("w"), g("h"))
    };
    let mut list = Vec::new();
    if let Some(arr) = v.get("rects").and_then(Value::as_array) {
        for item in arr {
            let b = parse_box(item);
            if b.2 > 0.0 && b.3 > 0.0 { list.push(b); }
        }
    }
    if list.is_empty() {
        let b = parse_box(v);
        if b.2 > 0.0 && b.3 > 0.0 { list.push(b); }
    }
    *ISLAND.lock().unwrap() = list;
}
pub fn set_interactive(on: bool) { WANTS.store(on, Ordering::Relaxed); }

/// is this screen point (physical px) on the notch? (the Coletor de Cor: a click on Hawk's eyes cancels it)
pub fn over_island(x: f64, y: f64) -> bool {
    let Some(win) = main_window() else { return false };
    let (Ok(p), Ok(s)) = (win.outer_position(), win.scale_factor()) else { return false };
    let rects = ISLAND.lock().unwrap().clone();
    let (cx, cy) = ((x - p.x as f64) / s, (y - p.y as f64) / s);
    rects.iter().any(|&(ix, iy, iw, ih)| iw > 0.0 && cx >= ix && cx <= ix + iw && cy >= iy && cy <= iy + ih)
}

pub fn focus(on: bool) {
    if let Some(w) = main_window() { if on { let _ = w.set_focus(); } }
}

/// where the rope is tied while Hawk hangs from the mouse: the window's top centre, this far down (logical px;
/// ui/renderer/drag.js draws the rope and the hanging notch from the same point)
const ROPE_TOP: f64 = 16.0;

/// the page's drag (only from the eyes): 'start' unhooks Hawk and the window follows the cursor, which holds the
/// rope at the window's top centre; 'end' docks it where it was dropped, sliding there
pub fn drag(phase: &str) {
    let Some(win) = main_window() else { return };
    if phase == "start" {
        let Ok(size) = win.outer_size() else { return };
        let scale = win.scale_factor().unwrap_or(1.0);
        let (ox, oy) = (size.width as f64 / 2.0, ROPE_TOP * scale);
        DRAGGING.store(true, Ordering::Relaxed);
        std::thread::spawn(move || {
            while DRAGGING.load(Ordering::Relaxed) {
                if let Ok(c) = core::app().cursor_position() {
                    let _ = win.set_position(PhysicalPosition::new((c.x - ox) as i32, (c.y - oy) as i32));
                }
                std::thread::sleep(Duration::from_millis(16));
            }
        });
    } else {
        DRAGGING.store(false, Ordering::Relaxed);
        if let Ok(c) = core::app().cursor_position() {
            *DOCK.lock().unwrap() = Some((c.x, c.y));
            let _ = std::fs::write(core::user_file("dock.json"), json!({ "x": c.x, "y": c.y }).to_string());
        }
        place(true);
    }
}

/// to the top of the "always on top" layer (no move, no resize, no focus)
pub fn keep_on_top(win: &WebviewWindow) { set_topmost(win, true); }

fn set_topmost(win: &WebviewWindow, on_top: bool) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE,
    };
    let Ok(h) = win.hwnd() else { return };
    let (insert_after, flags) = if on_top {
        (HWND_TOPMOST, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER)
    } else {
        (HWND_NOTOPMOST, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE)
    };
    unsafe { let _ = SetWindowPos(HWND(h.0 as _), insert_after, 0, 0, 0, 0, flags); }
}

pub fn is_game_hidden() -> bool { GAME_HIDDEN.load(Ordering::Relaxed) }
pub fn apply_game_hidden_to(win: &WebviewWindow) { set_topmost(win, false); }

fn apply_game_hidden(win: &WebviewWindow, hidden: bool) {
    let on_top = !hidden;
    set_topmost(win, on_top);
    for w in crate::notes::always_on_top_windows() { set_topmost(&w, on_top); }
    for w in crate::devkit::always_on_top_windows() { set_topmost(&w, on_top); }
}

pub fn set_game_mode(on: bool) {
    let Some(win) = main_window() else {
        if !on { GAME_HIDDEN.store(false, Ordering::SeqCst); }
        return;
    };
    if !on {
        if GAME_HIDDEN.swap(false, Ordering::SeqCst) {
            apply_game_hidden(&win, false);
        } else if !DRAGGING.load(Ordering::Relaxed) {
            keep_on_top(&win);
        }
        return;
    }
    if DRAGGING.load(Ordering::Relaxed) || WANTS.load(Ordering::Relaxed) { return; }
    let hidden = is_foreground_fullscreen(&win);
    if GAME_HIDDEN.swap(hidden, Ordering::SeqCst) != hidden {
        apply_game_hidden(&win, hidden);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rect { left: i32, top: i32, right: i32, bottom: i32 }

#[derive(Clone, Debug)]
struct WinInfo { rect: Rect, style: u32, class: String, pid: u32, quns_fullscreen: bool }

const DESKTOP_CLASSES: &[&str] = &["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"];

fn is_fullscreen_with_pids(fg: &WinInfo, monitor: Rect, notch_monitor: Rect, own: &[u32]) -> bool {
    if monitor != notch_monitor || monitor.right <= monitor.left || monitor.bottom <= monitor.top {
        return false;
    }
    if DESKTOP_CLASSES.iter().any(|c| c.eq_ignore_ascii_case(&fg.class))
        || fg.class == "HawkPickerFreeze"
        || fg.class == "HawkTextGrab"
        || own.contains(&fg.pid)
    {
        return false;
    }
    if fg.quns_fullscreen {
        return true;
    }
    let covers_monitor = fg.rect.left <= monitor.left + 1
        && fg.rect.top <= monitor.top + 1
        && fg.rect.right >= monitor.right - 1
        && fg.rect.bottom >= monitor.bottom - 1;
    const WS_CAPTION_MASK: u32 = 0x00C0_0000;
    const WS_THICKFRAME_MASK: u32 = 0x0004_0000;
    let borderless = (fg.style & WS_CAPTION_MASK) != WS_CAPTION_MASK
        || (fg.style & WS_THICKFRAME_MASK) != WS_THICKFRAME_MASK;
    covers_monitor && borderless
}

fn is_fullscreen(fg: WinInfo, monitor: Rect, notch_monitor: Rect) -> bool {
    is_fullscreen_with_pids(&fg, monitor, notch_monitor, &own_pids())
}

fn monitor_rect_of(hwnd: windows::Win32::Foundation::HWND) -> Option<Rect> {
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    unsafe {
        let hm = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if hm.0.is_null() { return None; }
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(hm, &mut mi).as_bool() { return None; }
        let r = mi.rcMonitor;
        Some(Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom })
    }
}

fn is_foreground_fullscreen(notch: &WebviewWindow) -> bool {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetForegroundWindow, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId, GWL_STYLE,
    };
    let Ok(h) = notch.hwnd() else { return false };
    let notch_hwnd = HWND(h.0 as _);
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() { return false; }
        let (Some(monitor), Some(notch_monitor)) = (monitor_rect_of(fg), monitor_rect_of(notch_hwnd)) else {
            return false;
        };
        if monitor != notch_monitor { return false; }
        let mut wr = RECT::default();
        if GetWindowRect(fg, &mut wr).is_err() { return false; }
        let style = GetWindowLongW(fg, GWL_STYLE) as u32;
        let mut buf = [0u16; 64];
        let n = GetClassNameW(fg, &mut buf).max(0) as usize;
        let class = String::from_utf16_lossy(&buf[..n]);
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        let quns_fullscreen = SHQueryUserNotificationState()
            .map(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_PRESENTATION_MODE)
            .unwrap_or(false);
        let info = WinInfo {
            rect: Rect { left: wr.left, top: wr.top, right: wr.right, bottom: wr.bottom },
            style,
            class,
            pid,
            quns_fullscreen,
        };
        is_fullscreen(info, monitor, notch_monitor)
    }
}

/// Hawk's own processes: hawk.exe and everything started under it. WebView2 (msedgewebview2.exe) runs there,
/// and it is WebView2 that opens the pages' tooltips (title="…") and the native colour dialog (<input type=color>).
fn own_pids() -> Vec<u32> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
    let me = std::process::id();
    let mut pairs = vec![];
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return vec![me] };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        if Process32FirstW(snap, &mut e).is_ok() {
            loop {
                pairs.push((e.th32ProcessID, e.th32ParentProcessID));
                if Process32NextW(snap, &mut e).is_err() { break }
            }
        }
        let _ = CloseHandle(snap);
    }
    let mut own = vec![me];
    loop {
        let n = own.len();
        for &(p, parent) in &pairs { if own.contains(&parent) && !own.contains(&p) { own.push(p) } }
        if own.len() == n { break }
    }
    own
}

/// The periodic "back on top", respecting Hawk's own windows. It only acts when a window of another app is in
/// front of Hawk; then Hawk goes to the top and everything of its own that was in front of it (its other windows,
/// the tooltips and the colour dialog) goes back in front, in the same order. The full-screen freezes of the
/// colour and text grabbers are meant to stay under Hawk: they are left where they are.
fn keep_on_top_respecting_own(win: &WebviewWindow) {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetTopWindow, GetWindow, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible, SetWindowPos, GW_HWNDNEXT,
        HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    };
    let Ok(h) = win.hwnd() else { return };
    let me = HWND(h.0 as _);
    let own = own_pids();
    let (mut mine, mut foreign) = (vec![], false);
    unsafe {
        let mut area = RECT::default();
        if GetWindowRect(me, &mut area).is_err() { return }
        // a window counts only where it really covers Hawk (Explorer keeps empty helper windows on top)
        let covers = |w: HWND| {
            let mut r = RECT::default();
            GetWindowRect(w, &mut r).is_ok() && r.right > r.left && r.bottom > r.top
                && r.left < area.right && r.right > area.left && r.top < area.bottom && r.bottom > area.top
        };
        let mut w = GetTopWindow(HWND::default()).unwrap_or_default();
        while !w.0.is_null() && w != me {
            if IsWindowVisible(w).as_bool() && covers(w) {
                let mut pid = 0u32;
                GetWindowThreadProcessId(w, Some(&mut pid));
                if own.contains(&pid) {
                    let mut class = [0u16; 64];
                    let n = GetClassNameW(w, &mut class).max(0) as usize;
                    let class = String::from_utf16_lossy(&class[..n]);
                    if class != "HawkPickerFreeze" && class != "HawkTextGrab" { mine.push(w); }
                } else {
                    foreign = true;
                }
            }
            w = GetWindow(w, GW_HWNDNEXT).unwrap_or_default();
        }
        if !foreign { return } // only Hawk's own things in front of it: nothing to do
        keep_on_top(win);
        for w in mine.iter().rev() {
            let _ = SetWindowPos(*w, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

pub fn create_window() -> tauri::Result<()> {
    let app = core::app();
    let win = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("renderer/index.html".into()))
        .title("Hawk")
        .inner_size(WIN_W, WIN_H)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .build()?;
    strip_frame(&win, false);
    let _ = win.set_ignore_cursor_events(true);
    // a file dragged onto the island (the window only catches the mouse over it): the Conversão de arquivos
    // (conv.rs, ui/renderer/convert.js) gets "conv-drag" { phase: enter | leave | drop, paths }
    win.on_window_event(|e| {
        if let tauri::WindowEvent::DragDrop(d) = e {
            let (phase, paths) = match d {
                tauri::DragDropEvent::Enter { paths, .. } => ("enter", paths.clone()),
                tauri::DragDropEvent::Drop { paths, .. } => ("drop", paths.clone()),
                tauri::DragDropEvent::Leave => ("leave", Vec::new()),
                _ => return,
            };
            if crate::conv::enabled() { emit("conv-drag", json!({ "phase": phase, "paths": paths })); }
        }
    });
    place_window();
    // mouse over the island <-> clicks pass through; and staying on top of other apps
    std::thread::spawn(|| {
        let mut ignoring = true;
        let mut tick = 0u32;
        loop {
            std::thread::sleep(Duration::from_millis(33));
            let Some(win) = main_window() else { continue };
            let inside = (|| {
                let c = core::app().cursor_position().ok()?;
                let p = win.outer_position().ok()?;
                let s = win.scale_factor().ok()?;
                let rects = ISLAND.lock().unwrap().clone();
                let (cx, cy) = ((c.x - p.x as f64) / s, (c.y - p.y as f64) / s);
                Some(rects.iter().any(|&(x, y, w, h)| w > 0.0 && cx >= x - 1.0 && cx <= x + w + 1.0 && cy >= y - 1.0 && cy <= y + h + 1.0))
            })().unwrap_or(false);
            let catch = inside || WANTS.load(Ordering::Relaxed) || DRAGGING.load(Ordering::Relaxed);
            if catch == ignoring {
                ignoring = !catch;
                let _ = win.set_ignore_cursor_events(ignoring);
            }
            tick += 1;
            // Hawk stays above every other app: their "always on top" windows (and the taskbar, clicked)
            // can get over it; twice a second it goes back to the top of that layer, without taking the focus,
            // but never over its own windows, tooltips and dialogs (see keep_on_top_respecting_own)
            if tick % 15 == 0 && !DRAGGING.load(Ordering::Relaxed) {
                if core::flag("gameMode") {
                    if !WANTS.load(Ordering::Relaxed) {
                        let hidden = is_foreground_fullscreen(&win);
                        if GAME_HIDDEN.swap(hidden, Ordering::SeqCst) != hidden {
                            apply_game_hidden(&win, hidden);
                        }
                        if !hidden {
                            keep_on_top_respecting_own(&win);
                        }
                    }
                } else {
                    if GAME_HIDDEN.swap(false, Ordering::SeqCst) {
                        apply_game_hidden(&win, false);
                    }
                    keep_on_top_respecting_own(&win);
                }
            }
        }
    });
    let _ = settings(); // make sure the defaults exist before the page asks
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MON1: Rect = Rect { left: 0, top: 0, right: 1920, bottom: 1080 };
    const MON2: Rect = Rect { left: 1920, top: 0, right: 3840, bottom: 1080 };
    const WS_CAPTION: u32 = 0x00C0_0000;
    const WS_THICKFRAME: u32 = 0x0004_0000;
    const WS_POPUP: u32 = 0x8000_0000;

    fn sample(rect: Rect, style: u32, class: &str, pid: u32, quns: bool) -> WinInfo {
        WinInfo { rect, style, class: class.to_string(), pid, quns_fullscreen: quns }
    }

    #[test]
    fn fullscreen_detection_handles_borderless_maximized_and_quns() {
        // Whole monitor without frame (borderless fullscreen / F11 video) -> true (with 1px tolerance)
        assert!(is_fullscreen_with_pids(&sample(MON1, WS_POPUP, "Chrome_WidgetWin_1", 4242, false), MON1, MON1, &[100]));
        assert!(is_fullscreen_with_pids(
            &sample(Rect { left: 1, top: 1, right: 1919, bottom: 1079 }, WS_POPUP | WS_THICKFRAME, "UnityWndClass", 4242, false),
            MON1,
            MON1,
            &[100],
        ));
        // Framed maximized window with auto-hide taskbar covering full monitor -> false
        assert!(!is_fullscreen_with_pids(
            &sample(MON1, WS_CAPTION | WS_THICKFRAME, "ApplicationFrameWindow", 4242, false),
            MON1,
            MON1,
            &[100],
        ));
        // QUNS exclusive Direct3D / presentation mode on same monitor -> true
        assert!(is_fullscreen_with_pids(
            &sample(Rect { left: 0, top: 0, right: 100, bottom: 100 }, WS_CAPTION | WS_THICKFRAME, "UnrealWindow", 4242, true),
            MON1,
            MON1,
            &[100],
        ));
    }

    #[test]
    fn desktop_taskbar_other_monitor_and_own_windows_do_not_trigger() {
        for cls in DESKTOP_CLASSES {
            assert!(!is_fullscreen_with_pids(&sample(MON1, WS_POPUP, cls, 500, true), MON1, MON1, &[100]));
        }
        // Fullscreen game on monitor 2 leaves notch on monitor 1 on top
        assert!(!is_fullscreen_with_pids(&sample(MON2, WS_POPUP, "GameWnd", 4242, true), MON2, MON1, &[100]));
        // Own Hawk process and its fullscreen grabbers never count as foreign fullscreen
        let my_pid = std::process::id();
        assert!(!is_fullscreen(sample(MON1, WS_POPUP, "HawkPickerFreeze", my_pid, false), MON1, MON1));
        assert!(!is_fullscreen_with_pids(&sample(MON1, WS_POPUP, "HawkTextGrab", 4242, false), MON1, MON1, &[100]));
        assert!(!is_fullscreen_with_pids(&sample(MON1, WS_POPUP, "WebView2", 100, false), MON1, MON1, &[100]));
    }
}
