//! Shared clipboard synchronization:
//! - Windows: `CF_UNICODETEXT` (up to 10 MB) and virtual `IDataObject` via `OleSetClipboard`.
//! - Linux: GTK clipboard via `crate::linux::window::on_main`, receiving virtual files into
//!   `~/.cache/hawk/kvm-recebidos/<id>/` and advertising `text/uri-list` + `x-special/gnome-copied-files`.

use crate::kvm::link;
use crate::kvm::store;
use crate::kvm::vfiles::{self, VirtualFileEntry};
#[cfg(windows)]
use crate::kvm::vfiles::VirtualDataObject;
use serde_json::{json, Value};
#[cfg(target_os = "linux")]
use std::cell::Cell;
#[cfg(windows)]
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
#[cfg(windows)]
use std::sync::atomic::AtomicIsize;
use std::sync::{Mutex, OnceLock};

const MAX_CLIP_TEXT_BYTES: usize = 10 * 1024 * 1024; // 10 MB limit

#[cfg(windows)]
mod win_clip {
use super::*;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, EmptyClipboard, GetClipboardData,
    IsClipboardFormatAvailable, OpenClipboard, RemoveClipboardFormatListener, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE, GMEM_ZEROINIT,
};
use windows::Win32::System::Ole::{OleInitialize, OleSetClipboard, OleUninitialize, CF_HDROP, CF_UNICODETEXT};
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, PostMessageW,
    RegisterClassW, TranslateMessage, HWND_MESSAGE, MSG, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP,
    WM_CLIPBOARDUPDATE, WM_QUIT, WNDCLASSW,
};

const WM_CLIP_CMD: u32 = WM_APP + 55;

enum ClipCommand {
    SetText(String),
    SetVirtualFiles {
        seq: u64,
        files: Vec<VirtualFileEntry>,
    },
}

static CLIP_HWND: AtomicIsize = AtomicIsize::new(0);
static LAST_SELF_WRITE_MS: AtomicI64 = AtomicI64::new(0);
static CLIP_SEQ: AtomicU64 = AtomicU64::new(1);
static CMD_QUEUE: OnceLock<Mutex<VecDeque<ClipCommand>>> = OnceLock::new();

fn cmd_queue() -> &'static Mutex<VecDeque<ClipCommand>> {
    CMD_QUEUE.get_or_init(|| Mutex::new(VecDeque::new()))
}

pub fn start() {
    if CLIP_HWND.load(Ordering::SeqCst) != 0 {
        return;
    }

    std::thread::spawn(|| unsafe {
        let _ = OleInitialize(None);

        let class_name: Vec<u16> = "HawkKvmClipboardSta\0".encode_utf16().collect();
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(clip_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let Ok(hwnd) = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(class_name.as_ptr()),
            PCWSTR(class_name.as_ptr()),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            None,
            hinstance,
            None,
        ) else {
            OleUninitialize();
            return;
        };

        let _ = AddClipboardFormatListener(hwnd);
        CLIP_HWND.store(hwnd.0 as isize, Ordering::SeqCst);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = RemoveClipboardFormatListener(hwnd);
        let _ = DestroyWindow(hwnd);
        CLIP_HWND.store(0, Ordering::SeqCst);
        OleUninitialize();
    });
}

pub fn stop() {
    let raw = CLIP_HWND.swap(0, Ordering::SeqCst);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(HWND(raw as *mut _), WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
    cmd_queue().lock().unwrap().clear();
}

fn enqueue_cmd(cmd: ClipCommand) {
    cmd_queue().lock().unwrap().push_back(cmd);
    let raw = CLIP_HWND.load(Ordering::SeqCst);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(HWND(raw as *mut _), WM_CLIP_CMD, WPARAM(0), LPARAM(0));
        }
    }
}

pub fn handle_incoming_clip_text(msg: &Value) {
    if !crate::kvm::is_active() || !store::is_clipboard_enabled() {
        return;
    }
    let Some(text) = msg.get("text").and_then(Value::as_str) else { return };
    if text.is_empty() || text.len() > MAX_CLIP_TEXT_BYTES {
        return;
    }

    enqueue_cmd(ClipCommand::SetText(text.to_string()));

    let from = link::active_session()
        .map(|s| s.name)
        .unwrap_or_else(|| "Outro PC".to_string());
    crate::core::emit(
        "kvm-clip",
        json!({
            "kind": "text",
            "count": 1,
            "from": from,
        }),
    );
}

