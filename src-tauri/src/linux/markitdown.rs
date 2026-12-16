//! Conversor MarkItDown on Linux: `python3 -m venv` in `$XDG_DATA_HOME/hawk-markitdown/venv`,
//! `pip install` of the same packages, the same `hawk_md.py`, AI key encrypted via `crate::secure`,
//! native `rfd` file dialogs, and FileManager1 reveal.

use crate::core::{self, emit};
use crate::linux::capture;
use crate::conv_engines;
use crate::linux::env::{self, distro_family, distro_install_command, DistroFamily};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

pub const LABEL: &str = "markitdown";
const PACKAGES: &[&str] = &[
    "markitdown[pdf,docx,pptx,xlsx,xls,audio-transcription,youtube-transcription]",
    "pillow",
    "mutagen",
];
const SCRIPT: &str = include_str!("../hawk_md.py");

pub const EXTENSIONS: &[&str] = &[
    "pdf", "pptx", "docx", "xlsx", "xls", "jpg", "jpeg", "png", "wav", "mp3", "m4a", "html", "htm",
    "csv", "json", "xml", "zip",
];

static SETUP: Mutex<Value> = Mutex::new(Value::Null);
static SETUP_RUNNING: AtomicBool = AtomicBool::new(false);
static CONVERTING: AtomicBool = AtomicBool::new(false);
static PENDING: Mutex<Option<String>> = Mutex::new(None);

pub fn open_with(path: &str) {
    *PENDING.lock().unwrap() = Some(path.to_string());
    if core::app().get_webview_window(LABEL).is_some() {
        emit("md-file", take_pending());
    }
    std::thread::spawn(open);
}

pub fn take_pending() -> Value {
    json!(PENDING.lock().unwrap().take())
}

fn root() -> PathBuf {
    core::local_data_dir("hawk-markitdown")
}

fn python() -> PathBuf {
    root().join("venv").join("bin").join("python3")
}

pub fn ready() -> bool {
    python().exists() && root().join(".ready").exists()
}

pub fn setup_state() -> Value {
    let s = SETUP.lock().unwrap().clone();
    if !s.is_null() {
        return s;
    }
    json!({
        "state": if ready() { "ready" } else { "idle" },
        "pct": if ready() { 100 } else { 0 },
        "msg": "",
    })
}

fn set_setup_extra(state: &str, pct: u32, msg: &str, missing_venv: bool) {
    let distro = &env::get().distro;
    let pkgs = match distro_family(distro) {
        DistroFamily::Apt => &["python3-venv"][..],
        _ => &["python3"][..],
    };
    let v = json!({
        "state": state,
        "pct": pct,
        "msg": msg,
        "missingVenv": missing_venv,
        "distroCmd": if missing_venv { distro_install_command(distro, pkgs) } else { None },
        "distroPkgs": if missing_venv { json!(pkgs) } else { Value::Null },
    });
    *SETUP.lock().unwrap() = v.clone();
    emit("md-setup", v);
}

fn set_setup(state: &str, pct: u32, msg: &str) {
    set_setup_extra(state, pct, msg, false);
}

pub fn folder() -> Option<String> {
    core::settings()
        .lock()
        .unwrap()
        .get("mdFolder")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(String::from)
}

pub fn enabled() -> bool {
    crate::services::is_on("markitdown") && core::flag("markitdown") && folder().is_some()
}

fn run_cmd(cmd: &mut Command) -> Result<(), String> {
    let out = cmd.output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        Err(err.lines().last().unwrap_or("falhou").to_string())
    }
}

