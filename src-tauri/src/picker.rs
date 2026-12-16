//! Coletor de Cor (Ctrl+Alt+C, shortcuts.rs): the colour of any pixel on the screen.
//! Turned on, it takes a snapshot of the whole screen (all monitors) in memory and shows it full screen, as if it
//! were the screen itself, under Hawk: the colours come from that still picture. While it is on:
//!   - the colour under the mouse, 30 times a second: the eyes take it and the notch shows HEX / RGB
//!   - a magnifier next to the cursor from the start, to aim at one exact pixel: wheel forward zooms in, wheel
//!     back zooms out (5 steps; it never closes). The mouse keeps moving freely all the time
//!   - left click: takes the colour, straight to the clipboard (HEX without #); a click on Hawk's eyes, or Esc, cancels
//! The snapshot lives in memory only (nothing is written to disk) and is freed as soon as the picker ends.
//! The last 8 colours taken are kept in memory only (they go away when Hawk closes), newest first;
//! Ctrl+Alt+V shows them (shortcuts.rs -> "picker-list-show").
//! Global low-level mouse / keyboard hooks catch the wheel, the click and Esc only while the picker is on.
//! Events: "picker" { on, hex, r, g, b, zoom, n, px: [hex...] } live; "picker-picked" { hex, r, g, b, list }.

use crate::core::{self, emit};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, EndPaint, GetDC, GetDIBits,
    GetPixel, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS, HBITMAP, HDC,
    HGDIOBJ, PAINTSTRUCT, SRCCOPY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW,
    GetSystemMetrics, LoadCursorW, PostThreadMessageW, RegisterClassW, SetWindowsHookExW, ShowWindow, TranslateMessage,
    UnhookWindowsHookEx, HHOOK, IDC_CROSS, KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
    SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_SHOWNOACTIVATE, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_ERASEBKGND, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEWHEEL, WM_PAINT, WM_QUIT, WM_SYSKEYDOWN, WNDCLASSW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

pub const LABEL: &str = "picker";
const MAX_COLORS: usize = 8;
/// zoom step -> how many pixels across the magnifier shows (it is always the same size on screen). The
/// magnifier is open from the start at step 1; the wheel moves between 1 (widest) and 5 (closest).
const SPAN: [i32; 6] = [0, 21, 15, 11, 7, 5];
const ZOOM_MIN: i32 = 1;
const ZOOM_MAX: i32 = 5;

static ACTIVE: AtomicBool = AtomicBool::new(false);
static ZOOM: AtomicI32 = AtomicI32::new(0);
static HOOK_THREAD: AtomicU32 = AtomicU32::new(0);
static UP_PENDING: AtomicBool = AtomicBool::new(false); // the click's button-up is swallowed too
static COLORS: Mutex<Vec<Value>> = Mutex::new(Vec::new());

/// the screen snapshot: a memory DC holding the whole virtual screen, and where that screen starts
struct Snap { dc: isize, bmp: isize, old: isize, x: i32, y: i32, w: i32, h: i32 }
static SNAP: Mutex<Option<Snap>> = Mutex::new(None);
static FREEZE_HWND: AtomicIsize = AtomicIsize::new(0);

pub fn list() -> Value { Value::Array(COLORS.lock().unwrap().clone()) }
pub fn active() -> bool { ACTIVE.load(Ordering::SeqCst) }

/// the shortcut: on, or off (cancel) when it is already on
pub fn toggle() { if active() { cancel(); } else { start(); } }

fn start() {
    if crate::ocr::active() { return; } // one capture at a time (Coletor de texto)
    if ACTIVE.swap(true, Ordering::SeqCst) { return; }
    ZOOM.store(ZOOM_MIN, Ordering::SeqCst); // the magnifier is there from the start
    take_snapshot(); // before anything of the picker shows on the screen
    std::thread::spawn(hook_thread);
    std::thread::spawn(|| {
        use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
        let down = |vk: i32| unsafe { GetAsyncKeyState(vk) } < 0;
        // a fallback for the hooks: Windows may drop a low-level hook without a word (it did with the
        // keyboard one), which left the picker on with no way out. Esc and the left button are also read here.
        let (mut esc_was, mut left_was) = (down(0x1B), down(0x01));
        let mut last = String::new();
        while active() {
            if let Some(s) = sample() {
                let key = s.to_string();
                if key != last && active() { emit("picker", s); last = key; }
            }
            let (esc, left) = (down(0x1B), down(0x01));
            if esc && !esc_was { cancel(); break; }
            if left && !left_was {
                let mut pt = POINT::default();
                let on_eyes = unsafe { GetCursorPos(&mut pt).is_ok() } && crate::window::over_island(pt.x as f64, pt.y as f64);
                if on_eyes { cancel(); } else { pick(); } // no-ops when the hook already did it
                break;
            }
            esc_was = esc;
            left_was = left;
            std::thread::sleep(Duration::from_millis(33));
        }
    });
}

