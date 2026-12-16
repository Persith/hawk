//! Shared Linux screen capture (`x11rb` XShm/RandR on X11, `ashpd` Screenshot portal on Wayland),
//! multi-monitor selection/freeze GTK overlay (`Overlay`), GTK clipboard, and `rfd` dialogs.

use crate::core::{self, emit};
use crate::linux::layer_shell;
use gtk::cairo;
use gtk::gdk;
use gtk::gdk_pixbuf;
use gtk::prelude::*;
use image::{ColorType, ImageEncoder};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use tauri::Manager;

#[derive(Clone)]
pub struct CapturedMonitor {
    pub x: i32,          // logical monitor X
    pub y: i32,          // logical monitor Y
    pub logical_w: i32,  // logical monitor width
    pub logical_h: i32,  // logical monitor height
    pub scale: f32,      // scale factor (>= 1.0)
    pub img_w: u32,      // backing image width in pixels
    pub img_h: u32,      // backing image height in pixels
    pub rgba: Vec<u8>,   // RGBA8 length = img_w * img_h * 4
}

pub struct MonitorRect<'a> {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub scale: f32,
    pub img_w: u32,
    pub img_h: u32,
    pub rgba: &'a [u8],
}

impl CapturedMonitor {
    pub fn as_rect(&self) -> MonitorRect<'_> {
        MonitorRect {
            x: self.x,
            y: self.y,
            w: self.logical_w,
            h: self.logical_h,
            scale: self.scale,
            img_w: self.img_w,
            img_h: self.img_h,
            rgba: &self.rgba,
        }
    }
}

pub fn encode_rgba_png(w: u32, h: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let enc = image::codecs::png::PngEncoder::new(&mut out);
    enc.write_image(rgba, w, h, ColorType::Rgba8.into())
        .map_err(|e| e.to_string())?;
    Ok(out)
}

/// Crops a virtual logical rectangle `(rx, ry, rw, rh)` across `monitors` (even with mixed scales).
/// If `max_dim > 0`, downscales proportionally so `max(w, h) <= max_dim`.
/// Returns `(out_w, out_h, rgba, logical_center)`.
pub fn crop_virtual_region(
    monitors: &[MonitorRect<'_>],
    rect_logical: (i32, i32, i32, i32),
    max_dim: u32,
) -> Option<(u32, u32, Vec<u8>, (i32, i32))> {
    let (rx, ry, rw, rh) = rect_logical;
    if rw <= 0 || rh <= 0 || monitors.is_empty() {
        return None;
    }
    let r_right = rx + rw;
    let r_bottom = ry + rh;

    let overlapping: Vec<&MonitorRect<'_>> = monitors
        .iter()
        .filter(|m| m.x < r_right && m.x + m.w > rx && m.y < r_bottom && m.y + m.h > ry)
        .collect();
    if overlapping.is_empty() {
        return None;
    }

    // Use the highest scale factor among overlapping monitors so single-monitor captures keep 1:1 native pixels.
    let target_scale = overlapping
        .iter()
        .map(|m| m.scale.max(1.0))
        .fold(1.0_f32, f32::max);

    let out_w = ((rw as f32) * target_scale).round().max(1.0) as u32;
    let out_h = ((rh as f32) * target_scale).round().max(1.0) as u32;
    let mut rgba = vec![0u8; (out_w * out_h * 4) as usize];

    for py in 0..out_h {
        let ly = ry as f32 + (py as f32 + 0.5) / target_scale;
        for px in 0..out_w {
            let lx = rx as f32 + (px as f32 + 0.5) / target_scale;
            if let Some(m) = overlapping.iter().find(|m| {
                lx >= m.x as f32 && lx < (m.x + m.w) as f32 && ly >= m.y as f32 && ly < (m.y + m.h) as f32
            }) {
                if m.w > 0 && m.h > 0 && m.img_w > 0 && m.img_h > 0 {
                    let sx = (((lx - m.x as f32) / m.w as f32) * m.img_w as f32)
                        .floor()
                        .clamp(0.0, (m.img_w - 1) as f32) as usize;
                    let sy = (((ly - m.y as f32) / m.h as f32) * m.img_h as f32)
                        .floor()
                        .clamp(0.0, (m.img_h - 1) as f32) as usize;
                    let src_idx = (sy * m.img_w as usize + sx) * 4;
                    let dst_idx = (py as usize * out_w as usize + px as usize) * 4;
                    if src_idx + 4 <= m.rgba.len() && dst_idx + 4 <= rgba.len() {
                        rgba[dst_idx..dst_idx + 4].copy_from_slice(&m.rgba[src_idx..src_idx + 4]);
                    }
                }
            }
        }
    }

    let center = (rx + rw / 2, ry + rh / 2);
    if max_dim > 0 && out_w.max(out_h) > max_dim {
        let img = image::RgbaImage::from_raw(out_w, out_h, rgba)?;
        let scale_down = max_dim as f32 / out_w.max(out_h) as f32;
        let nw = ((out_w as f32 * scale_down).round() as u32).max(1);
        let nh = ((out_h as f32 * scale_down).round() as u32).max(1);
        let resized = image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle);
        return Some((nw, nh, resized.into_raw(), center));
    }

    Some((out_w, out_h, rgba, center))
}

