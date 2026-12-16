//! Coletor de texto (Ctrl+Alt+T, shortcuts.rs): the text of any part of the screen, read with Windows' own
//! OCR (Windows.Media.Ocr, the engine Text Grab uses: github.com/TheJoeFin/Text-Grab), offline, in the
//! languages installed in Windows. Works like the Coletor de Cor (picker.rs):
//!   - the shortcut takes a snapshot of the whole screen (all monitors) in memory and shows it full screen,
//!     dimmed, under Hawk; the mouse is a crosshair
//!   - press and drag the left button: a rectangle (the screen shows through it); release: the text inside is
//!     read, put on the clipboard (Ctrl+V pastes it) and joins the list
//!   - the right button while the left is held: that selection is dropped, the crosshair stays for another
//!   - Esc or the shortcut again: leaves without reading anything
//! The snapshot lives in memory only and is freed as soon as the selection ends. The last 6 texts are kept in
//! memory only (they go away when Hawk closes), newest first; Ctrl+Alt+Y shows them ("ocr-list-show").
//! Events: "ocr" { on } (the hint under Hawk), "ocr-done" { ok, text, list | error }, "ocr-view" (the text window).

use crate::core::{self, emit};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateSolidBrush, DeleteDC, DeleteObject, EndPaint,
    FrameRect, GetDC, GetDIBits, InvalidateRect, ReleaseDC, SelectObject, SetDIBits, SetStretchBltMode, StretchBlt,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS, HALFTONE, HBITMAP, HDC, HGDIOBJ, PAINTSTRUCT, SRCCOPY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, GetSystemMetrics,
    LoadCursorW, PostQuitMessage, PostThreadMessageW, RegisterClassW, SetWindowsHookExW, ShowWindow, TranslateMessage,
    UnhookWindowsHookEx, HHOOK, IDC_CROSS, KBDLLHOOKSTRUCT, MSG, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN, SW_SHOWNOACTIVATE, WH_KEYBOARD_LL, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_PAINT, WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN, WNDCLASSW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

pub const VIEW_LABEL: &str = "ocrtext";
const MAX_TEXTS: usize = 6;
/// how dark the screen gets outside the selection (0-256: 256 = untouched)
const DIM: u32 = 150;

static ACTIVE: AtomicBool = AtomicBool::new(false);
/// the same selection screen serves the Captura de Tela (Ctrl+Alt+S, shot.rs): the box is not read, it opens
/// in the annotation window
static SHOT: AtomicBool = AtomicBool::new(false);
static UI_THREAD: AtomicU32 = AtomicU32::new(0);
static TEXTS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static VIEW: Mutex<String> = Mutex::new(String::new());

/// the snapshot (as on screen) and a dimmed copy of it, as memory DCs; where the virtual screen starts
struct Snap { dc: isize, bmp: isize, old: isize, dim: isize, dim_bmp: isize, dim_old: isize, x: i32, y: i32, w: i32, h: i32 }
static SNAP: Mutex<Option<Snap>> = Mutex::new(None);
/// the selection being dragged: anchor and current point (window = snapshot coordinates)
static SEL: Mutex<Option<(i32, i32, i32, i32)>> = Mutex::new(None);

pub fn active() -> bool { ACTIVE.load(Ordering::SeqCst) }
pub fn list() -> Value { json!(TEXTS.lock().unwrap().clone()) }

/// the shortcut: on, or off (cancel) when it is already on
pub fn toggle() { if active() { cancel(); } else { start(false); } }
/// the Captura de Tela's shortcut / card: the same, the box going to the annotation window
pub fn toggle_shot() { if active() { cancel(); } else { start(true); } }
fn mode() -> &'static str { if SHOT.load(Ordering::SeqCst) { "shot" } else { "text" } }

fn start(shot: bool) {
    if crate::picker::active() { return; } // one capture at a time
    if ACTIVE.swap(true, Ordering::SeqCst) { return; }
    SHOT.store(shot, Ordering::SeqCst);
    *SEL.lock().unwrap() = None;
    // Captura de Tela: Hawk (the notch, and an annotation window still open) leaves the screen for the
    // snapshot, so the print has what is behind it; back right after
    let hidden = if shot { hide_hawk() } else { Vec::new() };
    take_snapshot();
    for h in hidden { unsafe { let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(h, windows::Win32::UI::WindowsAndMessaging::SW_SHOWNOACTIVATE); } }
    std::thread::spawn(ui_thread);
    // a fallback for the keyboard hook (it does not always see the Esc, e.g. with Hawk's own window focused)
    std::thread::spawn(|| {
        use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
        let down = || unsafe { GetAsyncKeyState(0x1B) } < 0;
        let mut was = down();
        while active() {
            let now = down();
            if now && !was { cancel(); break; }
            was = now;
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
    });
    emit("ocr", json!({ "on": true, "mode": mode() }));
}

/// leaves without reading anything (Esc, the shortcut again, the function turned off)
pub fn cancel() {
    if !ACTIVE.swap(false, Ordering::SeqCst) { return; }
    quit_ui();
    emit("ocr", json!({ "on": false, "mode": mode() }));
}

fn quit_ui() {
    let tid = UI_THREAD.swap(0, Ordering::SeqCst);
    if tid != 0 { unsafe { let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0)); } }
}

