//! Captura de Tela (Ctrl+Alt+S) on Linux: opens the annotation window centered on the captured monitor,
//! copies PNG to the GTK clipboard, or saves via native `rfd` save dialog. Zero temp files on disk.

use crate::core::{self, emit};
use crate::linux::capture;
use serde_json::{json, Value};
use std::sync::Mutex;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};

pub const LABEL: &str = "shot";

struct Capture {
    src: String,
    w: i32,
    h: i32,
    scale: f64,
}

static CAPTURE: Mutex<Option<Capture>> = Mutex::new(None);

pub fn toggle() {
    crate::ocr::toggle_shot();
}

pub fn open(w: i32, h: i32, rgba: Vec<u8>, center: (i32, i32)) {
    let png = match capture::encode_rgba_png(w.max(1) as u32, h.max(1) as u32, &rgba) {
        Ok(p) => p,
        Err(e) => {
            core::log_launch(&format!("shot: png {e}"));
            return;
        }
    };
    drop(rgba);

    crate::linux::window::on_main(move || {
        let mon = crate::linux::window::monitor_at(center.0 as f64, center.1 as f64);
        let scale = mon.as_ref().map(|m| m.scale_factor()).unwrap_or(1.0);
        *CAPTURE.lock().unwrap() = Some(Capture {
            src: format!("data:image/png;base64,{}", crate::json::base64(&png)),
            w,
            h,
            scale,
        });

        let (mw, mh, mx, my) = mon
            .as_ref()
            .map(|m| {
                (
                    m.size().width as f64 / scale,
                    m.size().height as f64 / scale,
                    m.position().x as f64 / scale,
                    m.position().y as f64 / scale,
                )
            })
            .unwrap_or((1600.0, 900.0, 0.0, 0.0));
        let ww = (w as f64 / scale + 76.0).max(660.0).min(mw * 0.9);
        let wh = (h as f64 / scale + 220.0).max(360.0).min(mh * 0.9);
        let (x, y) = (mx + (mw - ww) / 2.0, my + (mh - wh) / 2.0);

        let app = core::app();
        if let Some(win) = app.get_webview_window(LABEL) {
            let _ = win.set_size(tauri::LogicalSize::new(ww, wh));
            let _ = win.set_position(tauri::LogicalPosition::new(x, y));
            emit("shot-new", ());
            let _ = win.show();
            crate::linux::window::take_focus(&win);
            return;
        }
        let built = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("shot/shot.html".into()))
            .title("Captura de Tela")
            .inner_size(ww, wh)
            .position(x, y)
            .resizable(true)
            .decorations(false)
            .shadow(false)
            .always_on_top(true)
            .build();
        match built {
            Ok(win) => {
                win.on_window_event(|e| {
                    if let WindowEvent::Destroyed = e {
                        clear();
                    }
                });
                crate::linux::window::strip_frame(&win, true);
                crate::linux::window::take_focus(&win);
            }
            Err(e) => {
                core::log_launch(&format!("shot window: {e}"));
                clear();
            }
        }
    });
}

fn clear() {
    CAPTURE.lock().unwrap().take();
}

pub fn get() -> Value {
    match &*CAPTURE.lock().unwrap() {
        Some(c) => json!({ "src": c.src, "w": c.w, "h": c.h, "scale": c.scale }),
        None => Value::Null,
    }
}

pub fn close() {
    clear();
    crate::linux::window::on_main(|| {
        if let Some(w) = core::app().get_webview_window(LABEL) {
            let _ = w.close();
        }
    });
}

fn png_of(data_url: &str) -> Option<Vec<u8>> {
    crate::json::unbase64(data_url.split_once("base64,").map(|(_, b)| b).unwrap_or(data_url))
}

pub fn copy(data_url: &str) -> bool {
    let Some(png) = png_of(data_url) else { return false };
    let ok = capture::clipboard_set_png(&png);
    if ok {
        emit("shot-done", json!({ "kind": "copied" }));
        close();
    }
    ok
}

fn default_name() -> String {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("Captura de tela {ts}.png")
}

pub fn save(data_url: &str) -> Value {
    let Some(png) = png_of(data_url) else {
        return json!({ "ok": false, "error": "A imagem não pôde ser gerada." });
    };
    let Some(path) = capture::save_png_dialog(LABEL, "Salvar captura de tela", &default_name()) else {
        return json!({ "ok": false, "cancel": true });
    };
    let path_str = path.to_string_lossy().to_string();
    match std::fs::write(&path, &png) {
        Ok(()) => {
            emit("shot-done", json!({ "kind": "saved", "path": path_str }));
            close();
            json!({ "ok": true, "path": path_str })
        }
        Err(e) => json!({ "ok": false, "error": format!("Não deu para salvar ({e}).") }),
    }
}
