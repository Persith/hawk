//! Linux conversion engines resolution, portable installation (`~/.local/share/hawk-conversao/<id>`),
//! and distro package installation (`pkexec` apt/dnf/pacman).
//! Resolution order per binary: 1) system `PATH`, 2) portable folder in `$XDG_DATA_HOME/hawk-conversao/<id>`
//! (or MarkItDown's shared `ffmpeg`), 3) absent (`install` downloads portable Linux tarballs or runs `pkexec`).

use crate::core::{self, emit};
use crate::linux::env::{self, distro_family, distro_install_command, DistroFamily};
use serde_json::{json, Map, Value};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

enum PartKind {
    Archive(&'static str),
    Executable(&'static str),
    DataFile(&'static str),
}

enum Src {
    Github(&'static str, &'static [&'static str], &'static str),
    Urls(&'static [&'static str]),
}

struct Part {
    src: Src,
    kind: PartKind,
}

pub struct Engine {
    pub id: &'static str,
    pub name: &'static str,
    pub what: &'static str,
    pub mb: u32,
    parts: &'static [Part],
    files: &'static [&'static str],
    portable_supported: bool,
}

pub const ENGINES: &[Engine] = &[
    Engine {
        id: "ffmpeg",
        name: "FFmpeg",
        what: "Vídeo e áudio (e GIF, frames e legendas)",
        mb: 45,
        parts: &[Part {
            src: Src::Github(
                "BtbN/FFmpeg-Builds",
                &["linux64-gpl.tar.xz"],
                "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-linux64-gpl.tar.xz",
            ),
            kind: PartKind::Archive("ffmpeg.tar.xz"),
        }],
        files: &["ffmpeg", "ffprobe"],
        portable_supported: true,
    },
    Engine {
        id: "magick",
        name: "ImageMagick e VTracer",
        what: "Imagens, fotos RAW, PSD, ícones e vetor (SVG)",
        mb: 35,
        parts: &[
            Part {
                src: Src::Github(
                    "ImageMagick/ImageMagick",
                    &["gcc-x86_64.AppImage"],
                    "https://imagemagick.org/archive/binaries/magick",
                ),
                kind: PartKind::Executable("magick"),
            },
            Part {
                src: Src::Github(
                    "visioncortex/vtracer",
                    &["x86_64-unknown-linux-musl", ".tar.gz"],
                    "https://github.com/visioncortex/vtracer/releases/download/1.0.0-alpha.4/vtracer-x86_64-unknown-linux-musl.tar.gz",
                ),
                kind: PartKind::Archive("vtracer.tar.gz"),
            },
        ],
        files: &["magick", "vtracer"],
        portable_supported: true,
    },
    Engine {
        id: "pandoc",
        name: "Pandoc e Poppler",
        what: "Documentos de texto e PDF (páginas em imagem, texto, SVG)",
        mb: 35,
        parts: &[Part {
            src: Src::Github(
                "jgm/pandoc",
                &["linux-amd64.tar.gz"],
                "https://github.com/jgm/pandoc/releases/download/3.6/pandoc-3.6-linux-amd64.tar.gz",
            ),
            kind: PartKind::Archive("pandoc.tar.gz"),
        }],
        files: &["pandoc", "pdftoppm", "pdftotext", "pdftocairo", "pdftohtml", "pdfinfo"],
        portable_supported: false,
    },
    Engine {
        id: "ocr",
        name: "Reconhecimento de texto (OCR)",
        what: "Texto de imagens e PDFs escaneados (Tesseract por+eng)",
        mb: 0,
        parts: &[],
        files: &["tesseract"],
        portable_supported: false,
    },
    Engine {
        id: "office",
        name: "LibreOffice",
        what: "Word, Excel e PowerPoint (e para PDF com fidelidade)",
        mb: 0,
        parts: &[],
        files: &["soffice"],
        portable_supported: false,
    },
    Engine {
        id: "data",
        name: "DuckDB, yq e SQLite",
        what: "Planilhas e dados: CSV, JSON, YAML, XML, TOML, Parquet, SQLite e SQL",
        mb: 25,
        parts: &[
            Part {
                src: Src::Github(
                    "duckdb/duckdb",
                    &["duckdb_cli-linux-amd64.zip"],
                    "https://github.com/duckdb/duckdb/releases/download/v1.1.3/duckdb_cli-linux-amd64.zip",
                ),
                kind: PartKind::Archive("duckdb.zip"),
            },
            Part {
                src: Src::Github(
                    "mikefarah/yq",
                    &["yq_linux_amd64"],
                    "https://github.com/mikefarah/yq/releases/download/v4.44.6/yq_linux_amd64",
                ),
                kind: PartKind::Executable("yq"),
            },
        ],
        files: &["duckdb", "yq", "sqlite3"],
        portable_supported: false,
    },
    Engine {
        id: "assimp",
        name: "Assimp",
        what: "Modelos 3D: OBJ, STL, GLTF, GLB, FBX, DAE, PLY e 3DS",
        mb: 0,
        parts: &[],
        files: &["assimp"],
        portable_supported: false,
    },
    Engine {
        id: "freecad",
        name: "FreeCAD",
        what: "CAD de engenharia: STEP, IGES e BREP (e para STL / OBJ)",
        mb: 0,
        parts: &[],
        files: &["freecadcmd"],
        portable_supported: false,
    },
    Engine {
        id: "midi",
        name: "FluidSynth",
        what: "MIDI para áudio, com o banco de sons livre GeneralUser GS",
        mb: 0,
        parts: &[Part {
            src: Src::Urls(&["https://github.com/mrbumpy409/GeneralUser-GS/raw/main/GeneralUser-GS.sf2"]),
            kind: PartKind::DataFile("GeneralUser-GS.sf2"),
        }],
        files: &["fluidsynth", "GeneralUser-GS.sf2"],
        portable_supported: false,
    },
];

pub fn engine(id: &str) -> Option<&'static Engine> {
    ENGINES.iter().find(|e| e.id == id)
}

pub fn root() -> PathBuf {
    core::local_data_dir("hawk-conversao")
}

fn dir(id: &str) -> PathBuf {
    root().join(id)
}

/// Normalizes Windows executable names from `conv_core` (`ffmpeg.exe`, `soffice.com`, etc.) to Linux names.
pub fn normalize_bin_name(raw: &str) -> &str {
    match raw {
        "soffice.com" | "soffice.exe" => "soffice",
        other => other.strip_suffix(".exe").unwrap_or(other),
    }
}

pub fn distro_packages(id: &str, distro: &str) -> &'static [&'static str] {
    let f = distro_family(distro);
    match id {
        "ocr" => crate::ocr::distro_ocr_packages(distro),
        "ffmpeg" => &["ffmpeg"],
        "magick" => &["imagemagick"],
        "pandoc" => match f {
            DistroFamily::Pacman => &["pandoc", "poppler"],
            _ => &["pandoc", "poppler-utils"],
        },
        "office" => match f {
            DistroFamily::Pacman => &["libreoffice-fresh"],
            _ => &["libreoffice"],
        },
        "data" => match f {
            DistroFamily::Dnf => &["sqlite"],
            _ => &["sqlite3"],
        },
        "assimp" => match f {
            DistroFamily::Apt => &["assimp-utils"],
            _ => &["assimp"],
        },
        "freecad" => &["freecad"],
        "midi" => match f {
            DistroFamily::Pacman => &["fluidsynth", "soundfont-fluid"],
            _ => &["fluidsynth", "fluid-soundfont-gm"],
        },
        _ => &[],
    }
}

