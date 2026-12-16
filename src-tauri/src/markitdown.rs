//! Conversor MarkItDown (the panel's O tab or its card): a file (PDF, Word, PowerPoint, Excel, images, audio, HTML, CSV / JSON /
//! XML, ZIP) or a YouTube link turned into a .md, with Microsoft's MarkItDown (github.com/microsoft/markitdown,
//! MIT). MarkItDown is Python: Hawk keeps its own private Python with it in %LOCALAPPDATA%\Hawk-MarkItDown,
//! downloaded once when the function is turned on in Ajustes (Sistema), so nothing has to be installed by hand:
//!   python.org's embeddable Python 3.12 -> pip -> markitdown with the offline formats -> hawk_md.py (ours)
//! The .md files go to the folder chosen in Ajustes ("mdFolder": Documentos\MDs do Hawk or any other).
//! Events: "md-setup" { state: idle | running | ready | error, pct, msg }, "md-progress" { pct, msg },
//! "md-done" { ok, path, error }.

use crate::core::{self, emit};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

pub const LABEL: &str = "markitdown";
const NO_WINDOW: u32 = 0x0800_0000;
const PY_URL: &str = "https://www.python.org/ftp/python/3.12.10/python-3.12.10-embed-amd64.zip";
const PIP_URL: &str = "https://bootstrap.pypa.io/get-pip.py";
/// MarkItDown with the formats that work offline (+ Pillow / mutagen for image and audio metadata, and the
/// online speech recognition that audio transcription uses when there is internet)
const PACKAGES: &[&str] = &["markitdown[pdf,docx,pptx,xlsx,xls,audio-transcription,youtube-transcription]", "pillow", "mutagen"];
const SCRIPT: &str = include_str!("hawk_md.py");

/// what the file dialog accepts (and what is checked after "Todos os arquivos")
pub const EXTENSIONS: &[&str] = &["pdf", "pptx", "docx", "xlsx", "xls", "jpg", "jpeg", "png", "wav", "mp3", "m4a",
    "html", "htm", "csv", "json", "xml", "zip"];

static SETUP: Mutex<Value> = Mutex::new(Value::Null);
static SETUP_RUNNING: AtomicBool = AtomicBool::new(false);
static CONVERTING: AtomicBool = AtomicBool::new(false);
/// a file handed over by the Conversão de arquivos ("Converter para MarkItDown"): the window converts it on opening
static PENDING: Mutex<Option<String>> = Mutex::new(None);

/// the Conversão de arquivos' second card: this window opens (or comes back) and converts the dropped file
pub fn open_with(path: &str) {
    *PENDING.lock().unwrap() = Some(path.to_string());
    if core::app().get_webview_window(LABEL).is_some() { emit("md-file", take_pending()); }
    std::thread::spawn(open);
}
/// the window asks once, as it loads (md-state)
pub fn take_pending() -> Value { json!(PENDING.lock().unwrap().take()) }

