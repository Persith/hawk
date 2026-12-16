//! Compartilhamento de Mouse: Hawk windows (`kvm`, `kvm-screen`, and `kvm-viewing`).
//! Closing the settings window does not stop the KVM service; it stays active while unlocked in Hawk.

use crate::core;
use serde_json::json;
use std::sync::Mutex;
use tauri::{Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder, WindowEvent};

pub const LABEL: &str = "kvm";
pub const SCREEN_LABEL: &str = "kvm-screen";
pub const VIEWING_LABEL: &str = "kvm-viewing";

/// the window's place and size before Maximizar (None = not maximized)
static BEFORE: Mutex<Option<(PhysicalPosition<i32>, PhysicalSize<u32>)>> = Mutex::new(None);
/// `kvm-screen` opens maximized; BEFORE_SCREEN stores its restore geometry when toggled
static BEFORE_SCREEN: Mutex<Option<(PhysicalPosition<i32>, PhysicalSize<u32>)>> = Mutex::new(None);

pub fn open() {
    let app = core::app();
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.show();
        let _ = w.unminimize();
        crate::window::take_focus(&w);
        return;
    }
    // 1280 x 820 by default; on a smaller screen, what fits its work area (40 px to spare), never under 900 x 600
    let (mut width, mut height) = (1280.0_f64, 820.0_f64);
    if let Some(m) = app.primary_monitor().ok().flatten() {
        let scale = m.scale_factor();
        let wa = m.work_area();
        width = width.min(wa.size.width as f64 / scale - 40.0).max(900.0);
        height = height.min(wa.size.height as f64 / scale - 40.0).max(600.0);
    }
    let built = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("kvm/kvm.html".into()))
        .title("Compartilhamento de Teclado e Mouse")
        .inner_size(width, height)
        .min_inner_size(900.0, 600.0)
        .resizable(true)
        .center()
        .decorations(false)
        .shadow(false)
        .build();
    match built {
        Ok(w) => {
            *BEFORE.lock().unwrap() = None;
            crate::window::strip_frame(&w, true);
            crate::window::take_focus(&w);
            #[cfg(target_os = "linux")]
            w.on_window_event(|ev| {
                if let WindowEvent::Focused(true) = ev {
                    crate::kvm::clipboard::sync_on_focus();
                }
            });
        }
        Err(e) => core::log_launch(&format!("kvm window: {e}")),
    }
}

/// Maximizar / Restaurar, using devkit::place with topmost = false (normal window).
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
    if let Some(w) = core::app().get_webview_window(LABEL) {
        let _ = w.minimize();
    }
}

pub fn close() {
    if let Some(w) = core::app().get_webview_window(LABEL) {
        let _ = w.close();
    }
}

// --- Screen Viewer Window (`kvm-screen`) ---

pub fn open_screen(pc_name: &str) {
    let app = core::app();
    let title = format!("Tela de {pc_name}");
    if let Some(w) = app.get_webview_window(SCREEN_LABEL) {
        let _ = w.set_title(&title);
        let _ = w.show();
        let _ = w.unminimize();
        crate::window::take_focus(&w);
        return;
    }

    let (wa_x, wa_y, wa_w, wa_h, scale) = if let Some(m) = app.primary_monitor().ok().flatten() {
        let wa = m.work_area();
        (
            wa.position.x,
            wa.position.y,
            wa.size.width as i32,
            wa.size.height as i32,
            m.scale_factor(),
        )
    } else {
        (0, 0, 1280, 720, 1.0)
    };

    let logical_w = (wa_w as f64 / scale).max(760.0);
    let logical_h = (wa_h as f64 / scale).max(520.0);

    let built = WebviewWindowBuilder::new(app, SCREEN_LABEL, WebviewUrl::App("kvm/screen.html".into()))
        .title(&title)
        .inner_size(logical_w, logical_h)
        .min_inner_size(760.0, 500.0)
        .resizable(true)
        .decorations(false)
        .shadow(false)
        .build();

    match built {
        Ok(w) => {
            crate::window::strip_frame(&w, true);
            // Seed a centered restore rect so toggling Restaurar works right away
            let rest_w = ((wa_w as f64 * 0.82).round() as u32).max(800);
            let rest_h = ((wa_h as f64 * 0.82).round() as u32).max(540);
            let rest_x = wa_x + (wa_w - rest_w as i32) / 2;
            let rest_y = wa_y + (wa_h - rest_h as i32) / 2;
            *BEFORE_SCREEN.lock().unwrap() = Some((
                PhysicalPosition::new(rest_x, rest_y),
                PhysicalSize::new(rest_w, rest_h),
            ));
            crate::devkit::place(&w, wa_x, wa_y, wa_w, wa_h, true, false);
            crate::window::take_focus(&w);
            #[cfg(windows)]
            if let Ok(h) = w.hwnd() {
                crate::kvm::screen::set_viewer_hwnd(h.0 as isize);
            }

            w.on_window_event(|ev| {
                match ev {
                    WindowEvent::Focused(focused) => {
                        #[cfg(target_os = "linux")]
                        crate::kvm::screen::set_viewer_focused(*focused);
                        let _ = focused;
                    }
                    WindowEvent::Destroyed => {
                        #[cfg(windows)]
                        crate::kvm::screen::set_viewer_hwnd(0);
                        #[cfg(target_os = "linux")]
                        crate::kvm::screen::set_viewer_focused(false);
                        crate::kvm::screen::on_screen_window_destroyed();
                    }
                    _ => {}
                }
            });
        }
        Err(e) => core::log_launch(&format!("kvm-screen window: {e}")),
    }
}

