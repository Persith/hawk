//! Kit Desenvolvedor: one independent Hawk window per tool (`devkit-<tool>`, `ui/devkit/devkit.html?tool=<tool>`)
//! for test data generators (CPF, CNPJ, placa, Cartão do SUS, cartão de crédito), character counter, text comparer,
//! and offline QR Code reader. Multiple tools can stay open side by side.

use crate::core;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use tauri::{Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder};

struct ToolSpec {
    id: &'static str,
    title: &'static str,
    init_w: f64,
    init_h: f64,
    min_w: f64,
    min_h: f64,
}

const TOOLS: &[ToolSpec] = &[
    ToolSpec { id: "cpf", title: "Gerador de CPF", init_w: 480.0, init_h: 380.0, min_w: 400.0, min_h: 330.0 },
    ToolSpec { id: "cnpj", title: "Gerador de CNPJ", init_w: 500.0, init_h: 380.0, min_w: 420.0, min_h: 330.0 },
    ToolSpec { id: "placa", title: "Placa de Veículo", init_w: 480.0, init_h: 380.0, min_w: 400.0, min_h: 330.0 },
    ToolSpec { id: "cns", title: "Cartão do SUS (CNS)", init_w: 500.0, init_h: 380.0, min_w: 420.0, min_h: 330.0 },
    ToolSpec { id: "cartao", title: "Cartão de Crédito", init_w: 520.0, init_h: 440.0, min_w: 440.0, min_h: 380.0 },
    ToolSpec { id: "contador", title: "Contador de Caracteres", init_w: 1425.0, init_h: 1050.0, min_w: 420.0, min_h: 360.0 },
    ToolSpec { id: "comparador", title: "Comparador de Textos", init_w: 1425.0, init_h: 1050.0, min_w: 560.0, min_h: 420.0 },
    ToolSpec { id: "qrcode", title: "Leitor de QR Code", init_w: 560.0, init_h: 480.0, min_w: 460.0, min_h: 400.0 },
];

static CASCADE: AtomicUsize = AtomicUsize::new(0);

/// Each tool window's place and size before Maximizar (missing entry = not maximized).
fn before_map() -> &'static Mutex<HashMap<String, (PhysicalPosition<i32>, PhysicalSize<u32>)>> {
    static BEFORE: OnceLock<Mutex<HashMap<String, (PhysicalPosition<i32>, PhysicalSize<u32>)>>> = OnceLock::new();
    BEFORE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn find_tool(tool: &str) -> &'static ToolSpec {
    let clean = tool.trim();
    TOOLS.iter().find(|t| t.id == clean).unwrap_or(&TOOLS[0])
}

pub fn open(tool: &str) {
    if !crate::services::is_on("devkit") { return; }
    let spec = find_tool(tool);
    let label = format!("devkit-{}", spec.id);
    let app = core::app();
    if let Some(w) = app.get_webview_window(&label) {
        let _ = w.show();
        let _ = w.unminimize();
        crate::window::take_focus(&w);
        return;
    }
    let url = format!("devkit/devkit.html?tool={}", spec.id);
    let built = WebviewWindowBuilder::new(app, &label, WebviewUrl::App(url.into()))
        .title(spec.title)
        .inner_size(spec.init_w, spec.init_h)
        .min_inner_size(spec.min_w, spec.min_h)
        .resizable(true)
        .center()
        .decorations(false)
        .shadow(false)
        .always_on_top(true)
        .disable_drag_drop_handler() // the QR Code reader takes an image dropped on it (HTML drop), not Tauri
        .build();
    match built {
        Ok(w) => {
            before_map().lock().unwrap().remove(&label);
            fit_to_monitor(&w, spec);
            // cascade offset so multiple tool windows opened one after another don't sit directly on top of each other
            let step = (CASCADE.fetch_add(1, Ordering::Relaxed) % 6) as i32;
            let offset = (step - 2) * 28;
            if offset != 0 {
                if let (Ok(pos), Ok(size), Some(m)) = (w.outer_position(), w.outer_size(), w.current_monitor().ok().flatten()) {
                    let wa = m.work_area();
                    let min_x = wa.position.x;
                    let min_y = wa.position.y;
                    let max_x = (wa.position.x + wa.size.width as i32 - size.width as i32).max(min_x);
                    let max_y = (wa.position.y + wa.size.height as i32 - size.height as i32).max(min_y);
                    let nx = (pos.x + offset).clamp(min_x, max_x);
                    let ny = (pos.y + offset).clamp(min_y, max_y);
                    let _ = w.set_position(PhysicalPosition::new(nx, ny));
                }
            }
            crate::window::strip_frame(&w, true);
            crate::window::take_focus(&w);
        }
        Err(e) => core::log_launch(&format!("devkit window ({label}): {e}")),
    }
}