fn stop_hooks() {
    let tid = HOOK_THREAD.swap(0, Ordering::SeqCst);
    if tid != 0 { unsafe { let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0)); } }
}

pub fn cancel() {
    if !ACTIVE.swap(false, Ordering::SeqCst) { return; }
    ZOOM.store(0, Ordering::SeqCst);
    // a click on the eyes: the hooks go once its button-up was swallowed (or it would open the panel)
    if !UP_PENDING.load(Ordering::SeqCst) { stop_hooks(); }
    hide_magnifier();
    emit("picker", json!({ "on": false }));
    safety_stop();
}

/// the hooks and the frozen screen never outlive the picker, even if a button-up never comes
fn safety_stop() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(1500));
        if !active() { UP_PENDING.store(false, Ordering::SeqCst); stop_hooks(); }
    });
}

/// left click: the colour under the mouse joins the list (newest first, at most 8) and the picker ends
fn pick() {
    let Some(s) = sample() else { cancel(); return };
    if !ACTIVE.swap(false, Ordering::SeqCst) { return; }
    ZOOM.store(0, Ordering::SeqCst);
    hide_magnifier();
    let item = json!({ "hex": s["hex"], "r": s["r"], "g": s["g"], "b": s["b"] });
    let list = {
        let mut c = COLORS.lock().unwrap();
        c.retain(|x| x["hex"] != item["hex"]);
        c.insert(0, item.clone());
        c.truncate(MAX_COLORS);
        c.clone()
    };
    // straight to the clipboard (the HEX without the #, like the list's copy button): Ctrl+V pastes it
    let copied = copy(item["hex"].as_str().unwrap_or("").trim_start_matches('#'));
    emit("picker", json!({ "on": false }));
    emit("picker-picked", json!({ "hex": item["hex"], "r": item["r"], "g": item["g"], "b": item["b"], "list": list, "copied": copied }));
    safety_stop();
}

// ---------------------------------------------------------------- the snapshot