pub(crate) fn gdk_monitors_geometry() -> Vec<(i32, i32, i32, i32, f32)> {
    if core::APP.get().is_none() {
        return Vec::new();
    }
    crate::linux::window::on_main(|| {
        let Some(display) = gdk::Display::default() else {
            return Vec::new();
        };
        let n = display.n_monitors();
        let mut out = Vec::with_capacity(n as usize);
        for i in 0..n {
            if let Some(m) = display.monitor(i) {
                let g = m.geometry();
                let s = m.scale_factor().max(1) as f32;
                out.push((g.x(), g.y(), g.width(), g.height(), s));
            }
        }
        out
    })
    .unwrap_or_default()
}

pub fn capture_screens() -> Result<Vec<CapturedMonitor>, String> {
    if crate::linux::env::uses_wayland_gtk() {
        capture_wayland_portal()
    } else {
        capture_x11_xcap()
    }
}

fn capture_x11_xcap() -> Result<Vec<CapturedMonitor>, String> {
    use x11rb::connection::Connection;
    use x11rb::protocol::randr::ConnectionExt as _;
    use x11rb::protocol::shm::ConnectionExt as _;
    use x11rb::protocol::xproto::{ConnectionExt as _, ImageFormat};

    let (conn, screen_num) = x11rb::rust_connection::RustConnection::connect(None)
        .map_err(|e| format!("Falha ao conectar no X11 para captura: {e}"))?;
    let screen = &conn.setup().roots[screen_num];
    let gdk_geos = gdk_monitors_geometry();

    let mut rects: Vec<(i16, i16, u16, u16)> = Vec::new();
    if let Ok(res_cookie) = conn.randr_get_screen_resources_current(screen.root) {
        if let Ok(res) = res_cookie.reply() {
            for &crtc in &res.crtcs {
                if let Ok(c_cookie) = conn.randr_get_crtc_info(crtc, res.config_timestamp) {
                    if let Ok(info) = c_cookie.reply() {
                        if info.width > 0 && info.height > 0 && !info.outputs.is_empty() {
                            rects.push((info.x, info.y, info.width, info.height));
                        }
                    }
                }
            }
        }
    }
    if rects.is_empty() {
        rects.push((0, 0, screen.width_in_pixels, screen.height_in_pixels));
    }

    let has_shm = conn
        .shm_query_version()
        .ok()
        .and_then(|c| c.reply().ok())
        .is_some();

    let bgrx_to_rgba = |src: &[u8], w: usize, h: usize| -> Vec<u8> {
        let mut rgba = vec![0u8; w * h * 4];
        for (dst, px) in rgba.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
            dst[0] = px[2]; // R
            dst[1] = px[1]; // G
            dst[2] = px[0]; // B
            dst[3] = 255;   // A
        }
        rgba
    };

    let grab_xshm = |x: i16, y: i16, w: u16, h: u16| -> Option<Vec<u8>> {
        if !has_shm {
            return None;
        }
        let byte_len = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
        let shmid = unsafe { libc::shmget(libc::IPC_PRIVATE, byte_len, libc::IPC_CREAT | 0o600) };
        if shmid < 0 {
            return None;
        }
        let ptr = unsafe { libc::shmat(shmid, std::ptr::null(), 0) };
        // Mark immediately for auto-removal when detached or on process exit.
        unsafe { libc::shmctl(shmid, libc::IPC_RMID, std::ptr::null_mut()) };
        if ptr == usize::MAX as *mut libc::c_void || ptr.is_null() {
            return None;
        }
        let seg = conn.generate_id().ok()?;
        let attached = conn.shm_attach(seg, shmid as u32, false).ok()?.check().is_ok();
        let rgba = if attached {
            let reply = conn
                .shm_get_image(
                    screen.root,
                    x,
                    y,
                    w,
                    h,
                    u32::MAX,
                    ImageFormat::Z_PIXMAP.into(),
                    seg,
                    0,
                )
                .ok()
                .and_then(|c| c.reply().ok());
            let _ = conn.shm_detach(seg);
            reply.and_then(|r| {
                let raw = unsafe { std::slice::from_raw_parts(ptr as *const u8, byte_len) };
                (r.depth >= 24).then(|| bgrx_to_rgba(raw, w as usize, h as usize))
            })
        } else {
            None
        };
        unsafe { libc::shmdt(ptr) };
        rgba
    };

    let mut out = Vec::with_capacity(rects.len());
    for (idx, (rx, ry, rw, rh)) in rects.into_iter().enumerate() {
        let rgba = if let Some(px) = grab_xshm(rx, ry, rw, rh) {
            px
        } else {
            let reply = conn
                .get_image(ImageFormat::Z_PIXMAP, screen.root, rx, ry, rw, rh, u32::MAX)
                .map_err(|e| format!("Falha na captura X11 do monitor {}: {e}", idx + 1))?
                .reply()
                .map_err(|e| format!("Falha ao ler pixels X11 do monitor {}: {e}", idx + 1))?;
            bgrx_to_rgba(&reply.data, rw as usize, rh as usize)
        };
        let img_w = rw as u32;
        let img_h = rh as u32;
        let (x, y, logical_w, logical_h, eff_scale) =
            if let Some((gx, gy, gw, gh, gs)) = gdk_geos.get(idx).copied() {
                (gx, gy, gw.max(1), gh.max(1), (img_w as f32 / gw.max(1) as f32).max(gs))
            } else {
                (rx as i32, ry as i32, rw.max(1) as i32, rh.max(1) as i32, 1.0)
            };
        out.push(CapturedMonitor {
            x,
            y,
            logical_w,
            logical_h,
            scale: eff_scale,
            img_w,
            img_h,
            rgba,
        });
    }
    if out.is_empty() {
        return Err("Nenhum monitor encontrado para captura.".into());
    }
    Ok(out)
}

