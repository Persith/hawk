//! Coletor de Cor (Ctrl+Alt+C): freezes all monitors in memory (`capture.rs`), shows the live
//! magnifier alongside the cursor on X11 and Wayland, copies HEX without `#` via GTK clipboard,
//! and keeps the last 8 picked colors in memory.

use crate::core::{self, emit};
use crate::linux::capture::{self, CapturedMonitor, OverlayCallbacks, OverlayKind};
use crate::linux::layer_shell;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::Mutex;
use tauri::{Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};

pub const LABEL: &str = "picker";
const MAX_COLORS: usize = 8;
const SPAN: [i32; 6] = [0, 21, 15, 11, 7, 5];
const ZOOM_MIN: i32 = 1;
const ZOOM_MAX: i32 = 5;

static ACTIVE: AtomicBool = AtomicBool::new(false);
static ZOOM: AtomicI32 = AtomicI32::new(0);
static LAST_POS: Mutex<Option<(usize, i32, i32)>> = Mutex::new(None);
static LAST_CACHE: Mutex<Option<Vec<CapturedMonitor>>> = Mutex::new(None);
static COLORS: Mutex<Vec<Value>> = Mutex::new(Vec::new());

pub fn list() -> Value {
    Value::Array(COLORS.lock().unwrap().clone())
}

pub fn active() -> bool {
    ACTIVE.load(Ordering::SeqCst)
}

pub fn toggle() {
    if active() {
        cancel();
    } else {
        start();
    }
}

fn start() {
    if crate::ocr::active() {
        return;
    }
    if ACTIVE.swap(true, Ordering::SeqCst) {
        return;
    }
    let monitors = match capture::capture_screens() {
        Ok(m) => m,
        Err(e) => {
            ACTIVE.store(false, Ordering::SeqCst);
            core::log_launch(&format!("picker: {e}"));
            return;
        }
    };
    ZOOM.store(ZOOM_MIN, Ordering::SeqCst);
    *LAST_POS.lock().unwrap() = None;
    *LAST_CACHE.lock().unwrap() = Some(monitors.clone());

    capture::open_overlay(
        monitors,
        OverlayCallbacks {
            kind: OverlayKind::ColorPicker,
            on_hover: Some(Box::new(|mons, mon_idx, lx, ly| {
                *LAST_POS.lock().unwrap() = Some((mon_idx, lx, ly));
                emit_sample(mons, mon_idx, lx, ly);
            })),
            on_scroll: Some(Box::new(|delta| {
                let z = ZOOM.load(Ordering::SeqCst);
                let next = (if delta > 0 { z + 1 } else { z - 1 }).clamp(ZOOM_MIN, ZOOM_MAX);
                ZOOM.store(next, Ordering::SeqCst);
                if let Some((idx, lx, ly)) = *LAST_POS.lock().unwrap() {
                    if let Some(mons) = LAST_CACHE.lock().unwrap().as_ref() {
                        emit_sample(mons, idx, lx, ly);
                    }
                }
            })),
            on_click_pixel: Some(Box::new(|mons, mon_idx, lx, ly| {
                pick_at(mons, mon_idx, lx, ly);
            })),
            on_box_done: None,
            on_cancel: Box::new(cancel),
        },
    );
}

pub fn cancel() {
    if !ACTIVE.swap(false, Ordering::SeqCst) {
        return;
    }
    ZOOM.store(0, Ordering::SeqCst);
    *LAST_POS.lock().unwrap() = None;
    *LAST_CACHE.lock().unwrap() = None;
    capture::close_overlay();
    hide_magnifier();
    emit("picker", json!({ "on": false }));
}

fn sample_at(mons: &[CapturedMonitor], mon_idx: usize, lx: i32, ly: i32) -> Option<(u8, u8, u8, Vec<String>, i32, i32, i32)> {
    let m = mons.get(mon_idx)?;
    if m.img_w == 0 || m.img_h == 0 || m.logical_w <= 0 || m.logical_h <= 0 {
        return None;
    }
    let sx = ((lx as f32 / m.logical_w as f32) * m.img_w as f32)
        .floor()
        .clamp(0.0, (m.img_w - 1) as f32) as i32;
    let sy = ((ly as f32 / m.logical_h as f32) * m.img_h as f32)
        .floor()
        .clamp(0.0, (m.img_h - 1) as f32) as i32;

    let idx_px = ((sy as usize) * (m.img_w as usize) + (sx as usize)) * 4;
    let (r, g, b) = (
        *m.rgba.get(idx_px)?,
        *m.rgba.get(idx_px + 1)?,
        *m.rgba.get(idx_px + 2)?,
    );

    let zoom = ZOOM.load(Ordering::SeqCst).clamp(ZOOM_MIN, ZOOM_MAX);
    let n = SPAN[zoom as usize];
    let half = n / 2;
    let mut px = Vec::with_capacity((n * n) as usize);
    for dy in 0..n {
        let py = (sy + dy - half).clamp(0, m.img_h as i32 - 1) as usize;
        for dx in 0..n {
            let cx = (sx + dx - half).clamp(0, m.img_w as i32 - 1) as usize;
            let off = (py * m.img_w as usize + cx) * 4;
            px.push(format!("#{:02X}{:02X}{:02X}", m.rgba[off], m.rgba[off + 1], m.rgba[off + 2]));
        }
    }
    Some((r, g, b, px, zoom, n, (m.x + lx) << 16 | ((m.y + ly) & 0xFFFF)))
}