fn take_snapshot() {
    unsafe {
        let (x, y) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
        let (w, h) = (GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
        let screen = GetDC(HWND::default());
        let dc = CreateCompatibleDC(screen);
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(dc, bmp);
        let _ = BitBlt(dc, 0, 0, w, h, screen, x, y, SRCCOPY | CAPTUREBLT);
        ReleaseDC(HWND::default(), screen);
        free_snapshot();
        *SNAP.lock().unwrap() = Some(Snap { dc: dc.0 as isize, bmp: bmp.0 as isize, old: old.0 as isize, x, y, w, h });
    }
}
fn free_snapshot() {
    if let Some(s) = SNAP.lock().unwrap().take() {
        unsafe {
            let dc = HDC(s.dc as _);
            SelectObject(dc, HGDIOBJ(s.old as _));
            let _ = DeleteObject(HBITMAP(s.bmp as _));
            let _ = DeleteDC(dc);
        }
    }
}

/// the pixel under the mouse (and, zoomed, the square around it), read from the snapshot
fn sample() -> Option<Value> {
    unsafe {
        let mut pt = POINT::default();
        GetCursorPos(&mut pt).ok()?;
        let snap = SNAP.lock().unwrap();
        let (dc, ox, oy, live) = match &*snap {
            Some(s) => (HDC(s.dc as _), s.x, s.y, false),
            None => (GetDC(HWND::default()), 0, 0, true),
        };
        let (sx, sy) = (pt.x - ox, pt.y - oy);
        let c = GetPixel(dc, sx, sy).0;
        let (r, g, b) = ((c & 0xFF) as u8, ((c >> 8) & 0xFF) as u8, ((c >> 16) & 0xFF) as u8);
        let zoom = ZOOM.load(Ordering::SeqCst).clamp(0, ZOOM_MAX);
        let mut px: Vec<String> = Vec::new();
        let n = SPAN[zoom as usize];
        if n > 0 {
            let mem = CreateCompatibleDC(dc);
            let bmp = CreateCompatibleBitmap(dc, n, n);
            let old = SelectObject(mem, bmp);
            let _ = BitBlt(mem, 0, 0, n, n, dc, sx - n / 2, sy - n / 2, SRCCOPY);
            let mut info = BITMAPINFO::default();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: n, biHeight: -n, biPlanes: 1, biBitCount: 32,
                biCompression: BI_RGB.0, ..Default::default()
            };
            let mut buf = vec![0u8; (n * n * 4) as usize];
            GetDIBits(mem, bmp, 0, n as u32, Some(buf.as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS);
            SelectObject(mem, old);
            let _ = DeleteObject(bmp);
            let _ = DeleteDC(mem);
            px = buf.chunks(4).map(|p| format!("#{:02X}{:02X}{:02X}", p[2], p[1], p[0])).collect();
        }
        if live { ReleaseDC(HWND::default(), dc); }
        drop(snap);
        place_magnifier(pt, zoom);
        Some(json!({ "on": true, "hex": format!("#{r:02X}{g:02X}{b:02X}"), "r": r, "g": g, "b": b, "zoom": zoom, "n": n, "px": px }))
    }
}

// ---------------------------------------------------------------- the frozen screen (a plain window showing the snapshot)

unsafe extern "system" fn freeze_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            if let Some(s) = &*SNAP.lock().unwrap() { let _ = BitBlt(hdc, 0, 0, s.w, s.h, HDC(s.dc as _), 0, 0, SRCCOPY); }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        // the wheel reaches the frozen screen only if the mouse hook is gone: the same zoom then
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) & 0xFFFF) as u16 as i16;
            let z = ZOOM.load(Ordering::SeqCst);
            ZOOM.store((if delta > 0 { z + 1 } else { z - 1 }).clamp(ZOOM_MIN, ZOOM_MAX), Ordering::SeqCst);
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(3), // MA_NOACTIVATE: the window under it keeps the focus
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// shown right above everything but Hawk (and the magnifier), on the hook thread (it pumps its messages)
unsafe fn show_freeze(hmod: windows::Win32::Foundation::HINSTANCE) {
    let Some((x, y, w, h)) = SNAP.lock().unwrap().as_ref().map(|s| (s.x, s.y, s.w, s.h)) else { return };
    static REGISTERED: std::sync::Once = std::sync::Once::new();
    REGISTERED.call_once(|| {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(freeze_proc),
            hInstance: hmod,
            hCursor: LoadCursorW(windows::Win32::Foundation::HINSTANCE::default(), IDC_CROSS).unwrap_or_default(),
            lpszClassName: w!("HawkPickerFreeze"),
            ..Default::default()
        };
        RegisterClassW(&wc);
    });
    let Ok(hwnd) = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("HawkPickerFreeze"), w!("Hawk · Coletor de Cor"),
        WS_POPUP, x, y, w, h, HWND::default(), windows::Win32::UI::WindowsAndMessaging::HMENU::default(), hmod, None) else { return };
    let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    FREEZE_HWND.store(hwnd.0 as isize, Ordering::SeqCst);
    // Hawk (and its magnifier) above the frozen screen
    if let Some(m) = crate::window::main_window() { crate::window::keep_on_top(&m); }
    if let Some(p) = core::app().get_webview_window(LABEL) { crate::window::keep_on_top(&p); }
}

// ---------------------------------------------------------------- the magnifier window

fn place_magnifier(pt: POINT, zoom: i32) {
    let app = core::app();
    if zoom == 0 || !active() { hide_magnifier(); return; }
    let win = match app.get_webview_window(LABEL) {
        Some(w) => w,
        None => {
            let Ok(w) = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("picker/picker.html".into()))
                .title("Hawk · Coletor de Cor").inner_size(176.0, 204.0).decorations(false).transparent(true).shadow(false)
                .resizable(false).always_on_top(true).skip_taskbar(true).focused(false).visible(false).build() else { return };
            crate::window::strip_frame(&w, false);
            let _ = w.set_ignore_cursor_events(true);
            if let Ok(h) = w.hwnd() {
                // left out of screen captures (the snapshot of the next Coletor de Cor never has it)
                use windows::Win32::UI::WindowsAndMessaging::{SetWindowDisplayAffinity, WINDOW_DISPLAY_AFFINITY};
                unsafe { let _ = SetWindowDisplayAffinity(HWND(h.0 as _), WINDOW_DISPLAY_AFFINITY(0x11)); }
            }
            w
        }
    };
    // beside the cursor, flipped to the other side near the screen's edge
    let size = win.outer_size().map(|s| (s.width as i32, s.height as i32)).unwrap_or((220, 255));
    let mon = app.monitor_from_point(pt.x as f64, pt.y as f64).ok().flatten();
    let (mx, my, mw, mh) = mon.map(|m| (m.position().x, m.position().y, m.size().width as i32, m.size().height as i32)).unwrap_or((0, 0, 1 << 15, 1 << 15));
    let mut x = pt.x + 28;
    let mut y = pt.y + 28;
    if x + size.0 > mx + mw { x = pt.x - 28 - size.0; }
    if y + size.1 > my + mh { y = pt.y - 28 - size.1; }
    let _ = win.set_position(PhysicalPosition::new(x, y));
    if !active() { hide_magnifier(); return; } // ended meanwhile (a click): it must not come back
    if !win.is_visible().unwrap_or(false) {
        let _ = win.show();
        crate::window::strip_frame(&win, false); // showing a hidden window puts its title bar style back
        crate::window::keep_on_top(&win);
    }
}
fn hide_magnifier() {
    if let Some(w) = core::app().get_webview_window(LABEL) { let _ = w.hide(); }
}