pub fn ensure_setup() {
    if ready() {
        set_setup("ready", 100, "Pronto");
        return;
    }
    if SETUP_RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        let mut missing_venv = false;
        let r = (|| -> Result<(), String> {
            let dir = root();
            let venv = dir.join("venv");
            let _ = std::fs::remove_dir_all(&venv);
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            set_setup("running", 8, "Criando ambiente Python (venv)");
            let out = Command::new("python3")
                .args(["-m", "venv"])
                .arg(&venv)
                .output()
                .map_err(|e| format!("python3 não encontrado: {e}"))?;
            if !out.status.success() {
                let err = String::from_utf8_lossy(&out.stderr).to_string();
                let low = err.to_ascii_lowercase();
                if low.contains("ensurepip") || low.contains("no module named venv") || low.contains("python3-venv") {
                    missing_venv = true;
                    return Err("Falta o pacote python3-venv neste sistema.".into());
                }
                return Err(err.lines().last().unwrap_or("falha ao criar venv").to_string());
            }

            set_setup("running", 20, "Baixando o MarkItDown e dependências");
            let mut child = Command::new(python())
                .args([
                    "-m",
                    "pip",
                    "install",
                    "--no-warn-script-location",
                    "--disable-pip-version-check",
                    "--progress-bar",
                    "off",
                ])
                .args(PACKAGES)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|e| e.to_string())?;

            let mut steps = 0u32;
            if let Some(out) = child.stdout.take() {
                for line in BufReader::new(out).lines().map_while(Result::ok) {
                    if line.starts_with("Collecting") || line.trim_start().starts_with("Downloading") {
                        steps += 1;
                    }
                    let pct = if line.starts_with("Installing collected packages") {
                        88
                    } else {
                        20 + (steps * 65 / 120).min(65)
                    };
                    let msg = if pct >= 88 {
                        "Instalando".to_string()
                    } else {
                        "Baixando o MarkItDown e o que ele usa".to_string()
                    };
                    set_setup("running", pct, &msg);
                }
            }
            let status = child.wait().map_err(|e| e.to_string())?;
            if !status.success() {
                let mut err = String::new();
                if let Some(mut e) = child.stderr.take() {
                    use std::io::Read;
                    let _ = e.read_to_string(&mut err);
                }
                return Err(err
                    .lines()
                    .filter(|l| !l.trim().is_empty())
                    .last()
                    .unwrap_or("o pip falhou")
                    .to_string());
            }

            std::fs::write(dir.join("hawk_md.py"), SCRIPT).map_err(|e| e.to_string())?;
            std::fs::write(dir.join(".ready"), "ok").map_err(|e| e.to_string())?;
            Ok(())
        })();
        SETUP_RUNNING.store(false, Ordering::SeqCst);
        match r {
            Ok(()) => set_setup("ready", 100, "Pronto"),
            Err(e) => {
                core::log_launch(&format!("markitdown setup: {e}"));
                set_setup_extra("error", 0, &e, missing_venv);
            }
        }
    });
}

pub fn install_venv_pkg() -> Value {
    let distro = &env::get().distro;
    let pkgs = match distro_family(distro) {
        DistroFamily::Apt => &["python3-venv"][..],
        _ => &["python3"][..],
    };
    match env::install_packages(pkgs) {
        Ok(()) => {
            ensure_setup();
            json!({ "ok": true })
        }
        Err(error) => json!({ "ok": false, "error": error }),
    }
}

pub fn open() {
    crate::linux::window::on_main(|| {
        let app = core::app();
        if let Some(w) = app.get_webview_window(LABEL) {
            let _ = w.show();
            crate::linux::window::take_focus(&w);
            return;
        }
        let built = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("markitdown/markitdown.html".into()))
            .title("Conversor MarkItDown")
            .inner_size(580.0, 760.0)
            .resizable(false)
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
            Err(e) => core::log_launch(&format!("markitdown window: {e}")),
        }
    });
}

pub fn close() {
    crate::linux::window::on_main(|| {
        if let Some(w) = core::app().get_webview_window(LABEL) {
            let _ = w.close();
        }
    });
}

pub fn pick_file() -> Value {
    let Some(path) = capture::pick_file(
        LABEL,
        "Escolha o arquivo para converter em .md",
        Some(("Arquivos suportados pelo MarkItDown", EXTENSIONS)),
    ) else {
        return Value::Null;
    };
    let p = path.to_string_lossy().to_string();
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if EXTENSIONS.contains(&ext.as_str()) {
        json!({ "path": p })
    } else {
        json!({ "unsupported": path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default() })
    }
}