fn emit_sample(mons: &[CapturedMonitor], mon_idx: usize, lx: i32, ly: i32) {
    if !active() {
        return;
    }
    let Some(m) = mons.get(mon_idx) else { return };
    let Some((r, g, b, px, zoom, n, _)) = sample_at(mons, mon_idx, lx, ly) else { return };
    place_magnifier(m, mon_idx, lx, ly);
    emit(
        "picker",
        json!({
            "on": true,
            "hex": format!("#{r:02X}{g:02X}{b:02X}"),
            "r": r,
            "g": g,
            "b": b,
            "zoom": zoom,
            "n": n,
            "px": px,
        }),
    );
}

fn pick_at(mons: &[CapturedMonitor], mon_idx: usize, lx: i32, ly: i32) {
    let Some((r, g, b, _, _, _, _)) = sample_at(mons, mon_idx, lx, ly) else {
        cancel();
        return;
    };
    if !ACTIVE.swap(false, Ordering::SeqCst) {
        return;
    }
    ZOOM.store(0, Ordering::SeqCst);
    *LAST_POS.lock().unwrap() = None;
    *LAST_CACHE.lock().unwrap() = None;
    capture::close_overlay();
    hide_magnifier();

    let hex = format!("#{r:02X}{g:02X}{b:02X}");
    let item = json!({ "hex": hex, "r": r, "g": g, "b": b });
    let list = {
        let mut c = COLORS.lock().unwrap();
        c.retain(|x| x["hex"] != item["hex"]);
        c.insert(0, item.clone());
        c.truncate(MAX_COLORS);
        c.clone()
    };
    let copied = copy(hex.trim_start_matches('#'));
    emit("picker", json!({ "on": false }));
    emit(
        "picker-picked",
        json!({
            "hex": item["hex"],
            "r": r,
            "g": g,
            "b": b,
            "list": list,
            "copied": copied,
        }),
    );
}

fn place_magnifier(m: &CapturedMonitor, mon_idx: usize, lx: i32, ly: i32) {
    let mon_x = m.x;
    let mon_y = m.y;
    let mon_w = m.logical_w;
    let mon_h = m.logical_h;
    let scale = m.scale as f64;
    crate::linux::window::on_main(move || {
        let app = core::app();
        let win = match app.get_webview_window(LABEL) {
            Some(w) => w,
            None => {
                let Ok(w) = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("picker/picker.html".into()))
                    .title("Hawk · Coletor de Cor")
                    .inner_size(176.0, 204.0)
                    .decorations(false)
                    .transparent(true)
                    .shadow(false)
                    .resizable(false)
                    .always_on_top(true)
                    .skip_taskbar(true)
                    .focused(false)
                    .visible(false)
                    .build()
                else {
                    return;
                };
                crate::linux::window::strip_frame(&w, false);
                let _ = w.set_ignore_cursor_events(true);
                w
            }
        };

        let mag_w = 180;
        let mag_h = 208;
        let mut x = lx + 24;
        let mut y = ly + 24;
        if x + mag_w > mon_w {
            x = (lx - 24 - mag_w).max(0);
        }
        if y + mag_h > mon_h {
            y = (ly - 24 - mag_h).max(0);
        }

        if !win.is_visible().unwrap_or(false) {
            let _ = win.show();
        }
        let gdk_mon = gtk::gdk::Display::default().and_then(|d| d.monitor(mon_idx as i32));
        if !layer_shell::place_overlay_popup(&win, gdk_mon.as_ref(), x, y) {
            let px = ((mon_x + x) as f64 * scale).round() as i32;
            let py = ((mon_y + y) as f64 * scale).round() as i32;
            let _ = win.set_position(PhysicalPosition::new(px, py));
            crate::linux::window::keep_on_top(&win);
        }
    });
}

fn hide_magnifier() {
    crate::linux::window::on_main(|| {
        if let Some(w) = core::app().get_webview_window(LABEL) {
            let _ = w.hide();
        }
    });
}

pub fn copy(text: &str) -> bool {
    capture::clipboard_set_text(text)
}