fn is_exec(p: &Path) -> bool {
    std::fs::metadata(p).map_or(false, |m| m.is_file() && (m.permissions().mode() & 0o111) != 0)
}

/// Pure resolver helper tested directly: searches `path_dirs` first, then `portable_dir` (`found.json` or files).
pub fn resolve_binary_in(path_dirs: &[PathBuf], portable_dir: &Path, name: &str) -> Option<PathBuf> {
    let clean = normalize_bin_name(name);
    let is_data = clean.ends_with(".sf2");
    if !is_data {
        for dir in path_dirs {
            let cand = dir.join(clean);
            if is_exec(&cand) {
                return Some(cand);
            }
            if clean == "magick" {
                let conv = dir.join("convert");
                if is_exec(&conv) {
                    return Some(conv);
                }
            }
        }
    }

    if let Ok(text) = std::fs::read_to_string(portable_dir.join("found.json")) {
        if let Ok(found) = serde_json::from_str::<Map<String, Value>>(&text) {
            if let Some(p_str) = found.get(&clean.to_lowercase()).and_then(Value::as_str) {
                let p = PathBuf::from(p_str);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }

    let direct = portable_dir.join(clean);
    if direct.is_file() {
        return Some(direct);
    }
    None
}

fn system_soundfont() -> Option<PathBuf> {
    for p in [
        "/usr/share/sounds/sf2/FluidR3_GM.sf2",
        "/usr/share/soundfonts/FluidR3_GM.sf2",
        "/usr/share/sounds/sf2/default-GM.sf2",
        "/usr/share/soundfonts/default.sf2",
        "/usr/share/sounds/sf2/TimGM6mb.sf2",
    ] {
        let pb = PathBuf::from(p);
        if pb.is_file() {
            return Some(pb);
        }
    }
    None
}

pub fn file(id: &str, name: &str) -> Option<PathBuf> {
    let clean = normalize_bin_name(name);
    if clean == "GeneralUser-GS.sf2" {
        if let Some(local) = dir(id).join(clean).is_file().then(|| dir(id).join(clean)) {
            return Some(local);
        }
        if let Some(sys) = system_soundfont() {
            return Some(sys);
        }
    }
    if id == "ffmpeg" {
        let md = core::local_data_dir("hawk-markitdown").join("ffmpeg").join(clean);
        if md.is_file() && !dir(id).join("found.json").exists() {
            return Some(md);
        }
    }
    let path_dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    resolve_binary_in(&path_dirs, &dir(id), clean)
}

pub fn ready(id: &str) -> bool {
    if id == "ocr" {
        let av = crate::ocr::availability();
        return av.get("installed").and_then(Value::as_bool).unwrap_or(false)
            && av.get("hasPor").and_then(Value::as_bool).unwrap_or(false);
    }
    engine(id).map_or(false, |e| e.files.iter().all(|f| file(id, f).is_some()))
}

static RUNNING: Mutex<Option<&'static str>> = Mutex::new(None);
static CANCEL: AtomicBool = AtomicBool::new(false);

fn send(id: &str, state: &str, pct: u32, msg: &str) {
    emit("conv-engine", json!({ "id": id, "state": state, "pct": pct, "msg": msg }));
}

pub fn list() -> Value {
    let running = *RUNNING.lock().unwrap();
    let distro = &env::get().distro;
    json!(ENGINES
        .iter()
        .map(|e| {
            let pkgs = distro_packages(e.id, distro);
            let distro_cmd = distro_install_command(distro, pkgs);
            let rdy = ready(e.id);
            let shared = e.id == "ffmpeg"
                && rdy
                && (env::find_in_path("ffmpeg").is_some()
                    || !dir("ffmpeg").join("found.json").exists());
            json!({
                "id": e.id,
                "name": e.name,
                "what": e.what,
                "mb": e.mb,
                "builtin": e.id == "ocr",
                "ready": rdy,
                "running": running == Some(e.id),
                "shared": shared,
                "canDownload": e.portable_supported && !e.parts.is_empty(),
                "distroCmd": distro_cmd,
                "distroPkgs": pkgs,
            })
        })
        .collect::<Vec<_>>())
}

fn github_asset(repo: &str, pieces: &[&str]) -> Option<String> {
    tauri::async_runtime::block_on(async {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .build()
            .ok()?;
        let resp = client
            .get(format!("https://api.github.com/repos/{repo}/releases/latest"))
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "Hawk")
            .send()
            .await
            .ok()?;
        let v: Value = resp.json().await.ok()?;
        v.get("assets")?.as_array()?.iter().find_map(|a| {
            let name = a.get("name")?.as_str()?;
            pieces
                .iter()
                .all(|p| name.contains(p))
                .then(|| a.get("browser_download_url")?.as_str().map(String::from))
                .flatten()
        })
    })
}

fn resolve_urls(src: &Src) -> Vec<String> {
    match src {
        Src::Github(repo, pieces, fixed) => {
            let mut v = github_asset(repo, pieces).into_iter().collect::<Vec<_>>();
            if !v.iter().any(|u| u == fixed) {
                v.push((*fixed).to_string());
            }
            v
        }
        Src::Urls(list) => list.iter().map(|s| (*s).to_string()).collect(),
    }
}

pub(crate) fn download_with_progress(
    url_list: &[String],
    to: &Path,
    mut on_mb: impl FnMut(u64, Option<u64>),
    is_cancelled: &AtomicBool,
) -> Result<(), String> {
    let mut last_err = String::from("sem endereço");
    for url in url_list {
        let res: Result<(), String> = tauri::async_runtime::block_on(async {
            use futures_util::StreamExt;
            let client = reqwest::Client::builder()
                .connect_timeout(std::time::Duration::from_secs(15))
                .build()
                .map_err(|e| e.to_string())?;
            let resp = client
                .get(url)
                .header("User-Agent", "Hawk")
                .send()
                .await
                .map_err(|e| e.to_string())?;
            if !resp.status().is_success() {
                return Err(format!("HTTP {}", resp.status().as_u16()));
            }
            let total = resp.content_length().map(|n| n / 1_048_576);
            let mut file = std::fs::File::create(to).map_err(|e| e.to_string())?;
            let mut stream = resp.bytes_stream();
            let mut written: u64 = 0;
            while let Some(chunk) = stream.next().await {
                if is_cancelled.load(Ordering::SeqCst) {
                    return Err("cancelado".into());
                }
                let data = chunk.map_err(|e| e.to_string())?;
                file.write_all(&data).map_err(|e| e.to_string())?;
                written += data.len() as u64;
                on_mb(written / 1_048_576, total);
            }
            Ok(())
        });
        if res.is_ok() {
            return Ok(());
        }
        let _ = std::fs::remove_file(to);
        if let Err(e) = res {
            if e == "cancelado" {
                return Err(e);
            }
            last_err = e;
        }
    }
    Err(format!("o download falhou ({last_err})"))
}

fn unpack(file: &Path, into: &Path) -> Result<(), String> {
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if name.ends_with(".tar.gz") || name.ends_with(".tar.xz") || name.ends_with(".tar.bz2") {
        let out = Command::new("tar")
            .arg("-xf")
            .arg(file)
            .arg("-C")
            .arg(into)
            .output()
            .map_err(|e| format!("falha ao rodar tar: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "não deu para extrair ({})",
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
        let _ = std::fs::remove_file(file);
    } else if name.ends_with(".zip") {
        let out = Command::new("python3")
            .args(["-m", "zipfile", "-e"])
            .arg(file)
            .arg(into)
            .output()
            .map_err(|e| format!("falha ao extrair zip: {e}"))?;
        if !out.status.success() {
            return Err("não deu para extrair o pacote .zip".into());
        }
        let _ = std::fs::remove_file(file);
    }
    Ok(())
}

fn find_all_and_chmod(dir: &Path, want: &[&str], found: &mut Map<String, Value>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            find_all_and_chmod(&p, want, found);
            continue;
        }
        let n = e.file_name().to_string_lossy().to_lowercase();
        if want.iter().any(|w| w.to_lowercase() == n) && !found.contains_key(&n) {
            if !n.ends_with(".sf2") {
                if let Ok(meta) = std::fs::metadata(&p) {
                    let mut perms = meta.permissions();
                    perms.set_mode(0o755);
                    let _ = std::fs::set_permissions(&p, perms);
                }
            }
            found.insert(n, Value::String(p.to_string_lossy().to_string()));
        }
    }
}

pub fn install(id: &str) {
    let Some(e) = engine(id) else { return };
    if ready(e.id) {
        send(e.id, "ready", 100, "Instalado");
        return;
    }
    if e.parts.is_empty() || !e.portable_supported {
        let pkgs = distro_packages(e.id, &env::get().distro);
        let cmd = distro_install_command(&env::get().distro, pkgs)
            .unwrap_or_else(|| format!("instale {}", e.name));
        send(e.id, "error", 0, &format!("Sem versão portátil: rode {cmd}"));
        return;
    }
    {
        let mut r = RUNNING.lock().unwrap();
        if r.is_some() {
            send(e.id, "error", 0, "Espere o outro download terminar.");
            return;
        }
        *r = Some(e.id);
    }
    CANCEL.store(false, Ordering::SeqCst);
    std::thread::spawn(move || {
        let res = (|| -> Result<(), String> {
            let d = dir(e.id);
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).map_err(|x| x.to_string())?;
            send(e.id, "running", 0, "Procurando a versão mais nova");
            for part in e.parts {
                let list = resolve_urls(&part.src);
                let save_name = match part.kind {
                    PartKind::Archive(n) | PartKind::Executable(n) | PartKind::DataFile(n) => n,
                };
                let to = d.join(save_name);
                download_with_progress(
                    &list,
                    &to,
                    |mb, total| {
                        let tot = total.unwrap_or(e.mb as u64).max(1);
                        let pct = ((mb * 90) / tot).min(90) as u32;
                        send(e.id, "running", pct, &format!("Baixando: {mb} de ~{tot} MB"));
                    },
                    &CANCEL,
                )?;
                if matches!(part.kind, PartKind::Executable(_)) {
                    let mut perms = std::fs::metadata(&to).map_err(|x| x.to_string())?.permissions();
                    perms.set_mode(0o755);
                    std::fs::set_permissions(&to, perms).map_err(|x| x.to_string())?;
                } else if matches!(part.kind, PartKind::Archive(_)) {
                    send(e.id, "running", 92, "Extraindo");
                    unpack(&to, &d)?;
                }
            }
            let mut found = Map::new();
            find_all_and_chmod(&d, e.files, &mut found);
            if let Some(miss) = e.files.iter().find(|f| !found.contains_key(&f.to_lowercase())) {
                return Err(format!("o pacote baixado não trouxe o {miss}"));
            }
            std::fs::write(d.join("found.json"), Value::Object(found).to_string())
                .map_err(|x| x.to_string())?;
            Ok(())
        })();
        *RUNNING.lock().unwrap() = None;
        match res {
            Ok(()) => send(e.id, "ready", 100, "Instalado"),
            Err(x) if x == "cancelado" => {
                let _ = std::fs::remove_dir_all(dir(e.id));
                send(e.id, "idle", 0, "");
            }
            Err(x) => {
                core::log_launch(&format!("conversor {}: {x}", e.id));
                let _ = std::fs::remove_dir_all(dir(e.id));
                send(e.id, "error", 0, &x);
            }
        }
    });
}