// ---------------------------------------------------------------- the snapshot

/// hides Hawk's visible windows that would show in a Captura de Tela and waits until the compositor has
/// drawn the screen without them; returns them, to be shown again
fn hide_hawk() -> Vec<HWND> {
    use windows::Win32::UI::WindowsAndMessaging::{IsWindowVisible, SW_HIDE};
    let app = core::app();
    let mut out = Vec::new();
    for label in ["main", crate::shot::LABEL] {
        let Some(w) = app.get_webview_window(label) else { continue };
        let Ok(h) = w.hwnd() else { continue };
        let h = HWND(h.0 as _);
        unsafe {
            if !IsWindowVisible(h).as_bool() { continue; }
            let _ = ShowWindow(h, SW_HIDE);
        }
        out.push(h);
    }
    if !out.is_empty() {
        // two composed frames (DwmFlush waits for the next one), then a moment for safety
        unsafe { for _ in 0..2 { let _ = windows::Win32::Graphics::Dwm::DwmFlush(); } }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    out
}

fn take_snapshot() {
    unsafe {
        let (x, y) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
        let (w, h) = (GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
        let screen = GetDC(HWND::default());
        let dc = CreateCompatibleDC(screen);
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(dc, bmp);
        let _ = BitBlt(dc, 0, 0, w, h, screen, x, y, SRCCOPY | CAPTUREBLT);
        // the dimmed copy: the same pixels, darker
        let mut info = bmi(w, h);
        let mut px = vec![0u8; (w as usize) * (h as usize) * 4];
        GetDIBits(dc, bmp, 0, h as u32, Some(px.as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS);
        for c in px.chunks_exact_mut(4) {
            c[0] = ((c[0] as u32 * DIM) >> 8) as u8;
            c[1] = ((c[1] as u32 * DIM) >> 8) as u8;
            c[2] = ((c[2] as u32 * DIM) >> 8) as u8;
        }
        let dim = CreateCompatibleDC(screen);
        let dim_bmp = CreateCompatibleBitmap(screen, w, h);
        SetDIBits(dim, dim_bmp, 0, h as u32, px.as_ptr() as *const _, &info, DIB_RGB_COLORS);
        let dim_old = SelectObject(dim, dim_bmp);
        ReleaseDC(HWND::default(), screen);
        free_snapshot();
        *SNAP.lock().unwrap() = Some(Snap {
            dc: dc.0 as isize, bmp: bmp.0 as isize, old: old.0 as isize,
            dim: dim.0 as isize, dim_bmp: dim_bmp.0 as isize, dim_old: dim_old.0 as isize, x, y, w, h,
        });
    }
}
fn free_snapshot() {
    if let Some(s) = SNAP.lock().unwrap().take() {
        unsafe {
            for (dc, bmp, old) in [(s.dc, s.bmp, s.old), (s.dim, s.dim_bmp, s.dim_old)] {
                let dc = HDC(dc as _);
                SelectObject(dc, HGDIOBJ(old as _));
                let _ = DeleteObject(HBITMAP(bmp as _));
                let _ = DeleteDC(dc);
            }
        }
    }
}
fn bmi(w: i32, h: i32) -> BITMAPINFO {
    let mut info = BITMAPINFO::default();
    info.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32,
        biCompression: BI_RGB.0, ..Default::default()
    };
    info
}

fn norm((ax, ay, bx, by): (i32, i32, i32, i32)) -> RECT {
    RECT { left: ax.min(bx), top: ay.min(by), right: ax.max(bx) + 1, bottom: ay.max(by) + 1 }
}

/// the pixels of a part of the snapshot, scaled for the OCR (small text reads better bigger), as BGRA
/// (max_dim 0: as on screen, pixel for pixel: the Captura de Tela)
unsafe fn crop(r: RECT, max_dim: u32) -> Option<(i32, i32, Vec<u8>)> {
    let snap = SNAP.lock().unwrap();
    let s = snap.as_ref()?;
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let longest = w.max(h) as f64;
    let mut f = if max_dim > 0 && (w < 400 || h < 120) && longest * 2.0 <= max_dim as f64 { 2.0 } else { 1.0 };
    if max_dim > 0 && longest * f > max_dim as f64 { f = max_dim as f64 / longest; }
    let (tw, th) = (((w as f64 * f) as i32).max(1), ((h as f64 * f) as i32).max(1));
    let src = HDC(s.dc as _);
    let mem = CreateCompatibleDC(src);
    let bmp = CreateCompatibleBitmap(src, tw, th);
    let old = SelectObject(mem, bmp);
    SetStretchBltMode(mem, HALFTONE);
    let _ = StretchBlt(mem, 0, 0, tw, th, src, r.left, r.top, w, h, SRCCOPY);
    let mut info = bmi(tw, th);
    let mut px = vec![0u8; (tw as usize) * (th as usize) * 4];
    GetDIBits(mem, bmp, 0, th as u32, Some(px.as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS);
    SelectObject(mem, old);
    let _ = DeleteObject(bmp);
    let _ = DeleteDC(mem);
    for c in px.chunks_exact_mut(4) { c[3] = 255; } // GDI leaves alpha at 0: opaque, or the OCR sees nothing
    Some((tw, th, px))
}

// ---------------------------------------------------------------- the selection screen

unsafe fn paint(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = BeginPaint(hwnd, &mut ps);
    let r = ps.rcPaint;
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if w > 0 && h > 0 {
        if let Some(s) = &*SNAP.lock().unwrap() {
            // drawn off screen first, then copied at once: no flicker while dragging
            let mem = CreateCompatibleDC(hdc);
            let bmp = CreateCompatibleBitmap(hdc, w, h);
            let old = SelectObject(mem, bmp);
            let _ = BitBlt(mem, 0, 0, w, h, HDC(s.dim as _), r.left, r.top, SRCCOPY);
            if let Some(sel) = *SEL.lock().unwrap() {
                let q = norm(sel);
                let (l, t) = (q.left.max(r.left), q.top.max(r.top));
                let (rr, b) = (q.right.min(r.right), q.bottom.min(r.bottom));
                if rr > l && b > t { let _ = BitBlt(mem, l - r.left, t - r.top, rr - l, b - t, HDC(s.dc as _), l, t, SRCCOPY); }
                let brush = CreateSolidBrush(windows::Win32::Foundation::COLORREF(0x00F8854B)); // #4B85F8, Hawk's blue
                for i in 0..2 {
                    let f = RECT { left: q.left - r.left - i - 1, top: q.top - r.top - i - 1, right: q.right - r.left + i + 1, bottom: q.bottom - r.top + i + 1 };
                    FrameRect(mem, &f, brush);
                }
                let _ = DeleteObject(brush);
            }
            let _ = BitBlt(hdc, r.left, r.top, w, h, mem, 0, 0, SRCCOPY);
            SelectObject(mem, old);
            let _ = DeleteObject(bmp);
            let _ = DeleteDC(mem);
        }
    }
    let _ = EndPaint(hwnd, &ps);
}

/// repaints where the selection was and where it is now
unsafe fn invalidate(hwnd: HWND, a: Option<(i32, i32, i32, i32)>, b: Option<(i32, i32, i32, i32)>) {
    for s in [a, b].into_iter().flatten() {
        let q = norm(s);
        let r = RECT { left: q.left - 6, top: q.top - 6, right: q.right + 6, bottom: q.bottom + 6 };
        let _ = InvalidateRect(hwnd, Some(&r), false);
    }
}

fn lp_xy(lp: LPARAM) -> (i32, i32) { ((lp.0 & 0xFFFF) as u16 as i16 as i32, ((lp.0 >> 16) & 0xFFFF) as u16 as i16 as i32) }

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => { paint(hwnd); LRESULT(0) }
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEACTIVATE => LRESULT(3), // MA_NOACTIVATE: the window under it keeps the focus
        WM_LBUTTONDOWN => {
            let (x, y) = lp_xy(lp);
            let before = SEL.lock().unwrap().replace((x, y, x, y));
            SetCapture(hwnd);
            invalidate(hwnd, before, Some((x, y, x, y)));
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = lp_xy(lp);
            let mut sel = SEL.lock().unwrap();
            if let Some((ax, ay, bx, by)) = *sel {
                if (bx, by) != (x, y) {
                    *sel = Some((ax, ay, x, y));
                    drop(sel);
                    invalidate(hwnd, Some((ax, ay, bx, by)), Some((ax, ay, x, y)));
                }
            }
            LRESULT(0)
        }
        // the right button while dragging: that selection goes, the crosshair stays
        WM_RBUTTONDOWN => {
            let before = SEL.lock().unwrap().take();
            if before.is_some() { let _ = ReleaseCapture(); invalidate(hwnd, before, None); }
            LRESULT(0)
        }
        WM_RBUTTONUP => LRESULT(0),
        WM_LBUTTONUP => {
            let _ = ReleaseCapture();
            let Some(sel) = SEL.lock().unwrap().take() else { return LRESULT(0) };
            let r = norm(sel);
            if r.right - r.left < 6 || r.bottom - r.top < 6 { invalidate(hwnd, Some(sel), None); return LRESULT(0); } // a click, not a box
            let shot = SHOT.load(Ordering::SeqCst);
            let max = if shot { 0 } else { windows::Media::Ocr::OcrEngine::MaxImageDimension().unwrap_or(2600) };
            let image = crop(r, max);
            // where the box was on the screen (the annotation window opens on that monitor)
            let origin = SNAP.lock().unwrap().as_ref().map(|s| (s.x, s.y)).unwrap_or((0, 0));
            let center = (origin.0 + (r.left + r.right) / 2, origin.1 + (r.top + r.bottom) / 2);
            if ACTIVE.swap(false, Ordering::SeqCst) {
                emit("ocr", json!({ "on": false, "mode": mode() }));
                if let Some((w, h, px)) = image {
                    if shot { std::thread::spawn(move || crate::shot::open(w, h, px, center)); }
                    else { std::thread::spawn(move || read(w, h, px)); }
                }
            }
            UI_THREAD.store(0, Ordering::SeqCst);
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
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

fn ui_thread() {
    unsafe {
        UI_THREAD.store(GetCurrentThreadId(), Ordering::SeqCst);
        let hmod = GetModuleHandleW(windows::core::PCWSTR::null()).ok()
            .map(|m| windows::Win32::Foundation::HINSTANCE(m.0)).unwrap_or_default();
        static REGISTERED: std::sync::Once = std::sync::Once::new();
        REGISTERED.call_once(|| {
            let wc = WNDCLASSW {
                lpfnWndProc: Some(proc_),
                hInstance: hmod,
                hCursor: LoadCursorW(windows::Win32::Foundation::HINSTANCE::default(), IDC_CROSS).unwrap_or_default(),
                lpszClassName: w!("HawkTextGrab"),
                ..Default::default()
            };
            RegisterClassW(&wc);
        });
        let geo = SNAP.lock().unwrap().as_ref().map(|s| (s.x, s.y, s.w, s.h));
        let hwnd = geo.and_then(|(x, y, w, h)| CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("HawkTextGrab"), w!("Hawk · Coletor de texto"), WS_POPUP, x, y, w, h, HWND::default(),
            windows::Win32::UI::WindowsAndMessaging::HMENU::default(), hmod, None).ok());
        let keys = SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_proc), hmod, 0).ok();
        if let Some(h) = hwnd {
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            if let Some(m) = crate::window::main_window() { crate::window::keep_on_top(&m); } // Hawk (and its hint) above
            let mut msg = MSG::default();
            // ends on WM_QUIT: the selection was released, Esc, or the shortcut again
            while active() && GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let _ = DestroyWindow(h);
        } else {
            core::log_launch("ocr: the selection window could not be created");
            ACTIVE.store(false, Ordering::SeqCst);
            emit("ocr", json!({ "on": false }));
        }
        if let Some(k) = keys { let _ = UnhookWindowsHookEx(k); }
        *SEL.lock().unwrap() = None;
        free_snapshot(); // nothing of the screen stays in memory or on disk
    }
}

// ---------------------------------------------------------------- reading the text

fn engine() -> windows::core::Result<windows::Media::Ocr::OcrEngine> {
    use windows::Media::Ocr::OcrEngine;
    if let Ok(e) = OcrEngine::TryCreateFromUserProfileLanguages() { return Ok(e); }
    // no OCR for the user's languages: the first language Windows can read
    let langs = OcrEngine::AvailableRecognizerLanguages()?;
    let first = langs.GetAt(0)?;
    OcrEngine::TryCreateFromLanguage(&first)
}

fn recognize(w: i32, h: i32, px: &[u8]) -> windows::core::Result<String> {
    use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use windows::Storage::Streams::DataWriter;
    let writer = DataWriter::new()?;
    writer.WriteBytes(px)?;
    let buf = writer.DetachBuffer()?;
    let bmp = SoftwareBitmap::CreateCopyFromBuffer(&buf, BitmapPixelFormat::Bgra8, w, h)?;
    let result = engine()?.RecognizeAsync(&bmp)?.get()?;
    let mut lines = Vec::new();
    for line in result.Lines()? { lines.push(line.Text()?.to_string()); }
    Ok(lines.join("\n"))
}

/// the text of an image file (Conversão de arquivos: image -> TXT, and a scanned PDF's pages); Windows' own
/// decoders read it (PNG, JPG, BMP, GIF, TIFF), scaled down to what the OCR engine accepts
pub fn ocr_file(path: &std::path::Path) -> Result<String, String> {
    use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapTransform, ColorManagementMode, ExifOrientationMode};
    use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED); }
    let go = || -> windows::core::Result<String> {
        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream.GetOutputStreamAt(0)?)?;
        writer.WriteBytes(&bytes)?;
        writer.StoreAsync()?.get()?;
        writer.FlushAsync()?.get()?;
        let _ = writer.DetachStream();
        stream.Seek(0)?;
        let dec = BitmapDecoder::CreateAsync(&stream)?.get()?;
        let (w, h) = (dec.PixelWidth()?, dec.PixelHeight()?);
        let max = windows::Media::Ocr::OcrEngine::MaxImageDimension().unwrap_or(2600);
        let t = BitmapTransform::new()?;
        if w.max(h) > max {
            let k = max as f64 / w.max(h) as f64;
            t.SetScaledWidth(((w as f64 * k) as u32).max(1))?;
            t.SetScaledHeight(((h as f64 * k) as u32).max(1))?;
            t.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
        }
        let bmp = dec.GetSoftwareBitmapTransformedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Premultiplied, &t,
            ExifOrientationMode::RespectExifOrientation, ColorManagementMode::DoNotColorManage)?.get()?;
        let result = engine()?.RecognizeAsync(&bmp)?.get()?;
        let mut lines = Vec::new();
        for line in result.Lines()? { lines.push(line.Text()?.to_string()); }
        Ok(lines.join("\n"))
    };
    go().map_err(|e| format!("o reconhecimento de texto do Windows falhou ({})", e.message()))
}