// ---------------------------------------------------------------- the hooks (wheel, click, Esc)

unsafe extern "system" fn mouse_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 {
        let msg = wp.0 as u32;
        let info = &*(lp.0 as *const MSLLHOOKSTRUCT);
        if active() {
            if msg == WM_MOUSEWHEEL {
                let delta = (info.mouseData >> 16) as u16 as i16;
                // forward: closer; back: wider (the magnifier stays open)
                let z = ZOOM.load(Ordering::SeqCst);
                let next = if delta > 0 { z + 1 } else { z - 1 };
                ZOOM.store(next.clamp(ZOOM_MIN, ZOOM_MAX), Ordering::SeqCst);
                return LRESULT(1);
            }
            if msg == WM_LBUTTONDOWN {
                UP_PENDING.store(true, Ordering::SeqCst);
                // on Hawk's eyes: cancel; anywhere else: take the colour
                if crate::window::over_island(info.pt.x as f64, info.pt.y as f64) { std::thread::spawn(cancel); } else { std::thread::spawn(pick); }
                return LRESULT(1);
            }
        }
        if msg == WM_LBUTTONUP && UP_PENDING.swap(false, Ordering::SeqCst) {
            stop_hooks(); // the click is over: the hooks (and the frozen screen) can go
            return LRESULT(1);
        }
    }
    CallNextHookEx(HHOOK::default(), code, wp, lp)
}

unsafe extern "system" fn key_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 && active() {
        let msg = wp.0 as u32;
        let info = &*(lp.0 as *const KBDLLHOOKSTRUCT);
        if (msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN) && info.vkCode == 0x1B {
            std::thread::spawn(cancel);
            return LRESULT(1);
        }
    }
    CallNextHookEx(HHOOK::default(), code, wp, lp)
}

fn hook_thread() {
    unsafe {
        HOOK_THREAD.store(GetCurrentThreadId(), Ordering::SeqCst);
        let module = GetModuleHandleW(windows::core::PCWSTR::null()).ok();
        let hmod = module.map(|m| windows::Win32::Foundation::HINSTANCE(m.0)).unwrap_or_default();
        show_freeze(hmod);
        let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), hmod, 0).ok();
        let keys = SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_proc), hmod, 0).ok();
        if mouse.is_none() { core::log_launch("picker: the mouse hook could not be set"); }
        if keys.is_none() { core::log_launch("picker: the keyboard hook could not be set"); }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
            if !active() && !UP_PENDING.load(Ordering::SeqCst) { break; } // ended (Esc, eyes, shortcut)
        }
        if let Some(h) = mouse { let _ = UnhookWindowsHookEx(h); }
        if let Some(h) = keys { let _ = UnhookWindowsHookEx(h); }
        let f = FREEZE_HWND.swap(0, Ordering::SeqCst);
        if f != 0 { let _ = DestroyWindow(HWND(f as _)); }
        free_snapshot(); // the snapshot is gone: nothing of it stays in memory or on disk
        HOOK_THREAD.store(0, Ordering::SeqCst);
    }
}

// ---------------------------------------------------------------- copy

/// puts text on the clipboard (the copy button of a colour)
pub fn copy(text: &str) -> bool {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        if OpenClipboard(HWND::default()).is_err() { return false; }
        let _ = EmptyClipboard();
        let ok = (|| {
            let mem = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2).ok()?;
            let p = GlobalLock(mem) as *mut u16;
            if p.is_null() { return None; }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), p, wide.len());
            let _ = GlobalUnlock(mem);
            SetClipboardData(13, HANDLE(mem.0)).ok() // CF_UNICODETEXT
        })().is_some();
        let _ = CloseClipboard();
        ok
    }
}