pub fn handle_incoming_clip_offer(msg: &Value) {
    if !crate::kvm::is_active() || !store::is_clipboard_enabled() {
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

    let top_level_count = files.iter().filter(|f| !f.name.contains('\\')).count().max(1);
    enqueue_cmd(ClipCommand::SetVirtualFiles { seq, files });

    let from = link::active_session()
        .map(|s| s.name)
        .unwrap_or_else(|| "Outro PC".to_string());
    crate::core::emit(
        "kvm-clip",
        json!({
            "kind": "files",
            "count": top_level_count,
            "from": from,
        }),
    );
}

unsafe extern "system" fn clip_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CLIPBOARDUPDATE => {
            on_local_clipboard_updated(hwnd);
            LRESULT(0)
        }
        WM_CLIP_CMD => {
            drain_clip_commands(hwnd);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn drain_clip_commands(hwnd: HWND) {
    loop {
        let next = cmd_queue().lock().unwrap().pop_front();
        let Some(cmd) = next else { break };
        match cmd {
            ClipCommand::SetText(text) => {
                LAST_SELF_WRITE_MS.store(crate::core::now_ms(), Ordering::SeqCst);
                write_local_clipboard_text(hwnd, &text);
                LAST_SELF_WRITE_MS.store(crate::core::now_ms(), Ordering::SeqCst);
            }
            ClipCommand::SetVirtualFiles { seq, files } => {
                LAST_SELF_WRITE_MS.store(crate::core::now_ms(), Ordering::SeqCst);
                let data_obj: IDataObject = VirtualDataObject::new(seq, files).into();
                let _ = OleSetClipboard(&data_obj);
                LAST_SELF_WRITE_MS.store(crate::core::now_ms(), Ordering::SeqCst);
            }
        }
    }
}

unsafe fn write_local_clipboard_text(hwnd: HWND, text: &str) {
    if OpenClipboard(hwnd).is_err() {
        return;
    }
    let _ = EmptyClipboard();

    // 1. Write CF_UNICODETEXT
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    wide.push(0);
    let byte_len = wide.len() * 2;
    if let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, byte_len) {
        let ptr = GlobalLock(hmem) as *mut u16;
        if !ptr.is_null() {
            std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
            let _ = GlobalUnlock(hmem);
            let _ = SetClipboardData(CF_UNICODETEXT.0 as u32, HANDLE(hmem.0));
        }
    }

    // 2. Write Hawk marker format so our own WM_CLIPBOARDUPDATE knows to ignore this write
    let marker_cf = vfiles::cf_hawk_marker() as u32;
    if let Ok(hmark) = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, 4) {
        let ptr = GlobalLock(hmark) as *mut u32;
        if !ptr.is_null() {
            *ptr = 1;
            let _ = GlobalUnlock(hmark);
            let _ = SetClipboardData(marker_cf, HANDLE(hmark.0));
        }
    }

    let _ = CloseClipboard();
}

unsafe fn on_local_clipboard_updated(hwnd: HWND) {
    if !crate::kvm::is_active() || !store::is_clipboard_enabled() || link::active_session().is_none() {
        return;
    }

    let now = crate::core::now_ms();
    if now - LAST_SELF_WRITE_MS.load(Ordering::SeqCst) < 450 {
        return;
    }

    // Ignore if clipboard contains Hawk's private marker format (meaning Hawk placed this text or virtual IDataObject)
    if IsClipboardFormatAvailable(vfiles::cf_hawk_marker() as u32).is_ok() {
        return;
    }

    // 1. Check for copied files (CF_HDROP)
    if IsClipboardFormatAvailable(CF_HDROP.0 as u32).is_ok() {
        let paths = read_clipboard_hdrop_paths(hwnd);
        if !paths.is_empty() {
            if let Some((seq, files)) = vfiles::build_local_offer(&paths) {
                link::send_high_json(&json!({
                    "type": "clip-offer",
                    "seq": seq,
                    "files": files,
                }));
            }
            return;
        }
    }

    // 2. Check for copied Unicode text (CF_UNICODETEXT, up to 10 MB)
    if IsClipboardFormatAvailable(CF_UNICODETEXT.0 as u32).is_ok() {
        if let Some(text) = read_clipboard_unicode_text(hwnd) {
            if !text.is_empty() && text.len() <= MAX_CLIP_TEXT_BYTES {
                let seq = CLIP_SEQ.fetch_add(1, Ordering::SeqCst);
                let msg = json!({
                    "type": "clip-text",
                    "seq": seq,
                    "text": text,
                });
                if text.len() > 8192 {
                    link::send_low_json(&msg);
                } else {
                    link::send_high_json(&msg);
                }
            }
        }
    }
}

