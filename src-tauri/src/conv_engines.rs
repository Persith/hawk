//! Conversão de arquivos: the offline engines, downloaded on demand from Ajustes > Sistema (and removed there).
//! Each one goes to its own folder in %LOCALAPPDATA%\Hawk-Conversor\engines\<id> (big binaries: not in the
//! roaming profile). Where an engine is published on GitHub, its latest release is found through the GitHub
//! API (a fixed URL is the fallback); LibreOffice and SQLite come from their own sites. Packages are .zip, .7z
//! and .tar.gz (Windows' own tar.exe opens all three), a plain .exe, an .msi (unpacked with msiexec /a, no
//! installation) or a data file. After unpacking, each program is looked for by name, so a package's inner
//! folders do not matter; where each one landed is kept in found.json.
//! The OCR engine is Windows' own (Coletor de texto, ocr.rs): nothing to download.
//! Events: "conv-engine" { id, state: idle|running|ready|error, pct, msg }

use crate::core::{self, emit};
use serde_json::{json, Map, Value};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

const NO_WINDOW: u32 = 0x0800_0000;

/// where a part of a package comes from
enum Src {
    /// the latest GitHub release: the first asset whose name has all these pieces; the fixed URL if the API fails
    Github(&'static str, &'static [&'static str], &'static str),
    /// fixed URLs, tried in order
    Urls(&'static [&'static str]),
    /// LibreOffice's newest stable MSI (download.documentfoundation.org), else the fixed one
    LibreOffice(&'static str),
    /// SQLite's command-line tools (sqlite.org/download.html), else the fixed one
    Sqlite(&'static str),
}
struct Part { src: Src, save_as: &'static str }

pub struct Engine {
    pub id: &'static str,
    pub name: &'static str,
    pub what: &'static str,
    pub mb: u32,
    parts: &'static [Part],
    /// the programs (and files) the conversions use: all must be found after unpacking
    files: &'static [&'static str],
}

pub const ENGINES: &[Engine] = &[
    Engine { id: "ffmpeg", name: "FFmpeg", what: "Vídeo e áudio (e GIF, frames e legendas)", mb: 110,
        parts: &[Part { src: Src::Urls(&[
            "https://github.com/GyanD/codexffmpeg/releases/download/9.0.2/ffmpeg-9.0.2-essentials_build.zip",
            "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip",
        ]), save_as: "ffmpeg.zip" }],
        files: &["ffmpeg.exe", "ffprobe.exe"] },
    Engine { id: "magick", name: "ImageMagick e VTracer", what: "Imagens, fotos RAW, PSD, ícones e vetor (SVG)", mb: 15,
        parts: &[
            Part { src: Src::Github("ImageMagick/ImageMagick", &["portable-Q16-HDRI-x64", ".7z"],
                "https://github.com/ImageMagick/ImageMagick/releases/download/7.1.2-36/ImageMagick-7.1.2-36-portable-Q16-HDRI-x64.7z"), save_as: "magick.7z" },
            Part { src: Src::Github("visioncortex/vtracer", &["x86_64-pc-windows-msvc", ".zip"],
                "https://github.com/visioncortex/vtracer/releases/download/1.0.0-alpha.4/vtracer-x86_64-pc-windows-msvc.zip"), save_as: "vtracer.zip" },
        ],
        files: &["magick.exe", "vtracer.exe"] },
    Engine { id: "pandoc", name: "Pandoc e Poppler", what: "Documentos de texto e PDF (páginas em imagem, texto, SVG)", mb: 85,
        parts: &[
            Part { src: Src::Github("jgm/pandoc", &["windows-x86_64", ".zip"],
                "https://github.com/jgm/pandoc/releases/download/3.14/pandoc-3.14-windows-x86_64.zip"), save_as: "pandoc.zip" },
            Part { src: Src::Github("oschwartz10612/poppler-windows", &["Release-", ".zip"],
                "https://github.com/oschwartz10612/poppler-windows/releases/download/v26.09.0-0/Release-26.09.0-0.zip"), save_as: "poppler.zip" },
        ],
        files: &["pandoc.exe", "pdftoppm.exe", "pdftotext.exe", "pdftocairo.exe", "pdftohtml.exe", "pdfinfo.exe"] },
    Engine { id: "ocr", name: "Reconhecimento de texto (OCR)", what: "Texto de imagens e PDFs escaneados: o do próprio Windows", mb: 0,
        parts: &[], files: &[] },
    Engine { id: "office", name: "LibreOffice", what: "Word, Excel e PowerPoint (e para PDF com fidelidade)", mb: 350,
        parts: &[Part { src: Src::LibreOffice("https://download.documentfoundation.org/libreoffice/stable/26.8.3/win/x86_64/LibreOffice_26.8.3_Win_x86-64.msi"),
            save_as: "libreoffice.msi" }],
        files: &["soffice.com"] },
    Engine { id: "data", name: "DuckDB, yq e SQLite", what: "Planilhas e dados: CSV, JSON, YAML, XML, TOML, Parquet, SQLite e SQL", mb: 40,
        parts: &[
            Part { src: Src::Github("duckdb/duckdb", &["duckdb-cli-windows-amd64", ".tar.gz"],
                "https://github.com/duckdb/duckdb/releases/download/v2.0.0/duckdb-cli-windows-amd64.tar.gz"), save_as: "duckdb.tar.gz" },
            Part { src: Src::Github("mikefarah/yq", &["yq_windows_amd64.exe"],
                "https://github.com/mikefarah/yq/releases/download/v4.54.3/yq_windows_amd64.exe"), save_as: "yq.exe" },
            Part { src: Src::Sqlite("https://www.sqlite.org/2026/sqlite-tools-win-x64-3540100.zip"), save_as: "sqlite.zip" },
        ],
        files: &["duckdb.exe", "yq.exe", "sqlite3.exe"] },
    Engine { id: "assimp", name: "Assimp", what: "Modelos 3D: OBJ, STL, GLTF, GLB, FBX, DAE, PLY e 3DS", mb: 17,
        parts: &[Part { src: Src::Github("assimp/assimp", &["windows-x64", ".zip"],
            "https://github.com/assimp/assimp/releases/download/v6.0.6/windows-x64-v6.0.6.zip"), save_as: "assimp.zip" }],
        files: &["assimp.exe"] },
    Engine { id: "freecad", name: "FreeCAD", what: "CAD de engenharia: STEP, IGES e BREP (e para STL / OBJ)", mb: 400,
        parts: &[Part { src: Src::Github("FreeCAD/FreeCAD", &["Windows-x86_64", ".7z"],
            "https://github.com/FreeCAD/FreeCAD/releases/download/1.1.4/FreeCAD_1.1.4-Windows-x86_64-py311.7z"), save_as: "freecad.7z" }],
        files: &["freecadcmd.exe"] },
    Engine { id: "midi", name: "FluidSynth", what: "MIDI para áudio, com o banco de sons livre GeneralUser GS", mb: 35,
        parts: &[
            Part { src: Src::Github("FluidSynth/fluidsynth", &["win10-x64", ".zip"],
                "https://github.com/FluidSynth/fluidsynth/releases/download/v2.6.2/fluidsynth-v2.6.2-win10-x64-cpp11.zip"), save_as: "fluidsynth.zip" },
            Part { src: Src::Urls(&["https://github.com/mrbumpy409/GeneralUser-GS/raw/main/GeneralUser-GS.sf2"]), save_as: "GeneralUser-GS.sf2" },
        ],
        files: &["fluidsynth.exe", "GeneralUser-GS.sf2"] },
];

pub fn engine(id: &str) -> Option<&'static Engine> { ENGINES.iter().find(|e| e.id == id) }

pub fn root() -> PathBuf {
    std::env::var("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default().join("Hawk-Conversor").join("engines")
}
fn dir(id: &str) -> PathBuf { root().join(id) }

/// where an engine's file is (found.json, written after unpacking); FFmpeg may also be the MarkItDown one
pub fn file(id: &str, name: &str) -> Option<PathBuf> {
    if id == "ffmpeg" {
        let md = std::env::var("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default().join("Hawk-MarkItDown").join("ffmpeg").join(name);
        if md.is_file() && !dir(id).join("found.json").exists() { return Some(md); }
    }
    let text = std::fs::read_to_string(dir(id).join("found.json")).ok()?;
    let found: Map<String, Value> = serde_json::from_str(&text).ok()?;
    let p = PathBuf::from(found.get(&name.to_lowercase())?.as_str()?);
    p.is_file().then_some(p)
}
pub fn ready(id: &str) -> bool {
    if id == "ocr" { return true; }
    engine(id).map_or(false, |e| e.files.iter().all(|f| file(id, f).is_some()))
}

static RUNNING: Mutex<Option<&'static str>> = Mutex::new(None);
static CANCEL: AtomicBool = AtomicBool::new(false);

fn send(id: &str, state: &str, pct: u32, msg: &str) {
    emit("conv-engine", json!({ "id": id, "state": state, "pct": pct, "msg": msg }));
}

/// for Ajustes: every engine, installed or not, and the one downloading
pub fn list() -> Value {
    let running = *RUNNING.lock().unwrap();
    json!(ENGINES.iter().map(|e| json!({
        "id": e.id, "name": e.name, "what": e.what, "mb": e.mb, "builtin": e.id == "ocr",
        "ready": ready(e.id), "running": running == Some(e.id),
        // the MarkItDown's FFmpeg counts: "Remover" would not free anything here
        "shared": e.id == "ffmpeg" && ready("ffmpeg") && !dir("ffmpeg").join("found.json").exists(),
    })).collect::<Vec<_>>())
}

fn run(cmd: &mut Command) -> Result<std::process::Output, String> {
    cmd.creation_flags(NO_WINDOW).output().map_err(|e| e.to_string())
}

/// the GitHub API's latest release: the URL of the first asset with all the pieces in its name
fn github_asset(repo: &str, pieces: &[&str]) -> Option<String> {
    let out = run(Command::new("curl.exe").args(["-sL", "--fail", "-H", "Accept: application/vnd.github+json", "-H", "User-Agent: Hawk"])
        .arg(format!("https://api.github.com/repos/{repo}/releases/latest"))).ok()?;
    let v: Value = serde_json::from_slice(&out.stdout).ok()?;
    v.get("assets")?.as_array()?.iter().find_map(|a| {
        let name = a.get("name")?.as_str()?;
        pieces.iter().all(|p| name.contains(p)).then(|| a.get("browser_download_url")?.as_str().map(String::from)).flatten()
    })
}
/// the page's newest version folder that has the x86-64 MSI
fn libreoffice_msi() -> Option<String> {
    let base = "https://download.documentfoundation.org/libreoffice/stable/";
    let out = run(Command::new("curl.exe").args(["-sL", "--fail", base])).ok()?;
    let page = String::from_utf8_lossy(&out.stdout);
    let mut versions: Vec<Vec<u32>> = page.split("href=\"").skip(1)
        .filter_map(|s| s.split('/').next())
        .filter(|v| !v.is_empty() && v.chars().all(|c| c.is_ascii_digit() || c == '.'))
        .map(|v| v.split('.').filter_map(|n| n.parse().ok()).collect()).collect();
    versions.sort();
    let v = versions.last()?.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(".");
    Some(format!("{base}{v}/win/x86_64/LibreOffice_{v}_Win_x86-64.msi"))
}
fn sqlite_zip() -> Option<String> {
    let out = run(Command::new("curl.exe").args(["-sL", "--fail", "https://www.sqlite.org/download.html"])).ok()?;
    let page = String::from_utf8_lossy(&out.stdout);
    let i = page.find("sqlite-tools-win-x64-")?;
    let start = page[..i].rfind(|c: char| c == '\'' || c == '"' || c == ',')? + 1;
    let end = i + page[i..].find(".zip")? + 4;
    Some(format!("https://www.sqlite.org/{}", &page[start..end]))
}
fn urls(src: &Src) -> Vec<String> {
    match src {
        Src::Github(repo, pieces, fixed) => {
            let mut v = github_asset(repo, pieces).into_iter().collect::<Vec<_>>();
            if !v.iter().any(|u| u == fixed) { v.push(fixed.to_string()); }
            v
        }
        Src::Urls(list) => list.iter().map(|s| s.to_string()).collect(),
        Src::LibreOffice(fixed) => libreoffice_msi().into_iter().chain(std::iter::once(fixed.to_string())).collect(),
        Src::Sqlite(fixed) => sqlite_zip().into_iter().chain(std::iter::once(fixed.to_string())).collect(),
    }
}

/// curl to a file, watching its size for the progress (and Cancelar); the next URL if one fails
fn download(id: &str, list: &[String], to: &Path, done_mb: u64, total_mb: u64) -> Result<(), String> {
    let mut last = String::from("sem endereço");
    for url in list {
        let mut child = Command::new("curl.exe").args(["-L", "--fail", "--silent", "--show-error", "-o"]).arg(to).arg(url)
            .stderr(Stdio::piped()).creation_flags(NO_WINDOW).spawn().map_err(|e| e.to_string())?;
        let ok = loop {
            if let Some(st) = child.try_wait().map_err(|e| e.to_string())? { break st.success(); }
            if CANCEL.load(Ordering::SeqCst) {
                let _ = child.kill();
                let _ = child.wait();
                let _ = std::fs::remove_file(to);
                return Err("cancelado".into());
            }
            let mb = done_mb + std::fs::metadata(to).map(|m| m.len() / 1_048_576).unwrap_or(0);
            let pct = if total_mb > 0 { (mb * 90 / total_mb).min(90) as u32 } else { 0 };
            send(id, "running", pct, &format!("Baixando: {mb} de ~{total_mb} MB"));
            std::thread::sleep(Duration::from_millis(400));
        };
        if ok { return Ok(()); }
        if let Some(mut e) = child.stderr.take() { use std::io::Read; last.clear(); let _ = e.read_to_string(&mut last); }
        let _ = std::fs::remove_file(to);
    }
    Err(format!("o download falhou ({})", last.trim()))
}

/// each part into the engine's folder: archives unpacked by tar.exe, the MSI by msiexec /a, the rest kept
fn unpack(file: &Path, into: &Path) -> Result<(), String> {
    let name = file.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    if name.ends_with(".zip") || name.ends_with(".7z") || name.ends_with(".tar.gz") {
        let tar = std::env::var("WINDIR").map(PathBuf::from).unwrap_or_default().join("System32").join("tar.exe");
        let out = run(Command::new(tar).arg("-xf").arg(file).arg("-C").arg(into))?;
        if !out.status.success() { return Err(format!("não deu para extrair ({})", String::from_utf8_lossy(&out.stderr).trim())); }
        let _ = std::fs::remove_file(file);
    } else if name.ends_with(".msi") {
        // an administrative image: the files only, nothing installed in Windows
        let out = run(Command::new("msiexec.exe").arg("/a").arg(file).arg("/qn").arg(format!("TARGETDIR={}", into.join("app").display())))?;
        if !out.status.success() { return Err(format!("o msiexec não extraiu o pacote (código {})", out.status.code().unwrap_or(-1))); }
        let _ = std::fs::remove_file(file);
    }
    Ok(())
}

/// every file under a folder, by lower-case name (the first found wins)
fn find_all(dir: &Path, want: &[&str], found: &mut Map<String, Value>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() { find_all(&p, want, found); continue; }
        let n = e.file_name().to_string_lossy().to_lowercase();
        if want.iter().any(|w| w.to_lowercase() == n) && !found.contains_key(&n) {
            found.insert(n, Value::String(p.to_string_lossy().to_string()));
        }
    }
}

/// "Baixar": downloads and unpacks every part, then finds the programs; one engine at a time
pub fn install(id: &str) {
    let Some(e) = engine(id) else { return };
    if e.id == "ocr" || ready(e.id) { send(e.id, "ready", 100, "Instalado"); return; }
    {
        let mut r = RUNNING.lock().unwrap();
        if r.is_some() { send(e.id, "error", 0, "Espere o outro download terminar."); return; }
        *r = Some(e.id);
    }
    CANCEL.store(false, Ordering::SeqCst);
    std::thread::spawn(move || {
        let res = (|| -> Result<(), String> {
            let d = dir(e.id);
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).map_err(|x| x.to_string())?;
            send(e.id, "running", 0, "Procurando a versão mais nova");
            let mut done_mb = 0;
            for part in e.parts {
                let list = urls(&part.src);
                let to = d.join(part.save_as);
                download(e.id, &list, &to, done_mb, e.mb as u64)?;
                done_mb += std::fs::metadata(&to).map(|m| m.len() / 1_048_576).unwrap_or(0);
                send(e.id, "running", 92, "Extraindo");
                unpack(&to, &d)?;
            }
            let mut found = Map::new();
            find_all(&d, e.files, &mut found);
            if let Some(miss) = e.files.iter().find(|f| !found.contains_key(&f.to_lowercase())) {
                return Err(format!("o pacote baixado não trouxe o {miss}"));
            }
            std::fs::write(d.join("found.json"), Value::Object(found).to_string()).map_err(|x| x.to_string())?;
            Ok(())
        })();
        *RUNNING.lock().unwrap() = None;
        match res {
            Ok(()) => send(e.id, "ready", 100, "Instalado"),
            Err(x) if x == "cancelado" => { let _ = std::fs::remove_dir_all(dir(e.id)); send(e.id, "idle", 0, ""); }
            Err(x) => {
                core::log_launch(&format!("conversor {}: {x}", e.id));
                let _ = std::fs::remove_dir_all(dir(e.id));
                send(e.id, "error", 0, &format!("Não deu para baixar: {x}. Confira a internet e tente de novo."));
            }
        }
    });
}
pub fn cancel() { CANCEL.store(true, Ordering::SeqCst); }
/// "Remover": the engine's folder goes away (the MarkItDown's FFmpeg is left alone)
pub fn remove(id: &str) -> bool {
    if id == "ocr" || *RUNNING.lock().unwrap() == Some(id) { return false; }
    let _ = std::fs::remove_dir_all(dir(id));
    send(id, if ready(id) { "ready" } else { "idle" }, 0, "");
    true
}
