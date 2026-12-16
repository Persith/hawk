//! Coletor de Texto (Ctrl+Alt+T) and Captura de Tela selection (Ctrl+Alt+S) on Linux.
//! Freezes all screens via `capture.rs` (X11 `xcap` / Wayland portal Screenshot), renders per-monitor
//! darkened selection overlays (`Overlay` layer-shell where available), and runs `tesseract` (`por+eng`).

use crate::core::{self, emit};
use crate::linux::capture::{self, CapturedMonitor, MonitorRect, OverlayCallbacks, OverlayKind};
use crate::linux::env::{self, distro_family, distro_install_command, DistroFamily};
use image::{ColorType, ImageEncoder};
use serde_json::{json, Value};
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

pub const VIEW_LABEL: &str = "ocrtext";
const MAX_TEXTS: usize = 6;
const MAX_OCR_DIM: u32 = 2600;
const OCR_LANGS: &str = "por+eng";

static ACTIVE: AtomicBool = AtomicBool::new(false);
static SHOT: AtomicBool = AtomicBool::new(false);
static TEXTS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static VIEW: Mutex<String> = Mutex::new(String::new());

pub fn active() -> bool {
    ACTIVE.load(Ordering::SeqCst)
}

pub fn list() -> Value {
    json!(TEXTS.lock().unwrap().clone())
}

pub fn toggle() {
    if active() {
        cancel();
    } else {
        start(false);
    }
}

pub fn toggle_shot() {
    if active() {
        cancel();
    } else {
        start(true);
    }
}

fn mode() -> &'static str {
    if SHOT.load(Ordering::SeqCst) {
        "shot"
    } else {
        "text"
    }
}

pub fn distro_ocr_packages(distro: &str) -> &'static [&'static str] {
    match distro_family(distro) {
        DistroFamily::Dnf => &["tesseract", "tesseract-langpack-por"],
        DistroFamily::Pacman => &["tesseract", "tesseract-data-por"],
        _ => &["tesseract-ocr", "tesseract-ocr-por"],
    }
}

pub fn availability() -> Value {
    let installed = env::find_in_path("tesseract").is_some();
    let langs = if installed {
        Command::new("tesseract")
            .arg("--list-langs")
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
            .unwrap_or_default()
    } else {
        String::new()
    };
    let has_por = langs.lines().any(|l| l.trim() == "por");
    let pkgs = distro_ocr_packages(&env::get().distro);
    let distro_cmd = distro_install_command(&env::get().distro, pkgs);
    json!({
        "installed": installed,
        "hasPor": has_por,
        "pkgs": pkgs,
        "distroCmd": distro_cmd,
    })
}

pub fn build_tesseract_args(input: &str, langs: &str) -> Vec<String> {
    vec![
        input.to_string(),
        "stdout".to_string(),
        "-l".to_string(),
        langs.to_string(),
        "--psm".to_string(),
        "6".to_string(),
    ]
}

fn set_hawk_visible_for_shot(visible: bool) {
    crate::linux::window::on_main(move || {
        let app = core::app();
        for label in ["main", crate::shot::LABEL] {
            if let Some(w) = app.get_webview_window(label) {
                if visible {
                    let _ = w.show();
                } else {
                    let _ = w.hide();
                }
            }
        }
    });
}

fn start(shot: bool) {
    if crate::picker::active() {
        return;
    }
    if ACTIVE.swap(true, Ordering::SeqCst) {
        return;
    }
    SHOT.store(shot, Ordering::SeqCst);

    if shot {
        set_hawk_visible_for_shot(false);
        std::thread::sleep(std::time::Duration::from_millis(80));
    }
    let cap = capture::capture_screens();
    if shot {
        set_hawk_visible_for_shot(true);
    }

    let monitors = match cap {
        Ok(m) => m,
        Err(e) => {
            ACTIVE.store(false, Ordering::SeqCst);
            core::log_launch(&format!("ocr capture: {e}"));
            return;
        }
    };

    capture::open_overlay(
        monitors,
        OverlayCallbacks {
            kind: OverlayKind::BoxSelect,
            on_hover: None,
            on_scroll: None,
            on_click_pixel: None,
            on_box_done: Some(Box::new(|mons, rect| {
                finish_selection(mons, rect);
            })),
            on_cancel: Box::new(cancel),
        },
    );
    emit("ocr", json!({ "on": true, "mode": mode() }));
}