unsafe fn read_clipboard_hdrop_paths(hwnd: HWND) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if OpenClipboard(hwnd).is_err() {
        return out;
    }
    if let Ok(hdata) = GetClipboardData(CF_HDROP.0 as u32) {
        let hdrop = HDROP(hdata.0);
        let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, None);
        for i in 0..count {
            let len = DragQueryFileW(hdrop, i, None);
            if len > 0 {
                let mut buf = vec![0u16; (len + 1) as usize];
                let copied = DragQueryFileW(hdrop, i, Some(&mut buf));
                if copied > 0 {
                    let s = String::from_utf16_lossy(&buf[..copied as usize]);
                    out.push(PathBuf::from(s));
                }
            }
        }
    }
    let _ = CloseClipboard();
    out
}

unsafe fn read_clipboard_unicode_text(hwnd: HWND) -> Option<String> {
    if OpenClipboard(hwnd).is_err() {
        return None;
    }
    let mut result = None;
    if let Ok(hdata) = GetClipboardData(CF_UNICODETEXT.0 as u32) {
        let hmem = HGLOBAL(hdata.0);
        let byte_size = GlobalSize(hmem);
        // 10 MB UTF-8 cap (~20 MB UTF-16 max check)
        if byte_size > 0 && byte_size <= MAX_CLIP_TEXT_BYTES * 2 + 4 {
            let ptr = GlobalLock(hmem) as *const u16;
            if !ptr.is_null() {
                let max_u16 = byte_size / 2;
                let slice = std::slice::from_raw_parts(ptr, max_u16);
                let len = slice.iter().position(|&c| c == 0).unwrap_or(max_u16);
                let text = String::from_utf16_lossy(&slice[..len]);
                if text.len() <= MAX_CLIP_TEXT_BYTES {
                    result = Some(text);
                }
                let _ = GlobalUnlock(hmem);
            }
        }
    }
    let _ = CloseClipboard();
    result
}
} // mod win_clip

#[cfg(windows)]
pub use win_clip::{handle_incoming_clip_offer, handle_incoming_clip_text, start, stop};

#[cfg(target_os = "linux")]
mod linux_clip {
    use super::*;
    use gtk::gdk;
    use gtk::glib;
    use std::sync::atomic::AtomicBool;

    static STARTED: AtomicBool = AtomicBool::new(false);
    static CLIP_SEQ: AtomicU64 = AtomicU64::new(1);
    static LAST_SELF_WRITE_MS: AtomicI64 = AtomicI64::new(0);
    thread_local! {
        static OWNER_CHANGE_SIG: Cell<Option<glib::SignalHandlerId>> = const { Cell::new(None) };
    }
    static LAST_SENT_SIG: OnceLock<Mutex<String>> = OnceLock::new();

