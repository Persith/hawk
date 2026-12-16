//! Captura de Tela (Ctrl+Alt+S, shortcuts.rs; the full menu's card): a part of the screen, annotated, copied
//! or saved. The selection is the Coletor de texto's (ocr.rs, SHOT mode): the screen frozen and dimmed, a
//! crosshair, drag a box; the right button while dragging starts the box again; Esc leaves.
//! The box opens in the annotation window (ui/shot/*, always on top, centred on the monitor of the box):
//! pencil, arrow, text box, undo / redo; Copiar / Salvar / Cancelar.
//! The temporary print never touches the disk: the frozen screen and the box live in memory only, and they are
//! dropped on every way out (Esc on the selection, Copiar, Salvar, Cancelar, Esc or the X on the window: the
//! window's Destroyed event clears it whatever closed it). Only Salvar writes a file, where the user chose.
//! Events: "shot-new" (the window open already gets a new capture), "shot-done" { kind: copied | saved } (the notch).

use crate::core::{self, emit};
use serde_json::{json, Value};
use std::sync::Mutex;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};

pub const LABEL: &str = "shot";

/// the capture shown in the window: a PNG data URL, its size in screen pixels, the monitor's scale
struct Capture { src: String, w: i32, h: i32, scale: f64 }
static CAPTURE: Mutex<Option<Capture>> = Mutex::new(None);

pub fn toggle() { crate::ocr::toggle_shot(); }

fn com() { unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED); } }

/// BGRA pixels -> PNG (Windows' own encoder)
fn encode_png(w: i32, h: i32, px: &[u8]) -> windows::core::Result<Vec<u8>> {
    use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapEncoder, BitmapPixelFormat};
    use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
    let stream = InMemoryRandomAccessStream::new()?;
    let enc = BitmapEncoder::CreateAsync(BitmapEncoder::PngEncoderId()?, &stream)?.get()?;
    enc.SetPixelData(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Ignore, w as u32, h as u32, 96.0, 96.0, px)?;
    enc.FlushAsync()?.get()?;
    let size = stream.Size()? as u32;
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    reader.LoadAsync(size)?.get()?;
    let mut out = vec![0u8; size as usize];
    reader.ReadBytes(&mut out)?;
    Ok(out)
}

/// PNG -> (w, h, BGRA pixels)
fn decode_png(png: &[u8]) -> windows::core::Result<(u32, u32, Vec<u8>)> {
    use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, BitmapTransform, ColorManagementMode, ExifOrientationMode};
    use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream.GetOutputStreamAt(0)?)?;
    writer.WriteBytes(png)?;
    writer.StoreAsync()?.get()?;
    writer.FlushAsync()?.get()?;
    let _ = writer.DetachStream();
    stream.Seek(0)?;
    let dec = BitmapDecoder::CreateAsync(&stream)?.get()?;
    let (w, h) = (dec.PixelWidth()?, dec.PixelHeight()?);
    let data = dec.GetPixelDataTransformedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Ignore, &BitmapTransform::new()?,
        ExifOrientationMode::IgnoreExifOrientation, ColorManagementMode::DoNotColorManage)?.get()?;
    Ok((w, h, data.DetachPixelData()?.to_vec()))
}

/// the box was released on the selection screen (ocr.rs): the annotation window with it
pub fn open(w: i32, h: i32, px: Vec<u8>, center: (i32, i32)) {
    com();
    let png = match encode_png(w, h, &px) {
        Ok(p) => p,
        Err(e) => { core::log_launch(&format!("shot: png {e}")); return; }
    };
    drop(px);
    let mon = crate::window::monitor_at(center.0 as f64, center.1 as f64);
    let scale = mon.as_ref().map(|m| m.scale_factor()).unwrap_or(1.0);
    *CAPTURE.lock().unwrap() = Some(Capture { src: format!("data:image/png;base64,{}", crate::json::base64(&png)), w, h, scale });

    // the window: the capture at its real size (as it was on screen) plus the bars, up to 90% of the monitor
    let (mw, mh, mx, my) = mon.as_ref().map(|m| {
        (m.size().width as f64 / scale, m.size().height as f64 / scale, m.position().x as f64 / scale, m.position().y as f64 / scale)
    }).unwrap_or((1600.0, 900.0, 0.0, 0.0));
    let ww = (w as f64 / scale + 76.0).max(660.0).min(mw * 0.9);
    let wh = (h as f64 / scale + 220.0).max(360.0).min(mh * 0.9);
    let (x, y) = (mx + (mw - ww) / 2.0, my + (mh - wh) / 2.0);

    let app = core::app();
    if let Some(win) = app.get_webview_window(LABEL) {
        // a new capture while the window is open: it takes the place of the old one
        let _ = win.set_size(tauri::LogicalSize::new(ww, wh));
        let _ = win.set_position(tauri::LogicalPosition::new(x, y));
        emit("shot-new", ());
        let _ = win.show();
        crate::window::take_focus(&win);
        return;
    }
    let built = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("shot/shot.html".into()))
        .title("Captura de Tela").inner_size(ww, wh).position(x, y).resizable(true)
        .decorations(false).shadow(false).always_on_top(true).build();
    match built {
        Ok(win) => {
            // however it closes (Copiar, Salvar, Cancelar, Esc, the X, Hawk quitting): the capture goes
            win.on_window_event(|e| if let WindowEvent::Destroyed = e { clear(); });
            crate::window::strip_frame(&win, true);
            crate::window::take_focus(&win);
        }
        Err(e) => { core::log_launch(&format!("shot window: {e}")); clear(); }
    }
}