fn root() -> PathBuf {
    std::env::var("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default().join("Hawk-MarkItDown")
}
fn python() -> PathBuf { root().join("python.exe") }
pub fn ready() -> bool { python().exists() && root().join(".ready").exists() }

pub fn setup_state() -> Value {
    let s = SETUP.lock().unwrap().clone();
    if !s.is_null() { return s; }
    json!({ "state": if ready() { "ready" } else { "idle" }, "pct": if ready() { 100 } else { 0 }, "msg": "" })
}
fn set_setup(state: &str, pct: u32, msg: &str) {
    let v = json!({ "state": state, "pct": pct, "msg": msg });
    *SETUP.lock().unwrap() = v.clone();
    emit("md-setup", v);
}

pub fn folder() -> Option<String> {
    core::settings().lock().unwrap().get("mdFolder").and_then(Value::as_str).filter(|s| !s.is_empty()).map(String::from)
}
pub fn enabled() -> bool { crate::services::is_on("markitdown") && core::flag("markitdown") && folder().is_some() }

fn run(cmd: &mut Command) -> Result<(), String> {
    let out = cmd.creation_flags(NO_WINDOW).output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else {
        let err = String::from_utf8_lossy(&out.stderr);
        Err(err.lines().last().unwrap_or("falhou").to_string())
    }
}
fn download(url: &str, to: &Path) -> Result<(), String> {
    // curl ships with Windows 10 / 11
    run(Command::new("curl.exe").args(["-L", "--fail", "--silent", "--show-error", "-o"]).arg(to).arg(url))
}

/// downloads and prepares the private Python with MarkItDown (once); progress in "md-setup"
pub fn ensure_setup() {
    if ready() { set_setup("ready", 100, "Pronto"); return; }
    if SETUP_RUNNING.swap(true, Ordering::SeqCst) { return; }
    std::thread::spawn(|| {
        let r = (|| -> Result<(), String> {
            let dir = root();
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            set_setup("running", 3, "Baixando o Python (uma vez só)");
            let zip = dir.join("python.zip");
            download(PY_URL, &zip)?;
            set_setup("running", 12, "Preparando o Python");
            run(Command::new("tar.exe").arg("-xf").arg(&zip).arg("-C").arg(&dir))?;
            let _ = std::fs::remove_file(&zip);
            // the embeddable Python ignores site-packages until its ._pth file says so
            if let Some(pth) = std::fs::read_dir(&dir).map_err(|e| e.to_string())?.filter_map(|e| e.ok())
                .map(|e| e.path()).find(|p| p.extension().map_or(false, |x| x == "_pth")) {
                let text = std::fs::read_to_string(&pth).unwrap_or_default().replace("#import site", "import site");
                let text = if text.contains("Lib\\site-packages") { text } else { format!("Lib\\site-packages\n{text}") };
                std::fs::write(&pth, text).map_err(|e| e.to_string())?;
            }
            set_setup("running", 16, "Instalando o pip");
            let getpip = dir.join("get-pip.py");
            download(PIP_URL, &getpip)?;
            run(Command::new(python()).arg(&getpip).args(["--no-warn-script-location", "--disable-pip-version-check"]))?;
            let _ = std::fs::remove_file(&getpip);
            set_setup("running", 25, "Baixando o MarkItDown e o que ele usa");
            // pip, line by line: each package collected / downloaded moves the bar (about 60 of them)
            let mut child = Command::new(python())
                .args(["-m", "pip", "install", "--no-warn-script-location", "--disable-pip-version-check", "--progress-bar", "off"])
                .args(PACKAGES)
                .stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(NO_WINDOW).spawn().map_err(|e| e.to_string())?;
            let mut steps = 0u32;
            if let Some(out) = child.stdout.take() {
                for line in BufReader::new(out).lines().map_while(Result::ok) {
                    if line.starts_with("Collecting") || line.trim_start().starts_with("Downloading") { steps += 1; }
                    let pct = if line.starts_with("Installing collected packages") { 88 } else { 25 + (steps * 60 / 120).min(60) };
                    let msg = if pct >= 88 { "Instalando".to_string() } else { "Baixando o MarkItDown e o que ele usa".to_string() };
                    set_setup("running", pct, &msg);
                }
            }
            let status = child.wait().map_err(|e| e.to_string())?;
            if !status.success() {
                let mut err = String::new();
                if let Some(mut e) = child.stderr.take() { use std::io::Read; let _ = e.read_to_string(&mut err); }
                return Err(err.lines().filter(|l| !l.trim().is_empty()).last().unwrap_or("o pip falhou").to_string());
            }
            std::fs::write(dir.join("hawk_md.py"), SCRIPT).map_err(|e| e.to_string())?;
            std::fs::write(dir.join(".ready"), "ok").map_err(|e| e.to_string())?;
            Ok(())
        })();
        SETUP_RUNNING.store(false, Ordering::SeqCst);
        match r {
            Ok(()) => set_setup("ready", 100, "Pronto"),
            Err(e) => { core::log_launch(&format!("markitdown setup: {e}")); set_setup("error", 0, &format!("Não deu para preparar o conversor: {e}")); }
        }
    });
}

// ---------------------------------------------------------------- the window

pub fn open() {
    let app = core::app();
    if let Some(w) = app.get_webview_window(LABEL) { let _ = w.show(); crate::window::take_focus(&w); return; }
    let built = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("markitdown/markitdown.html".into()))
        .title("Conversor MarkItDown").inner_size(580.0, 760.0).resizable(false).center()
        .decorations(false).shadow(false).always_on_top(true).build();
    match built {
        Ok(w) => { crate::window::strip_frame(&w, true); crate::window::take_focus(&w); }
        Err(e) => core::log_launch(&format!("markitdown window: {e}")),
    }
}
pub fn close() {
    if let Some(w) = core::app().get_webview_window(LABEL) { let _ = w.close(); }
}
fn owner() -> windows::Win32::Foundation::HWND {
    core::app().get_webview_window(LABEL).and_then(|w| w.hwnd().ok())
        .map(|h| windows::Win32::Foundation::HWND(h.0 as _)).unwrap_or_default()
}

