//! Gerenciar Arquivos Celular: the Hawk window (ui/phone) of the Android file manager over Wi-Fi. The server,
//! the pairing and the transfers are in phone/ (made apart, see docs/gerenciador-android-antigravity.md); this
//! file only opens / maximizes / closes the window and hands it the files dropped on it (Tauri's native
//! drag-and-drop: real paths, Windows -> phone). Closing the window stops the server (phone::shutdown).

use crate::core;
use serde_json::json;
use std::sync::Mutex;
use tauri::{DragDropEvent, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder, WindowEvent};

pub const LABEL: &str = "phone";
/// the window's place and size before Maximizar (None = not maximized)
static BEFORE: Mutex<Option<(PhysicalPosition<i32>, PhysicalSize<u32>)>> = Mutex::new(None);

pub fn open() {
    let app = core::app();
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.show();
        let _ = w.unminimize();
        crate::window::take_focus(&w);
        return;
    }
    // 1695 x 976 by default; on a smaller screen, what fits its work area (40 px to spare), never under the minimum
    let (mut width, mut height) = (1695.0_f64, 976.0_f64);
    if let Some(m) = app.primary_monitor().ok().flatten() {
        let scale = m.scale_factor();
        let wa = m.work_area();
        width = width.min(wa.size.width as f64 / scale - 40.0).max(860.0);
        height = height.min(wa.size.height as f64 / scale - 40.0).max(560.0);
    }
    let built = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("phone/phone.html".into()))
        .title("Arquivos do Celular").inner_size(width, height).min_inner_size(860.0, 560.0).resizable(true).center()
        .decorations(false).shadow(false) // a normal window, not always on top
        .build();
    match built {
        Ok(w) => {
            *BEFORE.lock().unwrap() = None;
            w.on_window_event(|e| match e {
                WindowEvent::DragDrop(d) => match d {
                    DragDropEvent::Enter { .. } => core::emit("phone-drag-over", json!({ "over": true })),
                    DragDropEvent::Leave => core::emit("phone-drag-over", json!({ "over": false })),
                    DragDropEvent::Drop { paths, .. } => {
                        core::emit("phone-drag-over", json!({ "over": false }));
                        let list: Vec<String> = paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
                        if !list.is_empty() { core::emit("phone-drop", list); }
                    }
                    _ => {}
                },
                // the server lives only while the window is open
                WindowEvent::Destroyed => { std::thread::spawn(crate::phone::shutdown); }
                _ => {}
            });
            crate::window::strip_frame(&w, true);
            crate::window::take_focus(&w);
        }
        Err(e) => core::log_launch(&format!("phone window: {e}")),
    }
}

/// Maximizar / Restaurar, like the Kit Desenvolvedor's. Returns whether it is maximized now.
pub fn toggle_max() -> bool {
    let Some(w) = core::app().get_webview_window(LABEL) else { return false };
    let mut before = BEFORE.lock().unwrap();
    if let Some((pos, size)) = before.take() {
        crate::devkit::place(&w, pos.x, pos.y, size.width as i32, size.height as i32, false, false);
        return false;
    }
    let (Ok(pos), Ok(size)) = (w.outer_position(), w.outer_size()) else { return false };
    let Some(m) = w.current_monitor().ok().flatten() else { return false };
    let wa = m.work_area();
    *before = Some((pos, size));
    crate::devkit::place(&w, wa.position.x, wa.position.y, wa.size.width as i32, wa.size.height as i32, true, false);
    true
}

pub fn minimize() {
    if let Some(w) = core::app().get_webview_window(LABEL) { let _ = w.minimize(); }
}

pub fn close() {
    if let Some(w) = core::app().get_webview_window(LABEL) { let _ = w.close(); }
}