pub fn choose_folder(create: bool) -> Value {
    let path = if create {
        let base = dirs::document_dir().unwrap_or_else(|| core::home().join("Documentos"));
        let dir = base.join("MDs do Hawk");
        if let Err(e) = std::fs::create_dir_all(&dir) {
            return json!({ "ok": false, "error": e.to_string() });
        }
        dir.to_string_lossy().to_string()
    } else {
        let Some(p) = capture::pick_folder("main", "Escolha a pasta onde os .md vão ser salvos") else {
            return json!({ "ok": false });
        };
        p.to_string_lossy().to_string()
    };
    core::settings()
        .lock()
        .unwrap()
        .insert("mdFolder".into(), Value::String(path.clone()));
    crate::settings::save();
    crate::shortcuts::register_all();
    json!({ "ok": true, "path": path })
}

fn valid_url(s: &str) -> bool {
    let s = s.trim().to_lowercase();
    (s.starts_with("https://") || s.starts_with("http://"))
        && (s.contains("youtube.com/") || s.contains("youtu.be/"))
}

pub fn convert(src: &str) -> Value {
    let src = src.trim().to_string();
    if !ready() {
        return json!({ "ok": false, "error": "O conversor ainda está sendo preparado. Veja em Ajustes > Sistema." });
    }
    let Some(out) = folder() else {
        return json!({ "ok": false, "error": "Escolha a pasta dos .md em Ajustes > Sistema." });
    };
    let is_url = valid_url(&src);
    if !is_url {
        let ext = Path::new(&src)
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if !Path::new(&src).is_file() {
            return json!({ "ok": false, "error": "Arquivo não encontrado." });
        }
        if !EXTENSIONS.contains(&ext.as_str()) {
            return json!({ "ok": false, "unsupported": true });
        }
    }
    if CONVERTING.swap(true, Ordering::SeqCst) {
        return json!({ "ok": false, "error": "Já tem uma conversão em andamento." });
    }
    std::thread::spawn(move || {
        emit("md-progress", json!({ "pct": 1, "msg": "Começando" }));
        let child = runner()
            .arg(&src)
            .arg(&out)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn();
        let mut done: Option<Value> = None;
        match child {
            Err(e) => done = Some(json!({ "ok": false, "error": e.to_string() })),
            Ok(mut c) => {
                if let Some(o) = c.stdout.take() {
                    for line in BufReader::new(o).lines().map_while(Result::ok) {
                        if let Some(rest) = line.strip_prefix("PROGRESS ") {
                            let (n, msg) = rest.split_once(' ').unwrap_or((rest, ""));
                            emit(
                                "md-progress",
                                json!({ "pct": n.parse::<u32>().unwrap_or(0).min(100), "msg": msg }),
                            );
                        } else if let Some(p) = line.strip_prefix("DONE ") {
                            done = Some(json!({ "ok": true, "path": p }));
                        } else if let Some(e) = line.strip_prefix("ERROR ") {
                            done = Some(json!({ "ok": false, "error": e }));
                        }
                    }
                }
                let _ = c.wait();
                if done.is_none() {
                    let mut err = String::new();
                    if let Some(mut e) = c.stderr.take() {
                        use std::io::Read;
                        let _ = e.read_to_string(&mut err);
                    }
                    done = Some(json!({
                        "ok": false,
                        "error": err.lines().filter(|l| !l.trim().is_empty()).last().unwrap_or("A conversão parou sem dizer por quê."),
                    }));
                }
            }
        }
        CONVERTING.store(false, Ordering::SeqCst);
        emit("md-done", done.unwrap());
    });
    json!({ "ok": true })
}

pub fn reveal(path: &str) {
    crate::core::reveal_path(path);
}

fn runner() -> Command {
    let _ = std::fs::write(root().join("hawk_md.py"), SCRIPT);
    let mut c = Command::new(python());
    c.arg("-X")
        .arg("utf8")
        .arg(root().join("hawk_md.py"))
        .env("PYTHONIOENCODING", "utf-8");
    if let Some((provider, key)) = ai_key() {
        c.env("HAWK_AI_PROVIDER", provider).env("HAWK_AI_KEY", key);
    }
    // Let pydub find local or system ffmpeg on PATH cleanly.
    let local_ff = root().join("ffmpeg");
    if local_ff.is_dir() {
        let cur_path = std::env::var("PATH").unwrap_or_default();
        c.env("PATH", format!("{}:{cur_path}", local_ff.display()));
    }
    c
}