// ---------------------------------------------------------------- Windows dialogs

/// Explorer's open dialog: a file (supported types first; "Todos os arquivos" too) or a folder. None = cancelled
fn dialog(folder: bool, title: &str) -> Option<String> {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, SIGDN_FILESYSPATH};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let t = HSTRING::from(title);
        let _ = dlg.SetTitle(PCWSTR(t.as_ptr()));
        let opts = dlg.GetOptions().ok()?;
        let names = [HSTRING::from("Arquivos suportados pelo MarkItDown"), HSTRING::from("Todos os arquivos")];
        let spec_all = EXTENSIONS.iter().map(|e| format!("*.{e}")).collect::<Vec<_>>().join(";");
        let specs = [HSTRING::from(spec_all), HSTRING::from("*.*")];
        if folder {
            let _ = dlg.SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM);
        } else {
            let _ = dlg.SetOptions(opts | FOS_FORCEFILESYSTEM);
            let filters = [
                COMDLG_FILTERSPEC { pszName: PCWSTR(names[0].as_ptr()), pszSpec: PCWSTR(specs[0].as_ptr()) },
                COMDLG_FILTERSPEC { pszName: PCWSTR(names[1].as_ptr()), pszSpec: PCWSTR(specs[1].as_ptr()) },
            ];
            let _ = dlg.SetFileTypes(&filters);
            let _ = dlg.SetFileTypeIndex(1);
        }
        dlg.Show(owner()).ok()?;
        let item = dlg.GetResult().ok()?;
        let p = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

/// the file to convert: { path } / { unsupported: name } (the window shows its popup, then asks again) / null
pub fn pick_file() -> Value {
    let Some(p) = dialog(false, "Escolha o arquivo para converter em .md") else { return Value::Null };
    let ext = Path::new(&p).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if EXTENSIONS.contains(&ext.as_str()) { json!({ "path": p }) }
    else { json!({ "unsupported": Path::new(&p).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default() }) }
}

/// Ajustes: "Selecionar pasta" (any folder) or "Criar pasta do Hawk" (Documentos\MDs do Hawk)
pub fn choose_folder(create: bool) -> Value {
    let path = if create {
        let docs = unsafe {
            use windows::Win32::UI::Shell::{SHGetKnownFolderPath, FOLDERID_Documents, KNOWN_FOLDER_FLAG};
            SHGetKnownFolderPath(&FOLDERID_Documents, KNOWN_FOLDER_FLAG(0), None).ok().and_then(|p| {
                let s = p.to_string().ok();
                windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
                s
            })
        };
        let Some(docs) = docs else { return json!({ "ok": false, "error": "Não achei a pasta Documentos." }) };
        let dir = Path::new(&docs).join("MDs do Hawk");
        if let Err(e) = std::fs::create_dir_all(&dir) { return json!({ "ok": false, "error": e.to_string() }); }
        dir.to_string_lossy().to_string()
    } else {
        let Some(p) = dialog(true, "Escolha a pasta onde os .md vão ser salvos") else { return json!({ "ok": false }) };
        p
    };
    core::settings().lock().unwrap().insert("mdFolder".into(), Value::String(path.clone()));
    crate::settings::save();
    crate::shortcuts::register_all();
    json!({ "ok": true, "path": path })
}