/// The big tools (Contador, Comparador) open at most 90% of the monitor's usable height (and 92% of its width),
/// keeping their proportion; on a big monitor they keep their full size. Then the window is centred again.
fn fit_to_monitor(w: &tauri::WebviewWindow, spec: &ToolSpec) {
    let Some(m) = w.current_monitor().ok().flatten() else { return };
    let sf = m.scale_factor();
    let wa = m.work_area();
    let (max_w, max_h) = (wa.size.width as f64 / sf * 0.92, wa.size.height as f64 / sf * 0.90);
    if spec.init_w <= max_w && spec.init_h <= max_h { return; }
    let k = (max_w / spec.init_w).min(max_h / spec.init_h);
    let (nw, nh) = ((spec.init_w * k).max(spec.min_w), (spec.init_h * k).max(spec.min_h));
    let _ = w.set_size(tauri::LogicalSize::new(nw, nh));
    let _ = w.center();
}

fn resolve_label(label: &str) -> String {
    if label.starts_with("devkit") {
        label.to_string()
    } else {
        "devkit-cpf".to_string()
    }
}

/// Maximizar / Restaurar for the calling `devkit-<tool>` window.
/// Returns whether that window is maximized now.
pub fn toggle_max(label: &str) -> bool {
    let key = resolve_label(label);
    let Some(w) = core::app().get_webview_window(&key) else { return false };
    let mut before = before_map().lock().unwrap();
    if let Some((pos, size)) = before.remove(&key) {
        place(&w, pos.x, pos.y, size.width as i32, size.height as i32, false, true);
        return false;
    }
    let (Ok(pos), Ok(size)) = (w.outer_position(), w.outer_size()) else { return false };
    let Some(m) = w.current_monitor().ok().flatten() else { return false };
    let wa = m.work_area();
    before.insert(key, (pos, size));
    place(&w, wa.position.x, wa.position.y, wa.size.width as i32, wa.size.height as i32, true, true);
    true
}

/// the window's outer rectangle, in physical px. The rounded cut of the window (window.rs strip_frame) is redone
/// here too: a programmatic resize does not reach its WM_SIZE, and the old cut would hide the rest.
/// Maximized: no cut (square, it fills the work area); otherwise 12 px corners again.
/// Maximized it is also no longer "always on top", so Hawk (always on top) stays in front of it, even when the
/// Kit is clicked; restored, it is always on top again.
/// `topmost`: the window is "always on top" when not maximized (the Kit is; the phone window is a normal window).
pub(crate) fn place(w: &tauri::WebviewWindow, x: i32, y: i32, width: i32, height: i32, maximized: bool, topmost: bool) {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn, HRGN};
        use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE};
        let Ok(h) = w.hwnd() else { return };
        let hwnd = HWND(h.0 as _);
        unsafe {
            let on_top = topmost && !maximized;
            let _ = w.set_always_on_top(on_top);
            let _ = SetWindowPos(hwnd, if on_top { HWND_TOPMOST } else { HWND_NOTOPMOST }, x, y, width, height, SWP_NOACTIVATE);
            if maximized {
                let _ = SetWindowRgn(hwnd, HRGN::default(), true);
            } else {
                let r = ((12.0 * w.scale_factor().unwrap_or(1.0)).round() as i32).max(1);
                let _ = SetWindowRgn(hwnd, CreateRoundRectRgn(0, 0, width + 1, height + 1, r * 2, r * 2), true); // Windows owns it
            }
        }
    }
    #[cfg(target_os = "linux")]
    crate::linux::devkit::place(w, x, y, width, height, maximized, topmost);
}

/// Minimizar: to the taskbar (for the calling `devkit-<tool>` window)
pub fn minimize(label: &str) {
    let key = resolve_label(label);
    if let Some(w) = core::app().get_webview_window(&key) { let _ = w.minimize(); }
}

/// Close a single `devkit-<tool>` window (called by its own Fechar / Esc button).
pub fn close_window(label: &str) {
    let key = resolve_label(label);
    before_map().lock().unwrap().remove(&key);
    if let Some(w) = core::app().get_webview_window(&key) { let _ = w.close(); }
}

/// Close all open Kit Desenvolvedor windows (`devkit` and every `devkit-<tool>`). Called when the service is disabled.
pub fn close() {
    let app = core::app();
    before_map().lock().unwrap().clear();
    if let Some(w) = app.get_webview_window("devkit") { let _ = w.close(); }
    for spec in TOOLS {
        let label = format!("devkit-{}", spec.id);
        if let Some(w) = app.get_webview_window(&label) { let _ = w.close(); }
    }
}

/// Open DevKit windows currently in always-on-top mode (non-maximized).
pub fn always_on_top_windows() -> Vec<tauri::WebviewWindow> {
    let app = core::app();
    let maximized = before_map().lock().unwrap();
    let mut out = Vec::new();
    for spec in TOOLS {
        let label = format!("devkit-{}", spec.id);
        if !maximized.contains_key(&label) {
            if let Some(w) = app.get_webview_window(&label) {
                if w.is_visible().unwrap_or(false) {
                    out.push(w);
                }
            }
        }
    }
    if !maximized.contains_key("devkit") {
        if let Some(w) = app.get_webview_window("devkit") {
            if w.is_visible().unwrap_or(false) {
                out.push(w);
            }
        }
    }
    out
}