pub fn install_distro(id: &str) -> Value {
    let pkgs = distro_packages(id, &env::get().distro);
    if pkgs.is_empty() {
        return json!({ "ok": false, "error": "Nenhum pacote configurado." });
    }
    match env::install_packages(pkgs) {
        Ok(()) => {
            send(id, if ready(id) { "ready" } else { "idle" }, 100, "");
            json!({ "ok": true, "ready": ready(id) })
        }
        Err(error) => json!({ "ok": false, "error": error }),
    }
}

pub fn cancel() {
    CANCEL.store(true, Ordering::SeqCst);
}

pub fn remove(id: &str) -> bool {
    if id == "ocr" || *RUNNING.lock().unwrap() == Some(id) {
        return false;
    }
    let _ = std::fs::remove_dir_all(dir(id));
    send(id, if ready(id) { "ready" } else { "idle" }, 0, "");
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch_exec(p: &Path) {
        if let Some(par) = p.parent() {
            let _ = std::fs::create_dir_all(par);
        }
        std::fs::write(p, b"#!/bin/sh\necho ok\n").unwrap();
        let mut perms = std::fs::metadata(p).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(p, perms).unwrap();
    }

    #[test]
    fn resolves_binary_path_first_then_portable_then_absent() {
        let base = std::env::temp_dir().join(format!("hawk-eng-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let sys_bin = base.join("usr_bin");
        let port_dir = base.join("portable_ffmpeg");
        std::fs::create_dir_all(&sys_bin).unwrap();
        std::fs::create_dir_all(&port_dir).unwrap();

        let sys_ff = sys_bin.join("ffmpeg");
        let port_ff = port_dir.join("bin/ffmpeg");
        touch_exec(&port_ff);
        let mut found = Map::new();
        found.insert("ffmpeg".into(), Value::String(port_ff.to_string_lossy().into()));
        std::fs::write(port_dir.join("found.json"), Value::Object(found).to_string()).unwrap();

        // 1. Only portable exists -> picks portable.
        assert_eq!(resolve_binary_in(&[sys_bin.clone()], &port_dir, "ffmpeg.exe"), Some(port_ff.clone()));

        // 2. Both PATH and portable exist -> PATH wins.
        touch_exec(&sys_ff);
        assert_eq!(resolve_binary_in(&[sys_bin.clone()], &port_dir, "ffmpeg.exe"), Some(sys_ff));

        // 3. Absent in both -> None.
        assert_eq!(resolve_binary_in(&[sys_bin], &port_dir, "assimp.exe"), None);

        let _ = std::fs::remove_dir_all(&base);
    }
}