fn read(w: i32, h: i32, px: Vec<u8>) {
    unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED); }
    match recognize(w, h, &px) {
        Ok(text) if !text.trim().is_empty() => {
            let text = text.trim().to_string();
            let copied = crate::picker::copy(&text); // ready for Ctrl+V
            let list = {
                let mut t = TEXTS.lock().unwrap();
                t.retain(|x| *x != text);
                t.insert(0, text.clone());
                t.truncate(MAX_TEXTS);
                t.clone()
            };
            emit("ocr-done", json!({ "ok": true, "text": text, "copied": copied, "list": list }));
        }
        Ok(_) => emit("ocr-done", json!({ "ok": false, "error": "Nenhum texto encontrado na seleção" })),
        Err(e) => {
            core::log_launch(&format!("ocr: {e}"));
            emit("ocr-done", json!({ "ok": false, "error": "O Windows não conseguiu ler o texto (falta o idioma de reconhecimento?)" }));
        }
    }
}

/// a text of the list again on the clipboard
pub fn copy(i: usize) -> bool {
    let t = TEXTS.lock().unwrap().get(i).cloned();
    t.map_or(false, |t| crate::picker::copy(&t))
}

// ---------------------------------------------------------------- the full text, in a Hawk window

pub fn view(i: usize) {
    let Some(text) = TEXTS.lock().unwrap().get(i).cloned() else { return };
    *VIEW.lock().unwrap() = text.clone();
    let app = core::app();
    if let Some(w) = app.get_webview_window(VIEW_LABEL) {
        emit("ocr-view", text);
        let _ = w.show();
        crate::window::take_focus(&w);
        return;
    }
    let built = WebviewWindowBuilder::new(app, VIEW_LABEL, WebviewUrl::App("ocrtext/ocrtext.html".into()))
        .title("Texto coletado").inner_size(520.0, 440.0).resizable(true).center()
        .decorations(false).shadow(false).always_on_top(true).build();
    match built {
        Ok(w) => { crate::window::strip_frame(&w, true); crate::window::take_focus(&w); }
        Err(e) => core::log_launch(&format!("ocr text window: {e}")),
    }
}
pub fn view_text() -> String { VIEW.lock().unwrap().clone() }
pub fn close_view() {
    if let Some(w) = core::app().get_webview_window(VIEW_LABEL) { let _ = w.close(); }
}
