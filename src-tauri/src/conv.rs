//! Conversão de arquivos em tempo real (Windows wrapper): re-exports the shared core (`conv_core.rs`)
//! and provides Windows-specific Explorer dialogs, folder lookup, and global drag watching.

pub use crate::conv_core::*;

use crate::core::{self, emit};
use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;
use std::sync::atomic::Ordering;
use std::time::Duration;

pub fn enabled() -> bool { crate::services::is_on("convert") && core::flag("convert") && folder().is_some() }
pub fn folder() -> Option<String> {
    core::settings().lock().unwrap().get("convFolder").and_then(Value::as_str).filter(|s| !s.is_empty()).map(String::from)
}

/// "Abrir pasta dos arquivos convertidos": the result selected (a folder of pages opens itself)
pub fn reveal(path: &str) {
    use std::os::windows::process::CommandExt;
    let p = Path::new(path);
    if p.is_dir() { let _ = Command::new("explorer.exe").arg(p).spawn(); return; }
    let path = path.replace('/', "\\");
    let _ = Command::new("explorer.exe").raw_arg(format!("/select,\"{path}\"")).spawn();
}

/// "Criar pasta Arquivos convertidos" (Documentos\Arquivos convertidos) or "Selecionar pasta"
pub fn choose_folder(create: bool) -> Value {
    let path = if create {
        let docs = unsafe {
            use windows::Win32::UI::Shell::{SHGetKnownFolderPath, FOLDERID_Documents, KNOWN_FOLDER_FLAG};
            SHGetKnownFolderPath(&FOLDERID_Documents, KNOWN_FOLDER_FLAG(0), None).ok().and_then(|p| {
                let s = p.to_string().ok();
                windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
                s
            })
        };
        let Some(docs) = docs else { return json!({ "ok": false, "error": "Não achei a pasta Documentos." }) };
        let dir = Path::new(&docs).join("Arquivos convertidos");
        if let Err(e) = std::fs::create_dir_all(&dir) { return json!({ "ok": false, "error": e.to_string() }); }
        dir.to_string_lossy().to_string()
    } else {
        let Some(p) = pick(true, "Escolha a pasta onde os arquivos convertidos vão ser salvos") else { return json!({ "ok": false }) };
        p
    };
    core::settings().lock().unwrap().insert("convFolder".into(), Value::String(path.clone()));
    crate::settings::save();
    json!({ "ok": true, "path": path })
}

/// Explorer's open dialog (a folder, or any file); None = cancelled
pub fn pick(folder: bool, title: &str) -> Option<String> {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, SIGDN_FILESYSPATH};
    let owner = crate::window::main_window().and_then(|w| w.hwnd().ok()).map(|h| windows::Win32::Foundation::HWND(h.0 as _)).unwrap_or_default();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let t = HSTRING::from(title);
        let _ = dlg.SetTitle(PCWSTR(t.as_ptr()));
        let opts = dlg.GetOptions().ok()?;
        let _ = dlg.SetOptions(opts | FOS_FORCEFILESYSTEM | if folder { FOS_PICKFOLDERS } else { Default::default() });
        dlg.Show(owner).ok()?;
        let item = dlg.GetResult().ok()?;
        let p = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

static WATCH_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// a few times a second, only with the feature on and "em qualquer lugar" on: the left button held and the
/// shell's drag image window on screen = a file being dragged; "conv-drag" { phase: "start" | "end" }
pub fn start_watch() {
    let gen = WATCH_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        use windows::core::w;
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
        use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, IsWindowVisible};
        let mut dragging = false;
        while WATCH_GEN.load(Ordering::SeqCst) == gen {
            let on = crate::services::is_on("convert") && core::flag("convert") && core::flag("convertGlobal") && folder().is_some();
            std::thread::sleep(Duration::from_millis(if on || dragging { 80 } else { 1000 }));
            if WATCH_GEN.load(Ordering::SeqCst) != gen { return; }
            if !on && !dragging { continue; }
            let held = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } as u16 & 0x8000 != 0;
            if !dragging {
                if !on || !held { continue; }
                let image = unsafe { FindWindowW(w!("SysDragImage"), None) }.ok().filter(|h| !h.0.is_null() && unsafe { IsWindowVisible(*h) }.as_bool());
                if image.is_some() { dragging = true; emit("conv-drag", json!({ "phase": "start" })); }
            } else if !held {
                dragging = false;
                emit("conv-drag", json!({ "phase": "end" }));
            }
        }
    });
}

pub fn stop_watch() {
    WATCH_GEN.fetch_add(1, Ordering::SeqCst);
    crate::conv_engines::cancel();
}