// ---------------------------------------------------------------- converting

fn valid_url(s: &str) -> bool {
    let s = s.trim().to_lowercase();
    (s.starts_with("https://") || s.starts_with("http://")) && (s.contains("youtube.com/") || s.contains("youtu.be/"))
}

/// starts converting a file path or a YouTube link; progress in "md-progress", the end in "md-done"
pub fn convert(src: &str) -> Value {
    let src = src.trim().to_string();
    if !ready() { return json!({ "ok": false, "error": "O conversor ainda está sendo preparado. Veja em Ajustes > Sistema." }); }
    let Some(out) = folder() else { return json!({ "ok": false, "error": "Escolha a pasta dos .md em Ajustes > Sistema." }) };
    let is_url = valid_url(&src);
    if !is_url {
        let ext = Path::new(&src).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if !Path::new(&src).is_file() { return json!({ "ok": false, "error": "Arquivo não encontrado." }); }
        if !EXTENSIONS.contains(&ext.as_str()) { return json!({ "ok": false, "unsupported": true }); }
    }
    if CONVERTING.swap(true, Ordering::SeqCst) { return json!({ "ok": false, "error": "Já tem uma conversão em andamento." }); }
    std::thread::spawn(move || {
        emit("md-progress", json!({ "pct": 1, "msg": "Começando" }));
        // runner() rewrites this Hawk's hawk_md.py, so an update reaches a converter installed by an older version
        let child = runner().arg(&src).arg(&out).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
        let mut done: Option<Value> = None;
        match child {
            Err(e) => done = Some(json!({ "ok": false, "error": e.to_string() })),
            Ok(mut c) => {
                if let Some(o) = c.stdout.take() {
                    for line in BufReader::new(o).lines().map_while(Result::ok) {
                        if let Some(rest) = line.strip_prefix("PROGRESS ") {
                            let (n, msg) = rest.split_once(' ').unwrap_or((rest, ""));
                            emit("md-progress", json!({ "pct": n.parse::<u32>().unwrap_or(0).min(100), "msg": msg }));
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
                    if let Some(mut e) = c.stderr.take() { use std::io::Read; let _ = e.read_to_string(&mut err); }
                    done = Some(json!({ "ok": false, "error": err.lines().filter(|l| !l.trim().is_empty()).last().unwrap_or("A conversão parou sem dizer por quê.") }));
                }
            }
        }
        CONVERTING.store(false, Ordering::SeqCst);
        emit("md-done", done.unwrap());
    });
    json!({ "ok": true })
}

/// "Abrir pasta": Explorer on the folder, with the new file selected
pub fn reveal(path: &str) {
    // raw: .arg() would quote the whole "/select,C:\a b\x.md", which explorer does not parse (it opens Documents)
    let path = path.replace('/', "\\");
    let _ = Command::new("explorer.exe").raw_arg(format!("/select,\"{path}\"")).spawn();
}

/// the runner, with ffmpeg on its PATH and the AI key (if any) in its environment
fn runner() -> Command {
    let _ = std::fs::write(root().join("hawk_md.py"), SCRIPT);
    let mut c = Command::new(python());
    c.arg("-X").arg("utf8").arg(root().join("hawk_md.py")).env("PYTHONIOENCODING", "utf-8").creation_flags(NO_WINDOW);
    if let Some((provider, key)) = ai_key() { c.env("HAWK_AI_PROVIDER", provider).env("HAWK_AI_KEY", key); }
    c
}

// ---------------------------------------------------------------- ffmpeg (MP3 / M4A transcription)

/// gyan.dev's essentials build: its GitHub copy first (fast), gyan.dev itself if that fails (very slow at times)
const FFMPEG_URLS: &[&str] = &[
    "https://github.com/GyanD/codexffmpeg/releases/download/9.0.2/ffmpeg-9.0.2-essentials_build.zip",
    "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip",
];
static FF_RUNNING: AtomicBool = AtomicBool::new(false);
static FF_CANCEL: AtomicBool = AtomicBool::new(false);
const CANCELLED: &str = "cancelado";

/// "Cancelar" while it downloads: curl is stopped and the partial file deleted
pub fn cancel_ffmpeg() { FF_CANCEL.store(true, Ordering::SeqCst); }
/// "Desinstalar": the ffmpeg folder goes away (MP3 / M4A go back to metadata only)
pub fn remove_ffmpeg() -> bool {
    if FF_RUNNING.load(Ordering::SeqCst) { return false; }
    std::fs::remove_dir_all(root().join("ffmpeg")).is_ok() || !ffmpeg_ready()
}

/// the window's height follows its content (the page measures it), within the screen
pub fn fit(h: f64) {
    if !(200.0..=1400.0).contains(&h) { return; }
    if let Some(w) = core::app().get_webview_window(LABEL) {
        let _ = w.set_size(tauri::LogicalSize::new(580.0, h.round()));
    }
}

pub fn ffmpeg_ready() -> bool { root().join("ffmpeg").join("ffmpeg.exe").exists() && root().join("ffmpeg").join("ffprobe.exe").exists() }
pub fn ffmpeg_state() -> Value {
    json!({ "ready": ffmpeg_ready(), "running": FF_RUNNING.load(Ordering::SeqCst) })
}
fn ff_emit(state: &str, msg: &str) { emit("md-ffmpeg", json!({ "state": state, "msg": msg })); }

/// downloads ffmpeg + ffprobe (gyan.dev essentials build, ~110 MB zip) into Hawk-MarkItDown\ffmpeg; "md-ffmpeg" events
pub fn install_ffmpeg() {
    if ffmpeg_ready() { ff_emit("ready", ""); return; }
    if !ready() { ff_emit("error", "Ligue o conversor em Ajustes > Sistema primeiro."); return; }
    if FF_RUNNING.swap(true, Ordering::SeqCst) { return; }
    FF_CANCEL.store(false, Ordering::SeqCst);
    std::thread::spawn(|| {
        let r = (|| -> Result<(), String> {
            let dir = root().join("ffmpeg");
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let zip = root().join("ffmpeg.zip");
            let mut last_err = String::new();
            for url in FFMPEG_URLS {
                let mut child = Command::new("curl.exe").args(["-L", "--fail", "--silent", "--show-error", "-o"]).arg(&zip).arg(url)
                    .stderr(Stdio::piped()).creation_flags(NO_WINDOW).spawn().map_err(|e| e.to_string())?;
                let ok = loop {
                    if let Some(st) = child.try_wait().map_err(|e| e.to_string())? { break st.success(); }
                    if FF_CANCEL.load(Ordering::SeqCst) {
                        let _ = child.kill();
                        let _ = child.wait();
                        let _ = std::fs::remove_file(&zip);
                        return Err(CANCELLED.into());
                    }
                    let mb = std::fs::metadata(&zip).map(|m| m.len() / 1_048_576).unwrap_or(0);
                    ff_emit("running", &format!("Baixando o ffmpeg: {mb} de ~110 MB"));
                    std::thread::sleep(std::time::Duration::from_millis(500));
                };
                if ok { last_err.clear(); break; }
                if let Some(mut e) = child.stderr.take() { use std::io::Read; last_err.clear(); let _ = e.read_to_string(&mut last_err); }
                let _ = std::fs::remove_file(&zip);
            }
            if !last_err.is_empty() || !zip.exists() { return Err(format!("o download falhou ({})", last_err.trim())); }
            ff_emit("running", "Extraindo");
            run(Command::new("tar.exe").arg("-xf").arg(&zip).arg("-C").arg(&dir).args(["--strip-components", "2", "*/bin/ffmpeg.exe", "*/bin/ffprobe.exe"]))?;
            let _ = std::fs::remove_file(&zip);
            if !ffmpeg_ready() { return Err("o ffmpeg não veio no pacote baixado".into()); }
            Ok(())
        })();
        FF_RUNNING.store(false, Ordering::SeqCst);
        match r {
            Ok(()) => ff_emit("ready", "Instalado"),
            Err(e) if e == CANCELLED => ff_emit("idle", ""),
            Err(e) => { core::log_launch(&format!("ffmpeg: {e}")); ff_emit("error", "Não deu para baixar o ffmpeg. Confira a internet e tente de novo."); }
        }
    });
}

// ---------------------------------------------------------------- the user's AI key (image descriptions)

/// the key is kept encrypted with Windows (DPAPI: only this Windows user on this PC opens it), never in the settings
fn key_file() -> PathBuf { root().join("ia.key") }

fn dpapi(data: &[u8], protect: bool) -> Option<Vec<u8>> {
    use windows::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB};
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        let ok = if protect { CryptProtectData(&input, windows::core::w!("Hawk"), None, None, None, 0, &mut out) }
                 else { CryptUnprotectData(&input, None, None, None, None, 0, &mut out) };
        ok.ok()?;
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = windows::Win32::Foundation::LocalFree(windows::Win32::Foundation::HLOCAL(out.pbData as _));
        Some(v)
    }
}