fn clear() { CAPTURE.lock().unwrap().take(); }

/// the capture for the window: { src, w, h, scale }
pub fn get() -> Value {
    match &*CAPTURE.lock().unwrap() {
        Some(c) => json!({ "src": c.src, "w": c.w, "h": c.h, "scale": c.scale }),
        None => Value::Null,
    }
}

pub fn close() {
    clear();
    if let Some(w) = core::app().get_webview_window(LABEL) { let _ = w.close(); }
}

fn png_of(data_url: &str) -> Option<Vec<u8>> {
    crate::json::unbase64(data_url.split_once("base64,").map(|(_, b)| b).unwrap_or(data_url))
}

/// Copiar: the final image (capture + annotations, a PNG from the window) on the clipboard, as a bitmap (every
/// program) and as PNG (browsers, Office, chats); then the window closes
pub fn copy(data_url: &str) -> bool {
    com();
    let Some(png) = png_of(data_url) else { return false };
    let Ok((w, h, px)) = decode_png(&png) else { return false };
    // CF_DIB: the header, then the rows bottom-up
    let mut dib = Vec::with_capacity(40 + px.len());
    for v in [40u32, w, h, 1 | (32 << 16), 0, px.len() as u32, 0, 0, 0, 0] { dib.extend_from_slice(&v.to_le_bytes()); }
    let row = w as usize * 4;
    for r in px.chunks_exact(row).rev() { dib.extend_from_slice(r); }
    let ok = unsafe { set_clipboard(&[(8, &dib), (png_format(), &png)]) };
    if ok { emit("shot-done", json!({ "kind": "copied" })); close(); }
    ok
}

unsafe fn png_format() -> u32 {
    windows::Win32::System::DataExchange::RegisterClipboardFormatW(windows::core::w!("PNG"))
}

unsafe fn set_clipboard(items: &[(u32, &[u8])]) -> bool {
    use windows::Win32::Foundation::{HANDLE, HWND};
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    if OpenClipboard(HWND::default()).is_err() { return false; }
    let _ = EmptyClipboard();
    let mut ok = true;
    for (fmt, bytes) in items {
        if *fmt == 0 { continue; }
        let done = (|| {
            let mem = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).ok()?;
            let p = GlobalLock(mem) as *mut u8;
            if p.is_null() { return None; }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
            let _ = GlobalUnlock(mem);
            SetClipboardData(*fmt, HANDLE(mem.0)).ok()
        })().is_some();
        ok &= done || *fmt != 8; // the bitmap is what matters; the PNG is a bonus
    }
    let _ = CloseClipboard();
    ok
}

/// "Captura de tela 2026-11-17 14.30.05"
fn default_name() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("Captura de tela {:04}-{:02}-{:02} {:02}.{:02}.{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// Explorer's save dialog for a PNG; None = cancelled
fn ask_path() -> Option<String> {
    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{FileSaveDialog, IFileSaveDialog, FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, SIGDN_FILESYSPATH};
    let owner = core::app().get_webview_window(LABEL).and_then(|w| w.hwnd().ok())
        .map(|h| windows::Win32::Foundation::HWND(h.0 as _)).unwrap_or_default();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let dlg: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let _ = dlg.SetTitle(w!("Salvar captura de tela"));
        let _ = dlg.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("Imagem PNG"), pszSpec: w!("*.png") }]);
        let _ = dlg.SetDefaultExtension(w!("png"));
        let name = HSTRING::from(default_name());
        let _ = dlg.SetFileName(PCWSTR(name.as_ptr()));
        let opts = dlg.GetOptions().ok()?;
        let _ = dlg.SetOptions(opts | FOS_FORCEFILESYSTEM | FOS_OVERWRITEPROMPT);
        dlg.Show(owner).ok()?;
        let item = dlg.GetResult().ok()?;
        let p = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

/// Salvar: where the user picks, as PNG; then the window closes. { ok, path } | { cancel } | { error }
pub fn save(data_url: &str) -> Value {
    let Some(png) = png_of(data_url) else { return json!({ "ok": false, "error": "A imagem não pôde ser gerada." }) };
    let Some(path) = std::thread::spawn(ask_path).join().ok().flatten() else { return json!({ "ok": false, "cancel": true }) };
    match std::fs::write(&path, &png) {
        Ok(()) => {
            emit("shot-done", json!({ "kind": "saved", "path": path }));
            close();
            json!({ "ok": true, "path": path })
        }
        Err(e) => json!({ "ok": false, "error": format!("Não deu para salvar ({e}).") }),
    }
}
