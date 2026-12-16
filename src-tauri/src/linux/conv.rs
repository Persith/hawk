//! Conversão de arquivos em tempo real (Linux wrapper): re-exports shared `conv_core` logic and adds
//! `rfd` GTK file/folder pickers, XDG Documents default folder, and FileManager1 `reveal`.

pub use crate::conv_core::*;

use crate::core;
use crate::linux::capture;
use serde_json::{json, Value};

pub fn enabled() -> bool {
    crate::services::is_on("convert") && core::flag("convert") && folder().is_some()
}

pub fn folder() -> Option<String> {
    core::settings()
        .lock()
        .unwrap()
        .get("convFolder")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(String::from)
}

pub fn reveal(path: &str) {
    crate::core::reveal_path(path);
}

pub fn choose_folder(create: bool) -> Value {
    let path = if create {
        let base = dirs::document_dir().unwrap_or_else(|| core::home().join("Documentos"));
        let dir = base.join("Arquivos convertidos");
        if let Err(e) = std::fs::create_dir_all(&dir) {
            return json!({ "ok": false, "error": e.to_string() });
        }
        dir.to_string_lossy().to_string()
    } else {
        let Some(p) = pick(true, "Escolha a pasta onde os arquivos convertidos vão ser salvos") else {
            return json!({ "ok": false });
        };
        p
    };
    core::settings()
        .lock()
        .unwrap()
        .insert("convFolder".into(), Value::String(path.clone()));
    crate::settings::save();
    json!({ "ok": true, "path": path })
}

pub fn pick(folder: bool, title: &str) -> Option<String> {
    let res = if folder {
        capture::pick_folder("main", title)
    } else {
        capture::pick_file("main", title, None)
    };
    res.map(|p| p.to_string_lossy().to_string())
}

// On X11/Wayland, global file drags outside Hawk are not observable; drops over Hawk already arrive
// via `DragDropEvent` in `linux/window.rs`.
pub fn start_watch() {}

pub fn stop_watch() {
    crate::conv_engines::cancel();
}