/// Fast single-rectangle XShm / GetImage capture in native BGRx/BGRA (`[B, G, R, X]`) byte order,
/// shared by live KVM screen streaming to avoid redundant RGBA conversions or duplicate XShm setup.
pub fn capture_x11_rect_bgrx(rx: i16, ry: i16, rw: u16, rh: u16, out: &mut Vec<u8>) -> bool {
    use x11rb::connection::Connection;
    use x11rb::protocol::shm::ConnectionExt as _;
    use x11rb::protocol::xproto::{ConnectionExt as _, ImageFormat};

    if rw == 0 || rh == 0 {
        return false;
    }
    let Ok((conn, screen_num)) = x11rb::rust_connection::RustConnection::connect(None) else {
        return false;
    };
    let screen = &conn.setup().roots[screen_num];
    let need = (rw as usize).saturating_mul(rh as usize).saturating_mul(4);
    let has_shm = conn
        .shm_query_version()
        .ok()
        .and_then(|c| c.reply().ok())
        .is_some();

    if has_shm {
        let shmid = unsafe { libc::shmget(libc::IPC_PRIVATE, need, libc::IPC_CREAT | 0o600) };
        if shmid >= 0 {
            let ptr = unsafe { libc::shmat(shmid, std::ptr::null(), 0) };
            unsafe { libc::shmctl(shmid, libc::IPC_RMID, std::ptr::null_mut()) };
            if ptr != usize::MAX as *mut libc::c_void && !ptr.is_null() {
                if let Ok(seg) = conn.generate_id() {
                    let ok = conn.shm_attach(seg, shmid as u32, false).ok().and_then(|c| c.check().ok()).is_some();
                    if ok {
                        let rep = conn
                            .shm_get_image(
                                screen.root,
                                rx,
                                ry,
                                rw,
                                rh,
                                u32::MAX,
                                ImageFormat::Z_PIXMAP.into(),
                                seg,
                                0,
                            )
                            .ok()
                            .and_then(|c| c.reply().ok());
                        let _ = conn.shm_detach(seg);
                        let _ = conn.flush();
                        if rep.map_or(false, |r| r.depth >= 24) {
                            let raw = unsafe { std::slice::from_raw_parts(ptr as *const u8, need) };
                            out.resize(need, 0);
                            out.copy_from_slice(raw);
                            unsafe { libc::shmdt(ptr) };
                            return true;
                        }
                    }
                }
                unsafe { libc::shmdt(ptr) };
            }
        }
    }

    let Ok(cookie) = conn.get_image(ImageFormat::Z_PIXMAP, screen.root, rx, ry, rw, rh, u32::MAX) else {
        return false;
    };
    let Ok(reply) = cookie.reply() else { return false };
    if reply.data.len() < need {
        return false;
    }
    out.resize(need, 0);
    out.copy_from_slice(&reply.data[..need]);
    true
}