pub fn close_screen() {
    if let Some(w) = core::app().get_webview_window(SCREEN_LABEL) {
        let _ = w.close();
    }
}

pub fn toggle_max_screen() -> bool {
    let Some(w) = core::app().get_webview_window(SCREEN_LABEL) else { return false };
    let mut before = BEFORE_SCREEN.lock().unwrap();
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

pub fn minimize_screen() {
    if let Some(w) = core::app().get_webview_window(SCREEN_LABEL) {
        let _ = w.minimize();
    }
}

// --- Viewed PC Privacy Pill & Request Popup (`kvm-viewing`) ---

pub fn show_viewing(mode: &str, name: &str) {
    let app = core::app();
    let (w_log, h_log) = match mode {
        "request" => (360.0_f64, 150.0_f64),
        _ => (380.0_f64, 44.0_f64),
    };

    let (px, py, pw, ph, lx, ly) = if let Some(m) = app.primary_monitor().ok().flatten() {
        let scale = m.scale_factor();
        let wa = m.work_area();
        let pw = (w_log * scale).round() as i32;
        let ph = (h_log * scale).round() as i32;
        let px = wa.position.x + (wa.size.width as i32 - pw) / 2;
        let py = wa.position.y + (10.0 * scale).round() as i32;
        (px, py, pw, ph, px as f64 / scale, py as f64 / scale)
    } else {
        (400, 10, w_log as i32, h_log as i32, 400.0, 10.0)
    };

    if let Some(w) = app.get_webview_window(VIEWING_LABEL) {
        let _ = w.set_size(PhysicalSize::new(pw as u32, ph as u32));
        let _ = w.set_position(PhysicalPosition::new(px, py));
        let _ = w.set_always_on_top(true);
        let _ = w.show();
        core::emit("kvm-viewing-mode", json!({ "mode": mode, "name": name }));
        return;
    }

    let built = WebviewWindowBuilder::new(app, VIEWING_LABEL, WebviewUrl::App("kvm/viewing.html".into()))
        .title("Compartilhamento de Tela")
        .inner_size(w_log, h_log)
        .position(lx, ly)
        .resizable(false)
        .decorations(false)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .build();

    match built {
        Ok(w) => {
            crate::window::strip_frame(&w, false);
            let _ = w.set_size(PhysicalSize::new(pw as u32, ph as u32));
            let _ = w.set_position(PhysicalPosition::new(px, py));
            let _ = w.set_always_on_top(true);
            core::emit("kvm-viewing-mode", json!({ "mode": mode, "name": name }));
        }
        Err(e) => core::log_launch(&format!("kvm-viewing window: {e}")),
    }
}

pub fn hide_viewing() {
    if let Some(w) = core::app().get_webview_window(VIEWING_LABEL) {
        let _ = w.close();
    }
}