const FFMPEG_URLS: &[&str] = &[
    "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-linux64-gpl.tar.xz",
    "https://johnvansickle.com/ffmpeg/releases/ffmpeg-release-amd64-static.tar.xz",
];
static FF_RUNNING: AtomicBool = AtomicBool::new(false);
static FF_CANCEL: AtomicBool = AtomicBool::new(false);

pub fn cancel_ffmpeg() {
    FF_CANCEL.store(true, Ordering::SeqCst);
}

pub fn remove_ffmpeg() -> bool {
    if FF_RUNNING.load(Ordering::SeqCst) {
        return false;
    }
    std::fs::remove_dir_all(root().join("ffmpeg")).is_ok() || !ffmpeg_ready()
}

pub fn fit(h: f64) {
    if !(200.0..=1400.0).contains(&h) {
        return;
    }
    crate::linux::window::on_main(move || {
        if let Some(w) = core::app().get_webview_window(LABEL) {
            let _ = w.set_size(tauri::LogicalSize::new(580.0, h.round()));
        }
    });
}

pub fn ffmpeg_ready() -> bool {
    let local = root().join("ffmpeg").join("ffmpeg").exists()
        && root().join("ffmpeg").join("ffprobe").exists();
    local
        || (env::find_in_path("ffmpeg").is_some() && env::find_in_path("ffprobe").is_some())
}

pub fn ffmpeg_state() -> Value {
    json!({
        "ready": ffmpeg_ready(),
        "running": FF_RUNNING.load(Ordering::SeqCst),
    })
}

fn ff_emit(state: &str, msg: &str) {
    emit("md-ffmpeg", json!({ "state": state, "msg": msg }));
}

fn find_bin_recursive(dir: &Path, name: &str) -> Option<PathBuf> {
    let rd = std::fs::read_dir(dir).ok()?;
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if let Some(hit) = find_bin_recursive(&p, name) {
                return Some(hit);
            }
        } else if e.file_name().to_string_lossy() == name {
            return Some(p);
        }
    }
    None
}

pub fn install_ffmpeg() {
    if ffmpeg_ready() {
        ff_emit("ready", "");
        return;
    }
    if !ready() {
        ff_emit("error", "Ligue o conversor em Ajustes > Sistema primeiro.");
        return;
    }
    if FF_RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    FF_CANCEL.store(false, Ordering::SeqCst);
    std::thread::spawn(|| {
        let r = (|| -> Result<(), String> {
            let dir = root().join("ffmpeg");
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let tar_path = root().join("ffmpeg.tar.xz");
            let urls: Vec<String> = FFMPEG_URLS.iter().map(|s| (*s).to_string()).collect();
            conv_engines::download_with_progress(
                &urls,
                &tar_path,
                |mb, total| {
                    let tot = total.unwrap_or(45);
                    ff_emit("running", &format!("Baixando o ffmpeg: {mb} de ~{tot} MB"));
                },
                &FF_CANCEL,
            )?;
            ff_emit("running", "Extraindo");
            let tmp_ex = root().join("ffmpeg-tmp");
            let _ = std::fs::remove_dir_all(&tmp_ex);
            std::fs::create_dir_all(&tmp_ex).map_err(|e| e.to_string())?;
            let out = Command::new("tar")
                .arg("-xf")
                .arg(&tar_path)
                .arg("-C")
                .arg(&tmp_ex)
                .output()
                .map_err(|e| e.to_string())?;
            let _ = std::fs::remove_file(&tar_path);
            if !out.status.success() {
                let _ = std::fs::remove_dir_all(&tmp_ex);
                return Err("falha ao extrair ffmpeg".into());
            }
            for bin in ["ffmpeg", "ffprobe"] {
                let Some(src) = find_bin_recursive(&tmp_ex, bin) else {
                    let _ = std::fs::remove_dir_all(&tmp_ex);
                    return Err(format!("{bin} não encontrado no pacote"));
                };
                let dst = dir.join(bin);
                std::fs::rename(&src, &dst)
                    .or_else(|_| std::fs::copy(&src, &dst).map(|_| ()))
                    .map_err(|e| e.to_string())?;
                let mut perms = std::fs::metadata(&dst).map_err(|e| e.to_string())?.permissions();
                perms.set_mode(0o755);
                let _ = std::fs::set_permissions(&dst, perms);
            }
            let _ = std::fs::remove_dir_all(&tmp_ex);
            Ok(())
        })();
        FF_RUNNING.store(false, Ordering::SeqCst);
        match r {
            Ok(()) => ff_emit("ready", "Instalado"),
            Err(e) if e == "cancelado" => ff_emit("idle", ""),
            Err(e) => {
                core::log_launch(&format!("ffmpeg: {e}"));
                ff_emit(
                    "error",
                    "Não deu para baixar o ffmpeg. Confira a internet ou instale via pacote.",
                );
            }
        }
    });
}