fn capture_wayland_portal() -> Result<Vec<CapturedMonitor>, String> {
    let uri_res: Result<String, String> = tauri::async_runtime::block_on(async {
        let req = ashpd::desktop::screenshot::Screenshot::request()
            .interactive(false)
            .modal(true)
            .send()
            .await
            .map_err(|e| format!("Portal Screenshot indisponível: {e}"))?;
        let resp = req
            .response()
            .map_err(|e| format!("Captura recusada ou cancelada no Wayland: {e}"))?;
        Ok(resp.uri().to_string())
    });

    let uri_str = match uri_res {
        Ok(u) => u,
        Err(e) => {
            emit("hawk-error", &e);
            return Err(e);
        }
    };

    let path = url_to_path(&uri_str).ok_or_else(|| "URI de screenshot inválida".to_string())?;
    let bytes = std::fs::read(&path).map_err(|e| format!("Erro ao ler captura do portal: {e}"))?;
    let _ = std::fs::remove_file(&path);

    let full = image::load_from_memory(&bytes)
        .map_err(|e| format!("Falha ao decodificar PNG do portal: {e}"))?
        .to_rgba8();
    let full_w = full.width();
    let full_h = full.height();

    let gdk_geos = gdk_monitors_geometry();
    if gdk_geos.is_empty() {
        return Ok(vec![CapturedMonitor {
            x: 0,
            y: 0,
            logical_w: full_w as i32,
            logical_h: full_h as i32,
            scale: 1.0,
            img_w: full_w,
            img_h: full_h,
            rgba: full.into_raw(),
        }]);
    }

    let min_x = gdk_geos.iter().map(|g| g.0).min().unwrap_or(0);
    let min_y = gdk_geos.iter().map(|g| g.1).min().unwrap_or(0);
    let max_logical_w = gdk_geos.iter().map(|g| g.0 - min_x + g.2).max().unwrap_or(1).max(1);
    let ratio_x = full_w as f32 / max_logical_w as f32;

    let mut out = Vec::with_capacity(gdk_geos.len());
    for (gx, gy, gw, gh, gs) in gdk_geos {
        let eff_scale = ratio_x.max(gs);
        let px = (((gx - min_x) as f32 * eff_scale).round() as u32).min(full_w.saturating_sub(1));
        let py = (((gy - min_y) as f32 * eff_scale).round() as u32).min(full_h.saturating_sub(1));
        let pw = ((gw as f32 * eff_scale).round() as u32).clamp(1, full_w.saturating_sub(px).max(1));
        let ph = ((gh as f32 * eff_scale).round() as u32).clamp(1, full_h.saturating_sub(py).max(1));
        let cropped = image::imageops::crop_imm(&full, px, py, pw, ph).to_image();
        out.push(CapturedMonitor {
            x: gx,
            y: gy,
            logical_w: gw,
            logical_h: gh,
            scale: pw as f32 / gw.max(1) as f32,
            img_w: pw,
            img_h: ph,
            rgba: cropped.into_raw(),
        });
    }
    Ok(out)
}