pub fn cancel() {
    if !ACTIVE.swap(false, Ordering::SeqCst) {
        return;
    }
    capture::close_overlay();
    emit("ocr", json!({ "on": false, "mode": mode() }));
}

fn finish_selection(mons: &[CapturedMonitor], rect: (i32, i32, i32, i32)) {
    let shot = SHOT.load(Ordering::SeqCst);
    let rects: Vec<MonitorRect<'_>> = mons.iter().map(CapturedMonitor::as_rect).collect();
    let cropped = capture::crop_virtual_region(&rects, rect, if shot { 0 } else { MAX_OCR_DIM });
    capture::close_overlay();

    if ACTIVE.swap(false, Ordering::SeqCst) {
        emit("ocr", json!({ "on": false, "mode": mode() }));
        if let Some((w, h, rgba, center)) = cropped {
            std::thread::spawn(move || {
                if shot {
                    crate::shot::open(w as i32, h as i32, rgba, center);
                } else {
                    read(w, h, rgba);
                }
            });
        }
    }
}

fn recognize_rgba(w: u32, h: u32, rgba: &[u8]) -> Result<String, String> {
    if env::find_in_path("tesseract").is_none() {
        let cmd = distro_install_command(&env::get().distro, distro_ocr_packages(&env::get().distro))
            .unwrap_or_else(|| "tesseract-ocr e tesseract-ocr-por".into());
        return Err(format!("Tesseract não instalado. Rode: {cmd}"));
    }

    let mut png = Vec::new();
    let enc = image::codecs::png::PngEncoder::new(&mut png);
    enc.write_image(rgba, w, h, ColorType::Rgba8.into())
        .map_err(|e| format!("Falha ao codificar imagem para OCR: {e}"))?;

    let args = build_tesseract_args("stdin", OCR_LANGS);
    let mut child = Command::new("tesseract")
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Falha ao executar tesseract: {e}"))?;

    if let Some(mut sin) = child.stdin.take() {
        sin.write_all(&png)
            .map_err(|e| format!("Falha ao enviar imagem ao tesseract: {e}"))?;
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("Falha ao aguardar tesseract: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if err.contains("por") || err.contains("Error opening data file") {
            let cmd = distro_install_command(&env::get().distro, distro_ocr_packages(&env::get().distro))
                .unwrap_or_else(|| "tesseract-ocr-por".into());
            return Err(format!("Falta o pacote de idioma português do Tesseract ({cmd})."));
        }
        return Err(if err.is_empty() {
            "O Tesseract não conseguiu ler a imagem.".into()
        } else {
            err
        });
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub fn ocr_file(path: &std::path::Path) -> Result<String, String> {
    let img = image::open(path)
        .map_err(|e| format!("Não foi possível abrir a imagem para OCR: {e}"))?
        .to_rgba8();
    let (mut w, mut h) = (img.width(), img.height());
    let final_img = if w.max(h) > MAX_OCR_DIM {
        let k = MAX_OCR_DIM as f32 / w.max(h) as f32;
        w = ((w as f32 * k).round() as u32).max(1);
        h = ((h as f32 * k).round() as u32).max(1);
        image::imageops::resize(&img, w, h, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    recognize_rgba(w, h, &final_img.into_raw())
}

fn read(w: u32, h: u32, rgba: Vec<u8>) {
    match recognize_rgba(w, h, &rgba) {
        Ok(text) if !text.trim().is_empty() => {
            let text = text.trim().to_string();
            let copied = crate::picker::copy(&text);
            let list = {
                let mut t = TEXTS.lock().unwrap();
                t.retain(|x| *x != text);
                t.insert(0, text.clone());
                t.truncate(MAX_TEXTS);
                t.clone()
            };
            emit("ocr-done", json!({ "ok": true, "text": text, "copied": copied, "list": list }));
        }
        Ok(_) => emit("ocr-done", json!({ "ok": false, "error": "Nenhum texto encontrado na seleção" })),
        Err(e) => {
            core::log_launch(&format!("ocr: {e}"));
            emit("ocr-done", json!({ "ok": false, "error": e }));
        }
    }
}

pub fn copy(i: usize) -> bool {
    let t = TEXTS.lock().unwrap().get(i).cloned();
    t.map_or(false, |t| crate::picker::copy(&t))
}

pub fn view(i: usize) {
    let Some(text) = TEXTS.lock().unwrap().get(i).cloned() else { return };
    *VIEW.lock().unwrap() = text.clone();
    crate::linux::window::on_main(move || {
        let app = core::app();
        if let Some(w) = app.get_webview_window(VIEW_LABEL) {
            emit("ocr-view", text);
            let _ = w.show();
            crate::linux::window::take_focus(&w);
            return;
        }
        let built = WebviewWindowBuilder::new(app, VIEW_LABEL, WebviewUrl::App("ocrtext/ocrtext.html".into()))
            .title("Texto coletado")
            .inner_size(520.0, 440.0)
            .resizable(true)
            .center()
            .decorations(false)
            .shadow(false)
            .always_on_top(true)
            .build();
        match built {
            Ok(w) => {
                crate::linux::window::strip_frame(&w, true);
                crate::linux::window::take_focus(&w);
            }
            Err(e) => core::log_launch(&format!("ocr text window: {e}")),
        }
    });
}

pub fn view_text() -> String {
    VIEW.lock().unwrap().clone()
}

pub fn close_view() {
    crate::linux::window::on_main(|| {
        if let Some(w) = core::app().get_webview_window(VIEW_LABEL) {
            let _ = w.close();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_tesseract_command_line_with_por_eng() {
        assert_eq!(
            build_tesseract_args("stdin", "por+eng"),
            vec!["stdin", "stdout", "-l", "por+eng", "--psm", "6"]
        );
        assert_eq!(
            build_tesseract_args("/tmp/sample.png", "por+eng"),
            vec!["/tmp/sample.png", "stdout", "-l", "por+eng", "--psm", "6"]
        );
    }

    #[test]
    fn recognizes_rendered_text_with_tesseract_por_eng() {
        if env::find_in_path("tesseract").is_none() {
            return;
        }
        let av = availability();
        assert_eq!(av["installed"], json!(true));
        assert_eq!(av["hasPor"], json!(true));

        let mut surf = gtk::cairo::ImageSurface::create(gtk::cairo::Format::ARgb32, 420, 120).unwrap();
        {
            let cr = gtk::cairo::Context::new(&surf).unwrap();
            cr.set_source_rgb(1.0, 1.0, 1.0);
            cr.paint().unwrap();
            cr.set_source_rgb(0.0, 0.0, 0.0);
            cr.select_font_face("Sans", gtk::cairo::FontSlant::Normal, gtk::cairo::FontWeight::Bold);
            cr.set_font_size(40.0);
            cr.move_to(24.0, 72.0);
            cr.show_text("HAWK OCR 2026").unwrap();
        }
        surf.flush();
        let data = surf.data().unwrap();
        let mut rgba = vec![0u8; 420 * 120 * 4];
        for (dst, src) in rgba.chunks_exact_mut(4).zip(data.chunks_exact(4)) {
            dst[0] = src[2];
            dst[1] = src[1];
            dst[2] = src[0];
            dst[3] = 255;
        }
        drop(data);
        let png = capture::encode_rgba_png(420, 120, &rgba).unwrap();
        let path = std::env::temp_dir().join(format!("hawk-ocr-test-{}.png", std::process::id()));
        std::fs::write(&path, &png).unwrap();
        let out = ocr_file(&path).expect("ocr_file result");
        let _ = std::fs::remove_file(&path);
        assert!(
            out.to_uppercase().contains("HAWK") && out.contains("2026"),
            "unexpected OCR output: {out:?}"
        );
    }
}