fn key_file() -> PathBuf {
    root().join("ia.key")
}

fn provider_of(key: &str) -> Option<&'static str> {
    if key.starts_with("sk-ant-") {
        Some("claude")
    } else if key.starts_with("AIza") || key.starts_with("AQ.") {
        Some("gemini")
    } else if key.starts_with("sk-") {
        Some("openai")
    } else {
        None
    }
}

fn ai_key() -> Option<(&'static str, String)> {
    let raw = std::fs::read_to_string(key_file()).ok()?;
    let bytes = crate::secure::unprotect(raw.trim()).ok()?;
    let key = String::from_utf8(bytes).ok()?;
    Some((provider_of(&key)?, key))
}

pub fn ai_state() -> Value {
    json!(ai_key().map(|(p, _)| p))
}

pub fn set_ai_key(key: &str) -> Value {
    let key = key.trim().to_string();
    if !ready() {
        return json!({ "ok": false, "error": "Ligue o conversor em Ajustes > Sistema primeiro." });
    }
    let Some(provider) = provider_of(&key) else {
        return json!({ "ok": false, "error": "Não reconheci essa chave. Use uma chave do Claude (sk-ant-…), do ChatGPT (sk-…) ou do Gemini (AIza… ou AQ.…)." });
    };
    let pkg = if provider == "claude" { "anthropic" } else { "openai" };
    let has = Command::new(python())
        .args(["-c", &format!("import {pkg}")])
        .status()
        .map_or(false, |s| s.success());
    if !has {
        if let Err(e) = run_cmd(Command::new(python()).args([
            "-m",
            "pip",
            "install",
            "--no-warn-script-location",
            "--disable-pip-version-check",
            "--progress-bar",
            "off",
            pkg,
        ])) {
            core::log_launch(&format!("markitdown pip {pkg}: {e}"));
            return json!({ "ok": false, "error": "Não deu para baixar o que a IA precisa. Confira a internet e tente de novo." });
        }
    }
    let out = runner()
        .arg("--check-key")
        .env("HAWK_AI_PROVIDER", provider)
        .env("HAWK_AI_KEY", &key)
        .output();
    let text = out
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default();
    if !text.lines().any(|l| l.trim() == "OK") {
        let err = text
            .lines()
            .find_map(|l| l.strip_prefix("ERROR "))
            .unwrap_or("A IA não aceitou a chave. Confira se ela está certa e ativa.");
        return json!({ "ok": false, "error": err });
    }
    let Ok(sealed) = crate::secure::protect(key.as_bytes()) else {
        return json!({ "ok": false, "error": "Não deu para guardar a chave." });
    };
    if let Err(e) = std::fs::write(key_file(), sealed) {
        return json!({ "ok": false, "error": e.to_string() });
    }
    json!({ "ok": true, "provider": provider })
}

pub fn clear_ai_key() {
    let _ = std::fs::remove_file(key_file());
}
