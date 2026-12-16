use std::path::PathBuf;
use std::time::Duration;

use serde_json::json;
use tauri::Manager;

use super::transfer;

pub const MAX_DRAG_OUT_BYTES: u64 = 300 * 1024 * 1024;

// Minimal valid 32x32 transparent PNG for the drag preview icon
const TRANSPARENT_PNG_32: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x20, 0x00, 0x00, 0x00, 0x20, 0x08, 0x06, 0x00, 0x00, 0x00, 0x73, 0x7A, 0x7A,
    0xF4, 0x00, 0x00, 0x00, 0x19, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0xED, 0xC1, 0x01, 0x01, 0x00,
    0x00, 0x00, 0x80, 0x90, 0xFE, 0xAF, 0x6E, 0x48, 0x40, 0x00, 0x00, 0x00, 0x00, 0x1E, 0x06, 0x10,
    0x20, 0x00, 0x01, 0xD5, 0x8E, 0x43, 0x3A, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

pub fn handle_drag_out(paths: Vec<String>) -> serde_json::Value {
    if paths.is_empty() {
        return json!({ "ok": false, "error": "Nenhum arquivo selecionado" });
    }
    for p in &paths {
        if !transfer::is_valid_phone_path(p) {
            return json!({ "ok": false, "error": "Caminho inválido no celular" });
        }
    }

    let local_files = match tauri::async_runtime::block_on(
        transfer::download_to_temp_for_drag(&paths, MAX_DRAG_OUT_BYTES),
    ) {
        Ok(files) => files,
        Err(e) => return json!({ "ok": false, "error": e }),
    };

    if local_files.is_empty() {
        return json!({ "ok": false, "error": "Nenhum arquivo encontrado para arrastar" });
    }

    match start_native_file_drag(local_files) {
        Ok(()) => json!({ "ok": true }),
        Err(e) => json!({ "ok": false, "error": e }),
    }
}

fn start_native_file_drag(files: Vec<PathBuf>) -> Result<(), String> {
    let app = crate::core::app();
    let win = app
        .get_webview_window("phone")
        .ok_or_else(|| "Janela phone não encontrada".to_string())?;

    let (tx, rx) = std::sync::mpsc::channel();
    let win_for_closure = win.clone();

    win.run_on_main_thread(move || {
        let item = drag::DragItem::Files(files);
        let img = drag::Image::Raw(TRANSPARENT_PNG_32.to_vec());
        let opts = drag::Options {
            skip_animatation_on_cancel_or_failure: true,
            mode: drag::DragMode::Copy,
        };
        #[cfg(windows)]
        let res = drag::start_drag(&win_for_closure, item, img, |_result, _cursor| {}, opts)
            .map_err(|e| format!("Falha ao iniciar arraste do Windows: {e}"));
        #[cfg(target_os = "linux")]
        let res = match win_for_closure.gtk_window() {
            Ok(gtk_win) => drag::start_drag(&gtk_win, item, img, |_result, _cursor| {}, opts)
                .map_err(|e| format!("Falha ao iniciar arraste no Linux: {e}")),
            Err(e) => Err(format!("Janela GTK indisponível: {e}")),
        };
        let _ = tx.send(res);
    })
    .map_err(|e| format!("Falha ao agendar arraste na thread principal: {e}"))?;

    rx.recv_timeout(Duration::from_secs(60))
        .map_err(|_| "Tempo esgotado durante o arraste".to_string())?
}