fn url_to_path(uri: &str) -> Option<PathBuf> {
    let raw = uri.strip_prefix("file://")?;
    let stripped = raw.strip_prefix("localhost").unwrap_or(raw);
    let mut out = Vec::with_capacity(stripped.len());
    let b = stripped.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(hex) = std::str::from_utf8(&b[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(b[i]);
        i += 1;
    }
    Some(PathBuf::from(String::from_utf8_lossy(&out).to_string()))
}

// ---------------------------------------------------------------- GTK Clipboard

pub fn clipboard_set_text(text: &str) -> bool {
    let t = text.to_string();
    crate::linux::window::on_main(move || {
        let cb = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD);
        cb.set_text(&t);
        cb.store();
        true
    })
    .unwrap_or(false)
}

pub fn clipboard_set_png(png: &[u8]) -> bool {
    let bytes = png.to_vec();
    crate::linux::window::on_main(move || {
        let Ok(loader) = gdk_pixbuf::PixbufLoader::with_type("png") else {
            return false;
        };
        if loader.write(&bytes).is_err() || loader.close().is_err() {
            return false;
        }
        let Some(pix) = loader.pixbuf() else {
            return false;
        };
        let cb = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD);
        cb.set_image(&pix);
        cb.store();
        true
    })
    .unwrap_or(false)
}

// ---------------------------------------------------------------- rfd Dialogs (parented on main thread)

fn parent_window(label: &str) -> Option<tauri::WebviewWindow> {
    core::app().get_webview_window(label)
}

pub fn pick_file(owner_label: &str, title: &str, filter_name: Option<(&str, &[&str])>) -> Option<PathBuf> {
    let label = owner_label.to_string();
    let title = title.to_string();
    let filter = filter_name.map(|(n, exts)| {
        (
            n.to_string(),
            exts.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
        )
    });
    crate::linux::window::on_main(move || {
        let mut dlg = rfd::FileDialog::new().set_title(&title);
        if let Some((fname, exts)) = filter {
            let refs: Vec<&str> = exts.iter().map(String::as_str).collect();
            dlg = dlg.add_filter(&fname, &refs);
            dlg = dlg.add_filter("Todos os arquivos", &["*"]);
        }
        if let Some(p) = parent_window(&label) {
            dlg = dlg.set_parent(&p);
        }
        dlg.pick_file()
    })
    .flatten()
}

pub fn pick_files(owner_label: &str, title: &str) -> Option<Vec<PathBuf>> {
    let label = owner_label.to_string();
    let title = title.to_string();
    crate::linux::window::on_main(move || {
        let mut dlg = rfd::FileDialog::new().set_title(&title);
        if let Some(p) = parent_window(&label) {
            dlg = dlg.set_parent(&p);
        }
        dlg.pick_files()
    })
    .flatten()
}

pub fn pick_folder(owner_label: &str, title: &str) -> Option<PathBuf> {
    let label = owner_label.to_string();
    let title = title.to_string();
    crate::linux::window::on_main(move || {
        let mut dlg = rfd::FileDialog::new().set_title(&title);
        if let Some(p) = parent_window(&label) {
            dlg = dlg.set_parent(&p);
        }
        dlg.pick_folder()
    })
    .flatten()
}

pub fn save_png_dialog(owner_label: &str, title: &str, file_name: &str) -> Option<PathBuf> {
    let label = owner_label.to_string();
    let title = title.to_string();
    let fname = file_name.to_string();
    crate::linux::window::on_main(move || {
        let mut dlg = rfd::FileDialog::new()
            .set_title(&title)
            .set_file_name(&fname)
            .add_filter("Imagem PNG", &["png"]);
        if let Some(p) = parent_window(&label) {
            dlg = dlg.set_parent(&p);
        }
        dlg.save_file()
    })
    .flatten()
}

// ---------------------------------------------------------------- Fullscreen GTK overlay (Picker + BoxSelect)

pub enum OverlayKind {
    ColorPicker,
    BoxSelect,
}

pub struct OverlayCallbacks {
    pub kind: OverlayKind,
    pub on_hover: Option<Box<dyn Fn(&[CapturedMonitor], usize, i32, i32) + Send + Sync>>,
    pub on_scroll: Option<Box<dyn Fn(i32) + Send + Sync>>,
    pub on_click_pixel: Option<Box<dyn Fn(&[CapturedMonitor], usize, i32, i32) + Send + Sync>>,
    pub on_box_done: Option<Box<dyn Fn(&[CapturedMonitor], (i32, i32, i32, i32)) + Send + Sync>>,
    pub on_cancel: Box<dyn Fn() + Send + Sync>,
}