    fn last_sig_mutex() -> &'static Mutex<String> {
        LAST_SENT_SIG.get_or_init(|| Mutex::new(String::new()))
    }

    pub fn clipboard_notice() -> Option<String> {
        let env = crate::linux::env::get();
        if env.session == "wayland" && env.desktop == "gnome" {
            Some("No GNOME Wayland, ao copiar arquivos ou textos em outro programa, traga o Hawk para a frente (clique nele) para enviar ao outro PC.".to_string())
        } else {
            None
        }
    }

    pub fn start() {
        if STARTED.swap(true, Ordering::SeqCst) {
            return;
        }
        crate::linux::window::on_main(|| {
            use glib::object::ObjectExt as _;
            let cb = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD);
            let id = cb.connect_local("owner-change", false, move |_| {
                poll_local_clipboard();
                None
            });
            OWNER_CHANGE_SIG.with(|c| c.set(Some(id)));
        });
    }

    pub fn stop() {
        if !STARTED.swap(false, Ordering::SeqCst) {
            return;
        }
        crate::linux::window::on_main(move || {
            use glib::object::ObjectExt as _;
            let cb = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD);
            OWNER_CHANGE_SIG.with(|c| {
                if let Some(sig) = c.take() {
                    cb.disconnect(sig);
                }
            });
        });
        last_sig_mutex().lock().unwrap().clear();
    }

    /// Reads the GTK clipboard when Hawk window receives focus (required on GNOME Wayland where
    /// background windows cannot read clipboard changes without focus).
    pub fn sync_on_focus() {
        if !STARTED.load(Ordering::Relaxed) {
            return;
        }
        crate::linux::window::on_main(poll_local_clipboard);
    }

    fn poll_local_clipboard() {
        if !crate::kvm::is_active() || !store::is_clipboard_enabled() || link::active_session().is_none() {
            return;
        }
        if crate::core::now_ms() - LAST_SELF_WRITE_MS.load(Ordering::SeqCst) < 450 {
            return;
        }
        let cb = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD);
        let marker = gdk::Atom::intern("x-special/hawk-kvm-marker");
        if cb.wait_is_target_available(&marker) {
            return;
        }

        // 1. Files copied in file manager (`text/uri-list`)
        let uri_target = gdk::Atom::intern("text/uri-list");
        if cb.wait_is_target_available(&uri_target) {
            let uris = cb.wait_for_uris();
            let paths: Vec<PathBuf> = uris
                .iter()
                .filter_map(|u| glib::filename_from_uri(u.as_str()).ok())
                .map(|(p, _)| p)
                .filter(|p| p.exists())
                .collect();
            if !paths.is_empty() {
                let sig = format!(
                    "files:{}",
                    paths
                        .iter()
                        .map(|p| p.to_string_lossy().into_owned())
                        .collect::<Vec<_>>()
                        .join("\n")
                );
                {
                    let mut last = last_sig_mutex().lock().unwrap();
                    if *last == sig {
                        return;
                    }
                    *last = sig;
                }
                if let Some((seq, files)) = vfiles::build_local_offer(&paths) {
                    link::send_high_json(&json!({
                        "type": "clip-offer",
                        "seq": seq,
                        "files": files,
                    }));
                }
                return;
            }
        }

        // 2. Unicode text (up to 10 MB)
        if let Some(gstr) = cb.wait_for_text() {
            let text = gstr.as_str();
            if !text.is_empty() && text.len() <= MAX_CLIP_TEXT_BYTES {
                let sig = format!("text:{}:{}", text.len(), &text[..text.len().min(128)]);
                {
                    let mut last = last_sig_mutex().lock().unwrap();
                    if *last == sig {
                        return;
                    }
                    *last = sig;
                }
                let seq = CLIP_SEQ.fetch_add(1, Ordering::SeqCst);
                let msg = json!({
                    "type": "clip-text",
                    "seq": seq,
                    "text": text,
                });
                if text.len() > 8192 {
                    link::send_low_json(&msg);
                } else {
                    link::send_high_json(&msg);
                }
            }
        }
    }

    pub fn handle_incoming_clip_text(msg: &Value) {
        if !crate::kvm::is_active() || !store::is_clipboard_enabled() {
            return;
        }
        let Some(text) = msg.get("text").and_then(Value::as_str) else { return };
        if text.is_empty() || text.len() > MAX_CLIP_TEXT_BYTES {
            return;
        }

        let owned = text.to_string();
        let owned_sig = format!("text:{}:{}", owned.len(), &owned[..owned.len().min(128)]);
        *last_sig_mutex().lock().unwrap() = owned_sig;
        let targets = [
            gtk::TargetEntry::new("UTF8_STRING", gtk::TargetFlags::empty(), 0),
            gtk::TargetEntry::new("text/plain;charset=utf-8", gtk::TargetFlags::empty(), 0),
            gtk::TargetEntry::new("STRING", gtk::TargetFlags::empty(), 0),
            gtk::TargetEntry::new("x-special/hawk-kvm-marker", gtk::TargetFlags::empty(), 1),
        ];
        crate::linux::window::on_main(move || {
            LAST_SELF_WRITE_MS.store(crate::core::now_ms(), Ordering::SeqCst);
            let cb = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD);
            let bytes = owned.clone();
            cb.set_with_data(&targets, move |_, sel, info| {
                if info == 1 {
                    let atom = gdk::Atom::intern("x-special/hawk-kvm-marker");
                    sel.set(&atom, 8, b"1");
                } else {
                    sel.set_text(&bytes);
                }
            });
            cb.store();
            LAST_SELF_WRITE_MS.store(crate::core::now_ms(), Ordering::SeqCst);
        });

        let from = link::active_session()
            .map(|s| s.name)
            .unwrap_or_else(|| "Outro PC".to_string());
        crate::core::emit("kvm-clip", json!({ "kind": "text", "count": 1, "from": from }));
    }

    fn cache_dir_for_offer(seq: u64) -> PathBuf {
        let base = std::env::var("XDG_CACHE_HOME")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .or_else(dirs::cache_dir)
            .unwrap_or_else(|| crate::core::home().join(".cache"));
        base.join("hawk").join("kvm-recebidos").join(seq.to_string())
    }

    pub fn handle_incoming_clip_offer(msg: &Value) {
        if !crate::kvm::is_active() || !store::is_clipboard_enabled() {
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

        let top_level_count = files.iter().filter(|f| !f.name.contains('\\')).count().max(1);
        let from = link::active_session()
            .map(|s| s.name)
            .unwrap_or_else(|| "Outro PC".to_string());
        crate::core::emit("kvm-clip", json!({ "kind": "files", "count": top_level_count, "from": from }));

        // Download into ~/.cache/hawk/kvm-recebidos/<seq>/ then publish file URIs onto GTK clipboard.
        std::thread::spawn(move || {
            let dest = cache_dir_for_offer(seq);
            let _ = std::fs::remove_dir_all(&dest);
            match vfiles::pull_offer_to_dir(seq, &files, &dest, false) {
                Ok(top_paths) if !top_paths.is_empty() => {
                    let uris: Vec<String> = top_paths
                        .iter()
                        .filter_map(|p| glib::filename_to_uri(p, None).ok())
                        .map(|g| g.to_string())
                        .collect();
                    if uris.is_empty() {
                        return;
                    }
                    let uri_list_payload = format!("{}\r\n", uris.join("\r\n"));
                    let gnome_payload = format!("copy\n{}", uris.join("\n"));
                    let sig = format!(
                        "files:{}",
                        top_paths
                            .iter()
                            .map(|p| p.to_string_lossy().into_owned())
                            .collect::<Vec<_>>()
                            .join("\n")
                    );
                    *last_sig_mutex().lock().unwrap() = sig;

                    crate::linux::window::on_main(move || {
                        LAST_SELF_WRITE_MS.store(crate::core::now_ms(), Ordering::SeqCst);
                        let cb = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD);
                        let targets = [
                            gtk::TargetEntry::new("text/uri-list", gtk::TargetFlags::empty(), 0),
                            gtk::TargetEntry::new("x-special/gnome-copied-files", gtk::TargetFlags::empty(), 1),
                            gtk::TargetEntry::new("x-special/hawk-kvm-marker", gtk::TargetFlags::empty(), 2),
                        ];
                        cb.set_with_data(&targets, move |_, sel, info| match info {
                            0 => {
                                let refs: Vec<&str> = uris.iter().map(|s| s.as_str()).collect();
                                if !sel.set_uris(&refs) {
                                    let atom = gdk::Atom::intern("text/uri-list");
                                    sel.set(&atom, 8, uri_list_payload.as_bytes());
                                }
                            }
                            1 => {
                                let atom = gdk::Atom::intern("x-special/gnome-copied-files");
                                sel.set(&atom, 8, gnome_payload.as_bytes());
                            }
                            _ => {
                                let atom = gdk::Atom::intern("x-special/hawk-kvm-marker");
                                sel.set(&atom, 8, b"1");
                            }
                        });
                        cb.store();
                        LAST_SELF_WRITE_MS.store(crate::core::now_ms(), Ordering::SeqCst);
                    });
                }
                Ok(_) => {}
                Err(e) => {
                    crate::kvm::diag_log(&format!("clipboard files download failed: {e}"));
                }
            }
        });
    }
}

#[cfg(target_os = "linux")]
pub use linux_clip::{clipboard_notice, handle_incoming_clip_offer, handle_incoming_clip_text, start, stop, sync_on_focus};