/// which AI a key belongs to, by its prefix
fn provider_of(key: &str) -> Option<&'static str> {
    if key.starts_with("sk-ant-") { Some("claude") }
    else if key.starts_with("AIza") || key.starts_with("AQ.") { Some("gemini") } // AQ.: the newer Google AI Studio keys
    else if key.starts_with("sk-") { Some("openai") }
    else { None }
}
fn ai_key() -> Option<(&'static str, String)> {
    let raw = std::fs::read(key_file()).ok()?;
    let key = String::from_utf8(dpapi(&raw, false)?).ok()?;
    Some((provider_of(&key)?, key))
}
pub fn ai_state() -> Value { json!(ai_key().map(|(p, _)| p)) }

/// checks the key with its AI (installing the AI's Python library first, once) and saves it; blocks: run on a thread
pub fn set_ai_key(key: &str) -> Value {
    let key = key.trim().to_string();
    if !ready() { return json!({ "ok": false, "error": "Ligue o conversor em Ajustes > Sistema primeiro." }); }
    let Some(provider) = provider_of(&key) else {
        return json!({ "ok": false, "error": "Não reconheci essa chave. Use uma chave do Claude (sk-ant-…), do ChatGPT (sk-…) ou do Gemini (AIza… ou AQ.…)." });
    };
    let pkg = if provider == "claude" { "anthropic" } else { "openai" };
    let has = Command::new(python()).args(["-c", &format!("import {pkg}")]).creation_flags(NO_WINDOW).status().map_or(false, |s| s.success());
    if !has {
        if let Err(e) = run(Command::new(python()).args(["-m", "pip", "install", "--no-warn-script-location", "--disable-pip-version-check", "--progress-bar", "off", pkg])) {
            core::log_launch(&format!("markitdown pip {pkg}: {e}"));
            return json!({ "ok": false, "error": "Não deu para baixar o que a IA precisa. Confira a internet e tente de novo." });
        }
    }
    let out = runner().arg("--check-key").env("HAWK_AI_PROVIDER", provider).env("HAWK_AI_KEY", &key).output();
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    if !text.lines().any(|l| l.trim() == "OK") {
        let err = text.lines().find_map(|l| l.strip_prefix("ERROR ")).unwrap_or("A IA não aceitou a chave. Confira se ela está certa e ativa.");
        return json!({ "ok": false, "error": err });
    }
    let Some(sealed) = dpapi(key.as_bytes(), true) else { return json!({ "ok": false, "error": "Não deu para guardar a chave." }) };
    if let Err(e) = std::fs::write(key_file(), sealed) { return json!({ "ok": false, "error": e.to_string() }); }
    json!({ "ok": true, "provider": provider })
}
pub fn clear_ai_key() { let _ = std::fs::remove_file(key_file()); }