thread_local! {
    static OVERLAY_WINDOWS: RefCell<Vec<gtk::Window>> = const { RefCell::new(Vec::new()) };
}

pub fn close_overlay() {
    crate::linux::window::on_main(|| {
        let wins: Vec<gtk::Window> = OVERLAY_WINDOWS.with(|cell| std::mem::take(&mut *cell.borrow_mut()));
        for w in wins {
            unsafe {
                w.destroy();
            }
        }
    });
}

fn rgba_to_cairo_surface(w: u32, h: u32, rgba: &[u8]) -> Option<cairo::ImageSurface> {
    let stride = cairo::Format::ARgb32.stride_for_width(w).ok()? as usize;
    let mut bgra = vec![0u8; stride * h as usize];
    for y in 0..h as usize {
        let src_row = &rgba[y * w as usize * 4..(y + 1) * w as usize * 4];
        let dst_row = &mut bgra[y * stride..y * stride + w as usize * 4];
        for x in 0..w as usize {
            let s = x * 4;
            dst_row[s] = src_row[s + 2];     // B
            dst_row[s + 1] = src_row[s + 1]; // G
            dst_row[s + 2] = src_row[s];     // R
            dst_row[s + 3] = 255;            // A
        }
    }
    cairo::ImageSurface::create_for_data(bgra, cairo::Format::ARgb32, w as i32, h as i32, stride as i32).ok()
}

pub fn open_overlay(monitors: Vec<CapturedMonitor>, cb: OverlayCallbacks) {
    close_overlay();
    let mons = Arc::new(monitors);
    let cb = Arc::new(cb);

    crate::linux::window::on_main(move || {
        let display = gdk::Display::default();
        let selection: Rc<RefCell<Option<(i32, i32, i32, i32)>>> = Rc::new(RefCell::new(None));
        let areas: Rc<RefCell<Vec<gtk::DrawingArea>>> = Rc::new(RefCell::new(Vec::new()));
        let mut created = Vec::with_capacity(mons.len());

        for (idx, mon) in mons.iter().enumerate() {
            let win = gtk::Window::new(gtk::WindowType::Toplevel);
            win.set_decorated(false);
            win.set_skip_taskbar_hint(true);
            win.set_skip_pager_hint(true);
            win.set_resizable(false);
            win.set_app_paintable(true);
            win.set_keep_above(true);
            win.set_accept_focus(true);
            win.set_default_size(mon.logical_w, mon.logical_h);

            let gdk_mon = display.as_ref().and_then(|d| d.monitor(idx as i32));
            let is_layer = layer_shell::init_fullscreen_overlay(&win, gdk_mon.as_ref(), true);
            if !is_layer {
                win.move_(mon.x, mon.y);
            }

            let area = gtk::DrawingArea::new();
            area.set_can_focus(true);
            area.add_events(
                gdk::EventMask::POINTER_MOTION_MASK
                    | gdk::EventMask::BUTTON_PRESS_MASK
                    | gdk::EventMask::BUTTON_RELEASE_MASK
                    | gdk::EventMask::SCROLL_MASK
                    | gdk::EventMask::KEY_PRESS_MASK,
            );
            areas.borrow_mut().push(area.clone());

            let surface = rgba_to_cairo_surface(mon.img_w, mon.img_h, &mon.rgba);
            let mon_x = mon.x;
            let mon_y = mon.y;
            let mon_w = mon.logical_w;
            let mon_h = mon.logical_h;
            let img_w = mon.img_w;
            let img_h = mon.img_h;
            let is_box = matches!(cb.kind, OverlayKind::BoxSelect);
            let sel_draw = selection.clone();

            area.connect_draw(move |_w, cr| {
                if let Some(surf) = &surface {
                    let sx = mon_w as f64 / img_w.max(1) as f64;
                    let sy = mon_h as f64 / img_h.max(1) as f64;
                    cr.save().ok();
                    cr.scale(sx, sy);
                    let _ = cr.set_source_surface(surf, 0.0, 0.0);
                    let _ = cr.paint();
                    cr.restore().ok();
                }
                if is_box {
                    cr.set_source_rgba(0.0, 0.0, 0.0, 106.0 / 255.0);
                    if let Some((ax, ay, bx, by)) = *sel_draw.borrow() {
                        let rx = ax.min(bx) - mon_x;
                        let ry = ay.min(by) - mon_y;
                        let rw = (ax - bx).abs();
                        let rh = (ay - by).abs();
                        // Dim everything except the active selection hole on this monitor.
                        cr.new_sub_path();
                        cr.rectangle(0.0, 0.0, mon_w as f64, mon_h as f64);
                        if rw > 0 && rh > 0 {
                            cr.rectangle((rx + rw) as f64, ry as f64, -rw as f64, rh as f64);
                        }
                        cr.set_fill_rule(cairo::FillRule::EvenOdd);
                        let _ = cr.fill();
                        if rw > 0 && rh > 0 {
                            cr.set_line_width(1.5);
                            cr.set_source_rgba(0.39, 0.82, 1.0, 0.95);
                            cr.rectangle(rx as f64 + 0.5, ry as f64 + 0.5, rw as f64, rh as f64);
                            let _ = cr.stroke();
                        }
                    } else {
                        cr.rectangle(0.0, 0.0, mon_w as f64, mon_h as f64);
                        let _ = cr.fill();
                    }
                }
                gtk::glib::Propagation::Proceed
            });

            let cb_motion = cb.clone();
            let mons_m = mons.clone();
            let sel_m = selection.clone();
            let areas_m = areas.clone();
            area.connect_motion_notify_event(move |_a, ev| {
                let (lx, ly) = ev.position();
                let gx = mon_x + lx.round() as i32;
                let gy = mon_y + ly.round() as i32;
                if matches!(cb_motion.kind, OverlayKind::ColorPicker) {
                    if let Some(f) = &cb_motion.on_hover {
                        f(&mons_m, idx, lx.round() as i32, ly.round() as i32);
                    }
                } else {
                    let mut guard = sel_m.borrow_mut();
                    if let Some((ax, ay, _, _)) = *guard {
                        *guard = Some((ax, ay, gx, gy));
                        drop(guard);
                        for a in areas_m.borrow().iter() {
                            a.queue_draw();
                        }
                    }
                }
                gtk::glib::Propagation::Stop
            });

            let cb_scroll = cb.clone();
            area.connect_scroll_event(move |_a, ev| {
                if let Some(f) = &cb_scroll.on_scroll {
                    let delta = match ev.direction() {
                        gdk::ScrollDirection::Up => 1,
                        gdk::ScrollDirection::Down => -1,
                        gdk::ScrollDirection::Smooth => {
                            let (_, dy) = ev.delta();
                            if dy < 0.0 { 1 } else if dy > 0.0 { -1 } else { 0 }
                        }
                        _ => 0,
                    };
                    if delta != 0 {
                        f(delta);
                    }
                }
                gtk::glib::Propagation::Stop
            });

            let cb_press = cb.clone();
            let mons_p = mons.clone();
            let sel_p = selection.clone();
            let areas_p = areas.clone();
            area.connect_button_press_event(move |_a, ev| {
                let (lx, ly) = ev.position();
                let gx = mon_x + lx.round() as i32;
                let gy = mon_y + ly.round() as i32;
                match ev.button() {
                    1 => {
                        if matches!(cb_press.kind, OverlayKind::ColorPicker) {
                            if let Some(f) = &cb_press.on_click_pixel {
                                f(&mons_p, idx, lx.round() as i32, ly.round() as i32);
                            }
                        } else {
                            *sel_p.borrow_mut() = Some((gx, gy, gx, gy));
                            for a in areas_p.borrow().iter() {
                                a.queue_draw();
                            }
                        }
                    }
                    3 => {
                        if matches!(cb_press.kind, OverlayKind::BoxSelect) {
                            let had = sel_p.borrow_mut().take().is_some();
                            if had {
                                for a in areas_p.borrow().iter() {
                                    a.queue_draw();
                                }
                            } else {
                                (cb_press.on_cancel)();
                            }
                        } else {
                            (cb_press.on_cancel)();
                        }
                    }
                    _ => {}
                }
                gtk::glib::Propagation::Stop
            });

            let cb_rel = cb.clone();
            let mons_r = mons.clone();
            let sel_r = selection.clone();
            let areas_r = areas.clone();
            area.connect_button_release_event(move |_a, ev| {
                if ev.button() == 1 && matches!(cb_rel.kind, OverlayKind::BoxSelect) {
                    let Some((ax, ay, bx, by)) = sel_r.borrow_mut().take() else {
                        return gtk::glib::Propagation::Stop;
                    };
                    let rx = ax.min(bx);
                    let ry = ay.min(by);
                    let rw = (ax - bx).abs();
                    let rh = (ay - by).abs();
                    if rw < 6 || rh < 6 {
                        for a in areas_r.borrow().iter() {
                            a.queue_draw();
                        }
                    } else if let Some(f) = &cb_rel.on_box_done {
                        f(&mons_r, (rx, ry, rw, rh));
                    }
                }
                gtk::glib::Propagation::Stop
            });

            let cb_key = cb.clone();
            win.connect_key_press_event(move |_w, ev| {
                if ev.keyval() == gdk::keys::constants::Escape {
                    (cb_key.on_cancel)();
                    return gtk::glib::Propagation::Stop;
                }
                gtk::glib::Propagation::Proceed
            });

            win.add(&area);
            win.show_all();
            if let Some(gw) = win.window() {
                if let Some(cursor) = gdk::Cursor::for_display(&gw.display(), gdk::CursorType::Crosshair) {
                    gw.set_cursor(Some(&cursor));
                }
            }
            if !is_layer {
                win.move_(mon.x, mon.y);
            }
            let _ = win.present();
            area.grab_focus();
            created.push(win);
        }

        // Keep Hawk notch on top on X11/GNOME so hints and eyes remain visible above the overlay.
        if let Some(m) = crate::linux::window::main_window() {
            crate::linux::window::keep_on_top(&m);
        }
        OVERLAY_WINDOWS.with(|cell| *cell.borrow_mut() = created);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_solid(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
        let mut out = vec![0u8; (w * h * 4) as usize];
        for px in out.chunks_exact_mut(4) {
            px.copy_from_slice(&rgba);
        }
        out
    }

    #[test]
    fn crop_virtual_region_handles_mixed_monitor_scales() {
        // Left monitor: 100x100 logical @ scale 1.0 -> 100x100 px, red.
        let m1_px = make_solid(100, 100, [255, 0, 0, 255]);
        // Right monitor: 100x100 logical @ scale 2.0 -> 200x200 px, blue.
        let m2_px = make_solid(200, 200, [0, 0, 255, 255]);
        let mons = [
            MonitorRect { x: 0, y: 0, w: 100, h: 100, scale: 1.0, img_w: 100, img_h: 100, rgba: &m1_px },
            MonitorRect { x: 100, y: 0, w: 100, h: 100, scale: 2.0, img_w: 200, img_h: 200, rgba: &m2_px },
        ];

        // Inside 2x monitor keeps native 2x pixel dimensions (40x30 logical -> 80x60 px).
        let (w2, h2, px2, c2) = crop_virtual_region(&mons, (110, 20, 40, 30), 0).unwrap();
        assert_eq!((w2, h2), (80, 60));
        assert_eq!(c2, (130, 35));
        assert_eq!(&px2[0..4], &[0, 0, 255, 255]);

        // Crossing boundary from x=80..120 spans both monitors (red left, blue right) and honors max_dim cap.
        let (wc, hc, pxc, cc) = crop_virtual_region(&mons, (80, 10, 40, 20), 40).unwrap();
        assert_eq!((wc, hc), (40, 20));
        assert_eq!(cc, (100, 20));
        assert_eq!(&pxc[0..4], &[255, 0, 0, 255]);
        let right_idx = (35 * 4) as usize;
        assert_eq!(&pxc[right_idx..right_idx + 4], &[0, 0, 255, 255]);
    }

    #[test]
    fn captures_x11_monitors_when_display_available() {
        if std::env::var("DISPLAY").map_or(true, |v| v.is_empty()) {
            return;
        }
        let mons = capture_x11_xcap().expect("x11 capture on active DISPLAY");
        assert!(!mons.is_empty());
        assert!(mons[0].img_w > 0 && mons[0].img_h > 0);
        assert_eq!(mons[0].rgba.len(), (mons[0].img_w * mons[0].img_h * 4) as usize);
        let png = encode_rgba_png(mons[0].img_w, mons[0].img_h, &mons[0].rgba).expect("png");
        assert!(png.starts_with(b"\x89PNG"));
    }
}
