//! Platform-independent core logic for Conversão de arquivos:
//! file magic-number identification, target format tables, conversion pipelines, and unit tests.
//! Shared by both Windows (`conv.rs`) and Linux (`linux/conv.rs`) so behavior stays identical.

use crate::conv_engines as eng;
use crate::core::{self, emit};
use serde_json::{json, Value};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

pub fn hide_window(_cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        _cmd.creation_flags(0x0800_0000);
    }
}

/// The kinds by family (also the order of the cards)
const RASTER: &[&str] = &["jpg", "png", "webp", "avif", "jxl", "gif", "bmp", "tiff", "ico", "heic", "tga", "dds", "ppm", "pgm"];
const RAW: &[&str] = &["cr2", "cr3", "nef", "arw", "dng", "raf"];
const VIDEO: &[&str] = &["mp4", "mkv", "webm", "avi", "mov", "wmv", "flv", "mpg", "3gp", "ogv", "ts", "mxf"];
const VIDEO_OUT: &[&str] = &["mp4", "mkv", "webm", "avi", "mov", "wmv", "flv", "mpg", "3gp", "ogv", "ts"];
const AUDIO: &[&str] = &["mp3", "wav", "flac", "aac", "m4a", "ogg", "opus", "wma", "aiff", "alac", "amr", "ac3", "dts"];
const AUDIO_OUT: &[&str] = &["mp3", "wav", "flac", "aac", "m4a", "ogg", "opus", "wma", "aiff", "alac", "ac3"];
const PANDOC: &[&str] = &["docx", "odt", "rtf", "md", "html", "tex", "rst", "epub", "txt"];
const SHEETS: &[&str] = &["xlsx", "xls", "ods"];
const SLIDES: &[&str] = &["pptx", "ppt", "odp"];
const TREE: &[&str] = &["json", "yaml", "xml", "toml"];
const TABLE: &[&str] = &["csv", "tsv", "json", "parquet", "sqlite", "sql"];
const MESH: &[&str] = &["obj", "stl", "gltf", "glb", "fbx", "dae", "ply", "3ds"];
const CAD: &[&str] = &["step", "iges", "brep"];
const SUBS: &[&str] = &["srt", "ass", "vtt"];
/// Never converted: programs, installers, libraries, drivers
const BLOCKED: &[&str] = &["exe", "dll", "msi", "apk", "sys", "com", "scr", "bat", "cmd", "ps1", "jar", "appx", "msix", "lnk", "iso", "img"];

pub(crate) fn ext_of(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn norm_ext(e: &str) -> &str {
    match e {
        "jpeg" | "jpe" | "jfif" => "jpg",
        "tif" => "tiff",
        "heif" | "hif" => "heic",
        "pbm" | "pnm" => "ppm",
        "mpeg" | "m2v" => "mpg",
        "m2ts" | "mts" => "ts",
        "m4v" => "mp4",
        "3g2" => "3gp",
        "oga" => "ogg",
        "aif" => "aiff",
        "markdown" => "md",
        "htm" | "xhtml" => "html",
        "yml" => "yaml",
        "stp" => "step",
        "igs" => "iges",
        "brp" => "brep",
        "mid" | "midi" | "kar" => "mid",
        "db" | "sqlite3" => "sqlite",
        "tab" => "tsv",
        "eps" | "epsf" => "eps",
        other => other,
    }
}

fn find(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// The real kind of a file: "png", "docx", ... ; "blocked" (a program) ; "" (not something Hawk converts)
pub fn identify(path: &Path) -> String {
    let ext = ext_of(path);
    let ext = norm_ext(&ext).to_string();
    let mut head = vec![0u8; 65536];
    let n = std::fs::File::open(path).and_then(|mut f| f.read(&mut head)).unwrap_or(0);
    head.truncate(n);
    let h = &head[..];
    let at = |i: usize, s: &[u8]| h.len() >= i + s.len() && &h[i..i + s.len()] == s;
    if BLOCKED.contains(&ext.as_str()) || at(0, b"MZ") { return "blocked".into(); }
    // ---- images
    if at(0, b"\xFF\xD8\xFF") { return "jpg".into(); }
    if at(0, b"\x89PNG\r\n\x1a\n") {
        let idat = h.windows(4).position(|w| w == b"IDAT").unwrap_or(h.len());
        return if find(&h[..idat], b"acTL") { "apng".into() } else { "png".into() };
    }
    if at(0, b"GIF8") { return "gif".into(); }
    if at(0, b"RIFF") && h.len() > 12 {
        if at(8, b"WEBP") { return "webp".into(); }
        if at(8, b"WAVE") { return "wav".into(); }
        if at(8, b"AVI ") { return "avi".into(); }
    }
    if at(0, b"BM") && RASTER.contains(&ext.as_str()) || at(0, b"BM") && ext == "bmp" { return "bmp".into(); }
    if at(0, b"8BPS") { return "psd".into(); }
    if at(0, b"gimp xcf") { return "xcf".into(); }
    if at(0, b"DDS ") { return "dds".into(); }
    if at(0, b"FUJIFILMCCD-RAW") { return "raf".into(); }
    if at(0, b"\xFF\x0A") || at(0, b"\x00\x00\x00\x0CJXL \r\n\x87\n") { return "jxl".into(); }
    if at(0, b"\x00\x00\x01\x00") && ext == "ico" { return "ico".into(); }
    if at(0, b"II*\x00") || at(0, b"MM\x00*") {
        if at(8, b"CR") { return "cr2".into(); }
        if RAW.contains(&ext.as_str()) { return ext; }
        return "tiff".into();
    }
    if h.len() > 2 && h[0] == b'P' && (b'1'..=b'6').contains(&h[1]) && (h[2] as char).is_ascii_whitespace() {
        return if h[1] == b'2' || h[1] == b'5' { "pgm".into() } else { "ppm".into() };
    }
    // ---- ISO media (MP4 family, HEIC / AVIF, CR3)
    if at(4, b"ftyp") && h.len() >= 12 {
        let brand = String::from_utf8_lossy(&h[8..12]).to_lowercase();
        let brands = String::from_utf8_lossy(&h[8..h.len().min(64)]).to_lowercase();
        return match brand.as_str() {
            "avif" | "avis" => "avif",
            "heic" | "heix" | "hevc" | "heim" | "heis" | "mif1" | "msf1" => if brands.contains("avif") { "avif" } else { "heic" },
            "crx " => "cr3",
            "qt  " => "mov",
            "m4a " | "m4b " | "m4p " => if ext == "alac" { "alac" } else { "m4a" },
            b if b.starts_with("3g") => "3gp",
            _ => if ext == "m4a" { "m4a" } else { "mp4" },
        }.into();
    }
    // ---- video / audio
    if at(0, b"\x1A\x45\xDF\xA3") { return if find(&h[..h.len().min(64)], b"webm") { "webm".into() } else { "mkv".into() }; }
    if at(0, b"FLV") { return "flv".into(); }
    if at(0, b"\x00\x00\x01\xBA") || at(0, b"\x00\x00\x01\xB3") { return "mpg".into(); }
    if h.len() > 376 && h[0] == 0x47 && h[188] == 0x47 && h[376] == 0x47 { return "ts".into(); }
    if at(0, b"\x06\x0E\x2B\x34") { return "mxf".into(); }
    if at(0, b"\x30\x26\xB2\x75\x8E\x66\xCF\x11") { return if ext == "wma" { "wma".into() } else { "wmv".into() }; }
    if at(0, b"OggS") {
        if find(h, b"OpusHead") { return "opus".into(); }
        if find(h, b"theora") { return "ogv".into(); }
        return "ogg".into();
    }
    if at(0, b"fLaC") { return "flac".into(); }
    if at(0, b"ID3") || (h.len() > 1 && h[0] == 0xFF && (h[1] & 0xE0) == 0xE0 && (h[1] & 0x06) != 0) { return "mp3".into(); }
    if h.len() > 1 && h[0] == 0xFF && (h[1] & 0xF6) == 0xF0 { return "aac".into(); }
    if at(0, b"FORM") && (at(8, b"AIFF") || at(8, b"AIFC")) { return "aiff".into(); }
    if at(0, b"#!AMR") { return "amr".into(); }
    if at(0, b"\x0B\x77") { return "ac3".into(); }
    if at(0, b"\x7F\xFE\x80\x01") { return "dts".into(); }
    if at(0, b"MThd") { return "mid".into(); }
    // ---- documents and containers
    if at(0, b"%PDF") { return "pdf".into(); }
    if at(0, b"%!PS-Adobe") || at(0, b"\xC5\xD0\xD3\xC6") { return "eps".into(); }
    if at(0, b"{\\rtf") { return "rtf".into(); }
    if at(0, b"SQLite format 3\x00") { return "sqlite".into(); }
    if at(0, b"PAR1") { return "parquet".into(); }
    if at(0, b"glTF") { return "glb".into(); }
    if at(0, b"Kaydara FBX Binary") { return "fbx".into(); }
    if at(0, b"ply\n") || at(0, b"ply\r\n") { return "ply".into(); }
    if at(0, b"\x4D\x4D") && ext == "3ds" { return "3ds".into(); }
    // ---- 1. what the file is
    if at(0, b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1") {
        // old Office (OLE): the streams' names are in UTF-16
        let u16 = |s: &str| s.encode_utf16().flat_map(|c| c.to_le_bytes()).collect::<Vec<u8>>();
        let all = read_up_to(path, 4 << 20);
        if find(&all, &u16("WordDocument")) { return "doc".into(); }
        if find(&all, &u16("Workbook")) || find(&all, &u16("Book")) { return "xls".into(); }
        if find(&all, &u16("PowerPoint Document")) { return "ppt".into(); }
        return if ["doc", "xls", "ppt"].contains(&ext.as_str()) { ext } else { "blocked".into() }; // .msi and others
    }
    if at(0, b"PK\x03\x04") {
        // ZIP: Office / OpenDocument / EPUB / 3MF, by the entries' names (they are in the local headers)
        let all = read_up_to(path, 8 << 20);
        if find(&all, b"AndroidManifest.xml") { return "blocked".into(); }
        if at(30, b"mimetype") {
            if find(&h[..h.len().min(120)], b"opendocument.text") { return "odt".into(); }
            if find(&h[..h.len().min(120)], b"opendocument.spreadsheet") { return "ods".into(); }
            if find(&h[..h.len().min(120)], b"opendocument.presentation") { return "odp".into(); }
            if find(&h[..h.len().min(120)], b"epub+zip") { return "epub".into(); }
        }
        if find(&all, b"[Content_Types].xml") || find(&all, b"_rels/") {
            if find(&all, b"word/") { return "docx".into(); }
            if find(&all, b"xl/") { return "xlsx".into(); }
            if find(&all, b"ppt/") { return "pptx".into(); }
        }
        if find(&all, b"3D/3dmodel.model") { return "3mf".into(); }
        return String::new(); // a plain ZIP: nothing to convert
    }
    // ---- no signature: text?
    if h.is_empty() { return String::new(); }
    let text_like = !h.contains(&0) && std::str::from_utf8(&h[..h.len().min(4096).min(utf8_cut(h))]).is_ok();
    if !text_like {
        // binary without a signature: only the formats that have none, by their extension
        if ext == "tga" || ext == "stl" && stl_binary(path) || ext == "3ds" { return ext; }
        return String::new();
    }
    identify_text(&String::from_utf8_lossy(h), &ext)
}

fn read_up_to(path: &Path, max: u64) -> Vec<u8> {
    let mut v = Vec::new();
    if let Ok(f) = std::fs::File::open(path) { let _ = f.take(max).read_to_end(&mut v); }
    v
}

/// the end of the last whole UTF-8 character in the first 4 KB (a cut in the middle of one is not "not text")
fn utf8_cut(h: &[u8]) -> usize {
    let mut n = h.len().min(4096);
    while n > 0 && n < h.len() && (h[n] & 0xC0) == 0x80 { n -= 1; }
    n
}

fn stl_binary(path: &Path) -> bool {
    let Ok(m) = std::fs::metadata(path) else { return false };
    let v = read_up_to(path, 84);
    v.len() == 84 && 84 + 50 * u32::from_le_bytes([v[80], v[81], v[82], v[83]]) as u64 == m.len()
}

/// text formats: what the content clearly says first; then the extension, among text formats
fn identify_text(t: &str, ext: &str) -> String {
    let s = t.trim_start_matches('\u{feff}').trim_start();
    let low: String = s.chars().take(2048).collect::<String>().to_lowercase();
    if low.starts_with("<svg") || (low.starts_with("<?xml") && low.contains("<svg")) { return "svg".into(); }
    if low.contains("<collada") { return "dae".into(); }
    if low.starts_with("<!doctype html") || low.starts_with("<html") { return "html".into(); }
    if low.starts_with("<?xml") || (low.starts_with('<') && ext == "xml") { return "xml".into(); }
    if low.starts_with("iso-10303-21") { return "step".into(); }
    if low.starts_with("solid ") && low.contains("facet") { return "stl".into(); }
    if low.starts_with("dbrep_drawableshape") || low.starts_with("casca") { return "brep".into(); }
    if low.starts_with("[script info]") { return "ass".into(); }
    if low.starts_with("webvtt") { return "vtt".into(); }
    if low.starts_with("\\documentclass") || low.contains("\\begin{document}") { return "tex".into(); }
    if (low.starts_with('{') || low.starts_with('[')) && serde_json::from_str::<Value>(s).is_ok() {
        return if low.contains("\"asset\"") && low.contains("\"version\"") && (ext == "gltf" || low.contains("\"meshes\"")) { "gltf".into() } else { "json".into() };
    }
    let lines: Vec<&str> = s.lines().take(40).collect();
    if lines.len() > 2 && lines[0].trim().chars().all(|c| c.is_ascii_digit()) && lines[1].contains("-->") { return "srt".into(); }
    if lines.iter().filter(|l| l.starts_with("v ") || l.starts_with("f ") || l.starts_with("vn ")).count() >= 3 { return "obj".into(); }
    if lines.len() > 3 && lines[0].len() == 80 && lines[0].as_bytes().get(72) == Some(&b'S') { return "iges".into(); }
    if lines.first().map_or(false, |l| l.trim() == "0") && lines.get(1).map_or(false, |l| l.trim() == "SECTION") { return "dxf".into(); }
    // the extension, when it is a text format (the content does not contradict it)
    let text_exts = ["md", "rst", "txt", "csv", "tsv", "yaml", "toml", "ini", "sql", "tex", "html", "xml", "srt", "ass", "vtt", "json", "svg", "obj", "dxf"];
    if text_exts.contains(&ext) { return ext.into(); }
    // CSV / TSV: the same number of separators on the first lines
    let same = |sep: char| lines.len() >= 2 && { let c = lines[0].matches(sep).count(); c > 0 && lines.iter().take(10).all(|l| l.matches(sep).count() == c) };
    if same('\t') { return "tsv".into(); }
    if same(',') || same(';') { return "csv".into(); }
    if low.starts_with("---") || lines.iter().filter(|l| { let t = l.trim_start(); !t.starts_with('#') && t.contains(": ") }).count() * 2 > lines.len().max(1) {
        return "yaml".into();
    }
    if lines.iter().any(|l| l.trim_start().starts_with("# ")) { return "md".into(); }
    "txt".into()
}

/// a friendly name for a kind
fn label(kind: &str) -> String {
    let named = match kind {
        "jpg" => "Imagem JPG", "png" => "Imagem PNG", "webp" => "Imagem WebP", "avif" => "Imagem AVIF", "jxl" => "Imagem JPEG XL",
        "gif" => "GIF", "apng" => "PNG animado", "bmp" => "Imagem BMP", "tiff" => "Imagem TIFF", "ico" => "Ícone", "heic" => "Foto HEIC",
        "tga" => "Imagem TGA", "dds" => "Textura DDS", "ppm" | "pgm" => "Imagem PPM", "psd" => "Projeto do Photoshop", "xcf" => "Projeto do GIMP",
        "svg" => "Vetor SVG", "eps" => "Vetor EPS", "dxf" => "Desenho DXF", "pdf" => "PDF",
        "docx" | "doc" => "Documento do Word", "odt" => "Documento ODT", "rtf" => "Documento RTF", "txt" => "Texto", "md" => "Markdown",
        "html" => "Página HTML", "tex" => "LaTeX", "rst" => "reStructuredText", "epub" => "Livro EPUB",
        "xlsx" | "xls" => "Planilha do Excel", "ods" => "Planilha ODS", "csv" => "Tabela CSV", "tsv" => "Tabela TSV",
        "json" => "JSON", "xml" => "XML", "yaml" => "YAML", "toml" => "TOML", "ini" => "INI", "sql" => "SQL", "parquet" => "Parquet", "sqlite" => "Banco SQLite",
        "pptx" | "ppt" => "Apresentação do PowerPoint", "odp" => "Apresentação ODP",
        "step" => "CAD STEP", "iges" => "CAD IGES", "brep" => "CAD BREP", "mid" => "MIDI", "srt" | "ass" | "vtt" => "Legenda",
        "3mf" => "Modelo 3MF",
        k if RAW.contains(&k) => "Foto RAW",
        k if VIDEO.contains(&k) => "Vídeo",
        k if AUDIO.contains(&k) => "Áudio",
        k if MESH.contains(&k) => "Modelo 3D",
        _ => "Arquivo",
    };
    format!("{named} ({})", kind.to_uppercase())
}

// ---------------------------------------------------------------- 2. what it can become

/// (format, group, engines) for a kind
pub(crate) fn targets(kind: &str) -> Vec<(String, &'static str, Vec<&'static str>)> {
    let mut v: Vec<(String, &'static str, Vec<&'static str>)> = Vec::new();
    let mut add = |fmts: &[&str], group: &'static str, engines: &[&'static str]| {
        for f in fmts { if *f != kind && !v.iter().any(|(x, _, _)| x == f) { v.push((f.to_string(), group, engines.to_vec())); } }
    };
    let k = kind;
    if RASTER.contains(&k) || RAW.contains(&k) || k == "psd" || k == "xcf" || k == "apng" {
        add(RASTER, "Imagem", &["magick"]);
        add(&["svg"], "Vetor", &["magick", "vtracer"]);
        add(&["pdf"], "Documento", &["magick"]);
        add(&["txt"], "Texto (OCR)", &["magick", "ocr"]);
        if k == "gif" || k == "apng" { add(&["mp4", "webm"], "Vídeo", &["ffmpeg"]); }
    } else if k == "svg" {
        add(&["png", "jpg", "webp", "avif", "tiff", "ico", "pdf"], "Imagem", &["magick"]);
    } else if k == "pdf" {
        add(&["png", "jpg"], "Imagem (uma por página)", &["pandoc"]);
        add(&["webp"], "Imagem (uma por página)", &["pandoc", "magick"]);
        add(&["svg", "eps"], "Vetor (um por página)", &["pandoc"]);
        add(&["txt", "html"], "Texto", &["pandoc", "ocr"]);
        add(&["docx", "md", "epub"], "Documento", &["pandoc", "ocr"]);
    } else if VIDEO.contains(&k) {
        add(VIDEO_OUT, "Vídeo", &["ffmpeg"]);
        add(AUDIO_OUT, "Áudio", &["ffmpeg"]);
        add(&["gif", "webp", "apng"], "Imagem animada", &["ffmpeg"]);
        add(&["jpg", "png"], "Imagem (um quadro)", &["ffmpeg"]);
    } else if AUDIO.contains(&k) {
        add(AUDIO_OUT, "Áudio", &["ffmpeg"]);
    } else if k == "mid" {
        add(&["wav"], "Áudio", &["midi"]);
        add(&["mp3", "flac", "ogg", "opus", "m4a"], "Áudio", &["midi", "ffmpeg"]);
    } else if PANDOC.contains(&k) || k == "doc" {
        if k == "doc" {
            add(&["docx", "odt", "rtf", "txt", "html", "pdf"], "Documento", &["office"]);
            add(&["md", "tex", "rst", "epub"], "Documento", &["office", "pandoc"]);
        } else {
            add(PANDOC, "Documento", &["pandoc"]);
            if ["docx", "odt", "rtf", "txt", "html"].contains(&k) { add(&["pdf", "doc"], "Documento", &["office"]); }
            else { add(&["pdf"], "Documento", &["pandoc", "office"]); }
        }
    } else if SHEETS.contains(&k) {
        add(&["xlsx", "xls", "ods", "csv", "tsv", "pdf", "html"], "Planilha", &["office"]);
        add(&["json"], "Dados", &["office", "data"]);
    } else if SLIDES.contains(&k) {
        add(SLIDES, "Apresentação", &["office"]);
        add(&["pdf"], "Documento", &["office"]);
        add(&["png", "jpg"], "Imagem (uma por slide)", &["office", "pandoc"]);
    } else if TABLE.contains(&k) || TREE.contains(&k) {
        if k == "csv" || k == "tsv" { add(&["xlsx", "ods", "xls", "pdf", "html"], "Planilha", &["office"]); }
        if TREE.contains(&k) { add(TREE, "Dados", &["data"]); }
        if k != "sql" && k != "xml" && k != "yaml" && k != "toml" { add(&["csv", "tsv", "json", "parquet", "sqlite", "sql"], "Dados", &["data"]); }
    } else if MESH.contains(&k) {
        add(MESH, "Modelo 3D", &["assimp"]);
        if k == "stl" || k == "obj" { add(&["step", "iges"], "CAD", &["freecad"]); }
    } else if CAD.contains(&k) {
        add(CAD, "CAD", &["freecad"]);
        add(&["stl", "obj"], "Modelo 3D", &["freecad"]);
    } else if SUBS.contains(&k) {
        add(SUBS, "Legenda", &["ffmpeg"]);
    }
    // the engines' ids: vtracer and magick ship together
    for (_, _, e) in v.iter_mut() { for x in e.iter_mut() { if *x == "vtracer" { *x = "magick"; } } e.dedup(); }
    v
}

/// after a drop: { ok, name, kind, label, formats: [{ fmt, group, engines, missing }], missing } or
/// { ok: false, reason: "blocked" | "unknown" | "missing", ... }
pub fn analyze(path: &str) -> Value {
    let p = Path::new(path);
    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    if !p.is_file() { return json!({ "ok": false, "reason": "unknown", "name": name, "error": "Isso não é um arquivo (uma pasta?)." }); }
    let kind = identify(p);
    if kind == "blocked" { return json!({ "ok": false, "reason": "blocked", "name": name, "label": "Programa ou arquivo do sistema" }); }
    let list = targets(&kind);
    if kind.is_empty() || list.is_empty() {
        return json!({ "ok": false, "reason": "unknown", "name": name, "label": if kind.is_empty() { "Tipo desconhecido".to_string() } else { label(&kind) } });
    }
    let formats: Vec<Value> = list.iter().map(|(f, g, e)| {
        let missing: Vec<&str> = e.iter().copied().filter(|x| !eng::ready(x)).collect();
        json!({ "fmt": f, "group": g, "engines": e, "missing": missing })
    }).collect();
    // nothing ready: the engine most formats need
    let any = formats.iter().any(|f| f["missing"].as_array().map_or(false, |m| m.is_empty()));
    let need = if any { Value::Null } else {
        let first = list.iter().flat_map(|(_, _, e)| e.iter()).find(|x| !eng::ready(x)).copied().unwrap_or("");
        let e = eng::engine(first);
        json!({ "id": first, "name": e.map(|x| x.name).unwrap_or("") })
    };
    json!({ "ok": true, "path": path, "name": name, "kind": kind, "label": label(&kind), "formats": formats, "need": need,
        "md": crate::markitdown::enabled() })
}

// ---------------------------------------------------------------- 3. converting

static BUSY: AtomicBool = AtomicBool::new(false);

fn progress(msg: &str) { emit("conv-progress", json!({ "msg": msg })); }

fn exe(id: &str, name: &str) -> Result<PathBuf, String> {
    eng::file(id, name).ok_or_else(|| format!("falta a extensão {}", eng::engine(id).map(|e| e.name).unwrap_or(id)))
}

/// runs a program without a window; its last error line if it fails
fn run(mut cmd: Command) -> Result<Vec<u8>, String> {
    hide_window(&mut cmd);
    let out = cmd.output().map_err(|e| e.to_string())?;
    if out.status.success() { return Ok(out.stdout); }
    let err = String::from_utf8_lossy(&out.stderr);
    let line = err.lines().map(str::trim).filter(|l| !l.is_empty()).last().unwrap_or("o programa parou com erro").to_string();
    Err(line.chars().take(300).collect())
}

/// a free name in the folder: "foto.png", then "foto (2).png"...
fn free_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let mut p = dir.join(format!("{stem}.{ext}"));
    let mut n = 2;
    while p.exists() { p = dir.join(format!("{stem} ({n}).{ext}")); n += 1; }
    p
}

fn free_dir(dir: &Path, name: &str) -> PathBuf {
    let mut p = dir.join(name);
    let mut n = 2;
    while p.exists() { p = dir.join(format!("{name} ({n})")); n += 1; }
    p
}

fn work_dir() -> PathBuf {
    let d = eng::root().parent().map(Path::to_path_buf).unwrap_or_default().join("tmp").join(format!("{}", core::now_ms()));
    let _ = std::fs::create_dir_all(&d);
    d
}

fn out_ext(fmt: &str) -> &str { match fmt { "alac" => "m4a", "tiff" => "tif", "sqlite" => "sqlite", f => f } }

fn must_exist(p: &Path) -> Result<PathBuf, String> {
    if p.exists() && (p.is_dir() || std::fs::metadata(p).map_or(false, |m| m.len() > 0)) { Ok(p.to_path_buf()) } else { Err("o programa não gerou o arquivo".into()) }
}

/// ffmpeg's codec choices per output format (the container's default is fine for the rest)
fn ff_codec(fmt: &str) -> Vec<&'static str> {
    match fmt {
        "mp3" => vec!["-vn", "-c:a", "libmp3lame", "-q:a", "2"],
        "aac" => vec!["-vn", "-c:a", "aac", "-b:a", "192k"],
        "m4a" => vec!["-vn", "-c:a", "aac", "-b:a", "192k"],
        "alac" => vec!["-vn", "-c:a", "alac"],
        "ogg" => vec!["-vn", "-c:a", "libvorbis", "-q:a", "5"],
        "opus" => vec!["-vn", "-c:a", "libopus", "-b:a", "128k"],
        "flac" => vec!["-vn", "-c:a", "flac"],
        "wav" => vec!["-vn", "-c:a", "pcm_s16le"],
        "aiff" => vec!["-vn", "-c:a", "pcm_s16be"],
        "wma" => vec!["-vn", "-c:a", "wmav2", "-b:a", "192k"],
        "ac3" => vec!["-vn", "-c:a", "ac3"],
        "mp4" | "mov" | "mkv" => vec!["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac"],
        "3gp" => vec!["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-ac", "1", "-ar", "22050"],
        "webm" => vec!["-c:v", "libvpx-vp9", "-b:v", "0", "-crf", "32", "-c:a", "libopus"],
        "wmv" => vec!["-c:v", "wmv2", "-c:a", "wmav2"],
        "flv" => vec!["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac"],
        "ogv" => vec!["-c:v", "libtheora", "-q:v", "7", "-c:a", "libvorbis"],
        "avi" => vec!["-c:v", "mpeg4", "-q:v", "4", "-c:a", "libmp3lame"],
        _ => vec![],
    }
}

/// the conversion itself; returns the file (or the folder, for one-image-per-page results)
fn convert_now(input: &Path, kind: &str, fmt: &str, out_dir: &Path) -> Result<PathBuf, String> {
    let stem = input.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "arquivo".into());
    let out = free_path(out_dir, &stem, out_ext(fmt));
    let tmp = work_dir();
    let result = (|| -> Result<PathBuf, String> {
        let k = kind;
        // ---- images (ImageMagick; VTracer for SVG; Windows OCR for text)
        if RASTER.contains(&k) || RAW.contains(&k) || k == "psd" || k == "xcf" || k == "apng" || (k == "svg" && fmt != "txt") {
            let magick = exe("magick", "magick.exe")?;
            // one frame for formats that hold one (the first page / the flattened image); keep animation for GIF / WebP
            let one = !(["gif", "webp"].contains(&fmt) && ["gif", "webp", "apng"].contains(&k)) && fmt != "pdf";
            let src = if one && ["psd", "xcf", "gif", "tiff", "ico", "apng", "webp"].contains(&k) { format!("{}[0]", input.display()) } else { input.display().to_string() };
            if fmt == "svg" {
                let png = tmp.join("in.png");
                progress("Preparando a imagem");
                let mut c = Command::new(&magick); c.arg(&src).arg(&png); run(c)?;
                progress("Desenhando os contornos (vetor)");
                let mut c = Command::new(exe("magick", "vtracer.exe")?); c.arg("--input").arg(&png).arg("--output").arg(&out); run(c)?;
                return must_exist(&out);
            }
            if fmt == "txt" {
                let png = tmp.join("in.png");
                progress("Preparando a imagem");
                let mut c = Command::new(&magick); c.arg(&src).arg(&png); run(c)?;
                progress("Lendo o texto da imagem");
                let text = crate::ocr::ocr_file(&png)?;
                std::fs::write(&out, text).map_err(|e| e.to_string())?;
                return Ok(out.clone());
            }
            if (fmt == "mp4" || fmt == "webm") && (k == "gif" || k == "apng") {
                let mut c = Command::new(exe("ffmpeg", "ffmpeg.exe")?);
                c.args(["-y", "-i"]).arg(input).args(["-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2"]).args(ff_codec(fmt)).arg(&out);
                progress("Convertendo a animação");
                run(c)?;
                return must_exist(&out);
            }
            let mut c = Command::new(&magick);
            if k == "svg" { c.args(["-density", "192", "-background", "none"]); }
            c.arg(&src);
            if ["jpg", "bmp", "ppm", "pgm"].contains(&fmt) { c.args(["-background", "white", "-alpha", "remove", "-alpha", "off"]); }
            if fmt == "ico" { c.args(["-resize", "256x256>", "-define", "icon:auto-resize=256,128,64,48,32,16"]); }
            if fmt == "jpg" || fmt == "webp" || fmt == "avif" || fmt == "heic" || fmt == "jxl" { c.args(["-quality", "90"]); }
            c.arg(&out);
            progress("Convertendo a imagem");
            run(c)?;
            return must_exist(&out);
        }
        // ---- PDF (Poppler; ImageMagick for WebP; Windows OCR when the PDF is a scan)
        if k == "pdf" {
            let pages_dir = || -> Result<PathBuf, String> { let d = free_dir(out_dir, &format!("{stem} (páginas)")); std::fs::create_dir_all(&d).map_err(|e| e.to_string())?; Ok(d) };
            match fmt {
                "png" | "jpg" | "webp" => {
                    let d = pages_dir()?;
                    progress("Gerando uma imagem por página");
                    let mut c = Command::new(exe("pandoc", "pdftoppm.exe")?);
                    c.args(["-r", "150", if fmt == "jpg" { "-jpeg" } else { "-png" }]).arg(input).arg(d.join("pagina"));
                    run(c)?;
                    if fmt == "webp" {
                        let magick = exe("magick", "magick.exe")?;
                        for e in std::fs::read_dir(&d).map_err(|e| e.to_string())?.flatten() {
                            let p = e.path();
                            if ext_of(&p) == "png" {
                                let mut c = Command::new(&magick); c.arg(&p).args(["-quality", "90"]).arg(p.with_extension("webp")); run(c)?;
                                let _ = std::fs::remove_file(&p);
                            }
                        }
                    }
                    return Ok(d);
                }
                "svg" | "eps" => {
                    let pages = pdf_pages(input)?;
                    let target = if pages > 1 { pages_dir()? } else { out_dir.to_path_buf() };
                    for i in 1..=pages {
                        progress(&format!("Página {i} de {pages}"));
                        let f = if pages > 1 { target.join(format!("pagina-{i}.{fmt}")) } else { out.clone() };
                        let mut c = Command::new(exe("pandoc", "pdftocairo.exe")?);
                        c.arg(format!("-{fmt}")).args(["-f", &i.to_string(), "-l", &i.to_string()]).arg(input).arg(&f);
                        run(c)?;
                    }
                    return if pages > 1 { Ok(target) } else { must_exist(&out) };
                }
                "html" => {
                    progress("Extraindo o texto e as imagens");
                    let mut c = Command::new(exe("pandoc", "pdftohtml.exe")?);
                    c.args(["-s", "-noframes", "-q", "-enc", "UTF-8"]).arg(input).arg(&out);
                    run(c)?;
                    return must_exist(&out);
                }
                _ => {
                    // txt / docx / md / epub: the text (or, from a scan, the OCR of each page)
                    let text = pdf_text(input, &tmp)?;
                    if fmt == "txt" { std::fs::write(&out, text).map_err(|e| e.to_string())?; return Ok(out.clone()); }
                    let txt = tmp.join("texto.md");
                    std::fs::write(&txt, text).map_err(|e| e.to_string())?;
                    progress("Montando o documento");
                    let mut c = Command::new(exe("pandoc", "pandoc.exe")?);
                    c.arg(&txt).args(["-f", "markdown", "-s", "-o"]).arg(&out);
                    run(c)?;
                    return must_exist(&out);
                }
            }
        }
        // ---- video / audio / subtitles (FFmpeg)
        if VIDEO.contains(&k) || AUDIO.contains(&k) || SUBS.contains(&k) {
            let ff = exe("ffmpeg", "ffmpeg.exe")?;
            let mut c = Command::new(&ff);
            c.args(["-y", "-hide_banner", "-loglevel", "error"]);
            match fmt {
                "gif" => { c.arg("-i").arg(input).args(["-vf", "fps=12,scale=480:-1:flags=lanczos,split[a][b];[a]palettegen[p];[b][p]paletteuse", "-loop", "0"]); }
                "webp" if VIDEO.contains(&k) => { c.arg("-i").arg(input).args(["-vf", "fps=12,scale=480:-1", "-c:v", "libwebp", "-q:v", "70", "-loop", "0", "-an"]); }
                "apng" => { c.arg("-i").arg(input).args(["-vf", "fps=12,scale=480:-1", "-f", "apng", "-plays", "0", "-an"]); }
                "jpg" | "png" if VIDEO.contains(&k) => { c.args(["-ss", "1"]).arg("-i").arg(input).args(["-frames:v", "1"]); }
                _ => { c.arg("-i").arg(input).args(ff_codec(fmt)); }
            }
            c.arg(&out);
            progress(if VIDEO.contains(&k) { "Convertendo o vídeo (pode demorar)" } else { "Convertendo o áudio" });
            let r = run(c);
            // a video shorter than 1 s: the first frame instead
            if r.is_err() && (fmt == "jpg" || fmt == "png") && VIDEO.contains(&k) {
                let mut c = Command::new(&ff); c.args(["-y", "-i"]).arg(input).args(["-frames:v", "1"]).arg(&out); run(c)?;
            } else { r?; }
            return must_exist(&out);
        }
        // ---- MIDI (FluidSynth + the GeneralUser GS sounds; FFmpeg for other than WAV)
        if k == "mid" {
            let wav = if fmt == "wav" { out.clone() } else { tmp.join("som.wav") };
            progress("Tocando o MIDI com os instrumentos");
            let mut c = Command::new(exe("midi", "fluidsynth.exe")?);
            c.args(["-ni", "-q", "-r", "44100", "-F"]).arg(&wav).arg(exe("midi", "GeneralUser-GS.sf2")?).arg(input);
            run(c)?;
            if fmt != "wav" {
                progress("Gravando o áudio");
                let mut c = Command::new(exe("ffmpeg", "ffmpeg.exe")?); c.args(["-y", "-i"]).arg(&wav).args(ff_codec(fmt)).arg(&out); run(c)?;
            }
            return must_exist(&out);
        }
        // ---- documents (Pandoc; LibreOffice for .doc and PDF)
        if PANDOC.contains(&k) || k == "doc" {
            let office_fmt = fmt == "pdf" || fmt == "doc" || k == "doc";
            if k == "doc" && !["docx", "odt", "rtf", "txt", "html", "pdf"].contains(&fmt) {
                // .doc -> .docx (LibreOffice) -> the rest (Pandoc)
                let docx = office(input, "docx", &tmp)?;
                return pandoc(&docx, "docx", fmt, &out);
            }
            if office_fmt && (["docx", "odt", "rtf", "txt", "html", "doc"].contains(&k)) {
                let r = office(input, fmt, &tmp)?;
                std::fs::rename(&r, &out).or_else(|_| std::fs::copy(&r, &out).map(|_| ())).map_err(|e| e.to_string())?;
                return must_exist(&out);
            }
            if fmt == "pdf" {
                // Markdown / LaTeX / RST / EPUB -> .docx (Pandoc) -> PDF (LibreOffice)
                let docx = tmp.join(format!("{stem}.docx"));
                pandoc(input, k, "docx", &docx)?;
                let r = office(&docx, "pdf", &tmp)?;
                std::fs::rename(&r, &out).or_else(|_| std::fs::copy(&r, &out).map(|_| ())).map_err(|e| e.to_string())?;
                return must_exist(&out);
            }
            return pandoc(input, k, fmt, &out);
        }
        // ---- spreadsheets and presentations (LibreOffice; Poppler for slides as images; DuckDB for JSON)
        if SHEETS.contains(&k) || SLIDES.contains(&k) || ((k == "csv" || k == "tsv") && ["xlsx", "ods", "xls", "pdf", "html"].contains(&fmt)) {
            if fmt == "json" {
                let csv = office(input, "csv", &tmp)?;
                return table(&csv, "csv", "json", &out);
            }
            if SLIDES.contains(&k) && (fmt == "png" || fmt == "jpg") {
                let pdf = office(input, "pdf", &tmp)?;
                let d = free_dir(out_dir, &format!("{stem} (slides)"));
                std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
                progress("Gerando uma imagem por slide");
                let mut c = Command::new(exe("pandoc", "pdftoppm.exe")?);
                c.args(["-r", "150", if fmt == "jpg" { "-jpeg" } else { "-png" }]).arg(&pdf).arg(d.join("slide"));
                run(c)?;
                return Ok(d);
            }
            let r = office(input, fmt, &tmp)?;
            std::fs::rename(&r, &out).or_else(|_| std::fs::copy(&r, &out).map(|_| ())).map_err(|e| e.to_string())?;
            return must_exist(&out);
        }
        // ---- data (yq for JSON / YAML / XML / TOML; DuckDB and SQLite for tables)
        if TREE.contains(&k) && TREE.contains(&fmt) {
            progress("Convertendo os dados");
            let mut c = Command::new(exe("data", "yq.exe")?);
            c.args(["-p", k, "-o", fmt, "."]).arg(input);
            let bytes = run(c)?;
            std::fs::write(&out, bytes).map_err(|e| e.to_string())?;
            return must_exist(&out);
        }
        if TABLE.contains(&k) {
            return table(input, k, fmt, &out);
        }
        // ---- 3D (Assimp) and CAD (FreeCAD)
        if MESH.contains(&k) && MESH.contains(&fmt) {
            let id = match fmt { "gltf" => "gltf2", "glb" => "glb2", "dae" => "collada", f => f };
            progress("Convertendo o modelo 3D");
            let mut c = Command::new(exe("assimp", "assimp.exe")?);
            c.arg("export").arg(input).arg(&out).arg(format!("-f{id}"));
            run(c)?;
            return must_exist(&out);
        }
        if CAD.contains(&k) || ((k == "stl" || k == "obj") && CAD.contains(&fmt)) {
            progress("Abrindo o modelo no FreeCAD (pode demorar)");
            let script = tmp.join("hawk_cad.py");
            std::fs::write(&script, CAD_SCRIPT).map_err(|e| e.to_string())?;
            let mut c = Command::new(exe("freecad", "freecadcmd.exe")?);
            c.arg(&script).env("HAWK_IN", input).env("HAWK_OUT", &out);
            run(c)?;
            return must_exist(&out);
        }
        Err("esse formato não está disponível para este arquivo".into())
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    if result.is_err() { let _ = std::fs::remove_file(&out); }
    result
}

/// FreeCAD, without its window: reads STEP / IGES / BREP (or a mesh) and writes the chosen format
const CAD_SCRIPT: &str = r#"
import os, FreeCAD, Part, Mesh, MeshPart
src, dst = os.environ["HAWK_IN"], os.environ["HAWK_OUT"]
ext_in, ext_out = src.rsplit(".", 1)[-1].lower(), dst.rsplit(".", 1)[-1].lower()
if ext_in in ("stl", "obj"):
    m = Mesh.Mesh(src)
    shape = Part.Shape()
    shape.makeShapeFromMesh(m.Topology, 0.05)
    try:
        shape = Part.makeSolid(shape.removeSplitter())
    except Exception:
        pass
else:
    shape = Part.read(src)
if ext_out in ("step", "stp"):
    shape.exportStep(dst)
elif ext_out in ("iges", "igs"):
    shape.exportIges(dst)
elif ext_out in ("brep", "brp"):
    shape.exportBrep(dst)
else:
    mesh = MeshPart.meshFromShape(Shape=shape, LinearDeflection=0.1, AngularDeflection=0.5, Relative=False)
    mesh.write(dst)
"#;

/// LibreOffice without a window: the converted file (in `tmp`); a profile of its own, so it never collides with
/// a LibreOffice the user has open, and never shows its first-run screens
fn office(input: &Path, fmt: &str, tmp: &Path) -> Result<PathBuf, String> {
    let filter = match fmt {
        "txt" => "txt:Text (encoded):UTF8",
        "csv" => "csv:Text - txt - csv (StarCalc):44,34,76",
        "tsv" => "csv:Text - txt - csv (StarCalc):9,34,76",
        "html" => "html",
        f => f,
    };
    let profile = eng::root().join("office").join("perfil");
    let url = format!("file:///{}", profile.display().to_string().replace('\\', "/").trim_start_matches('/'));
    let outdir = tmp.join(format!("office-{}", core::now_ms()));
    std::fs::create_dir_all(&outdir).map_err(|e| e.to_string())?;
    progress("Abrindo no LibreOffice (pode demorar na primeira vez)");
    let mut c = Command::new(exe("office", "soffice.com")?);
    c.arg(format!("-env:UserInstallation={url}")).args(["--headless", "--norestore", "--nolockcheck", "--convert-to", filter, "--outdir"]).arg(&outdir).arg(input);
    run(c)?;
    let want = if fmt == "tsv" { "csv" } else if fmt == "txt" { "txt" } else { fmt };
    let made = std::fs::read_dir(&outdir).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).find(|p| ext_of(p) == want)
        .ok_or("o LibreOffice não gerou o arquivo")?;
    if fmt == "tsv" { let t = made.with_extension("tsv"); std::fs::rename(&made, &t).map_err(|e| e.to_string())?; return Ok(t); }
    Ok(made)
}

/// Pandoc: Markdown for plain text, standalone documents, the text-only writer for .txt
fn pandoc(input: &Path, from: &str, to: &str, out: &Path) -> Result<PathBuf, String> {
    progress("Convertendo o documento");
    let reader = match from { "txt" | "md" => "markdown", "tex" => "latex", f => f };
    let writer = match to { "txt" => "plain", "md" => "gfm", "tex" => "latex", t => t };
    let mut c = Command::new(exe("pandoc", "pandoc.exe")?);
    c.arg(input).args(["-f", reader, "-t", writer, "-s", "-o"]).arg(out);
    if let Some(dir) = input.parent() { c.arg("--resource-path").arg(dir); }
    run(c)?;
    must_exist(out)
}

/// tables: CSV / TSV / JSON / Parquet with DuckDB; SQLite through the sqlite3 tool (DuckDB would need an
/// extension downloaded from the internet for it)
fn table(input: &Path, from: &str, to: &str, out: &Path) -> Result<PathBuf, String> {
    let duck = exe("data", "duckdb.exe")?;
    let sq = |p: &Path| p.display().to_string().replace('\'', "''");
    let tmp = work_dir();
    let r = (|| -> Result<PathBuf, String> {
        // SQLite in: its first table to CSV first
        let (src, from) = if from == "sqlite" {
            let sqlite = exe("data", "sqlite3.exe")?;
            let mut c = Command::new(&sqlite);
            c.arg(input).arg("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY rowid LIMIT 1;");
            let name = String::from_utf8_lossy(&run(c)?).trim().to_string();
            if name.is_empty() { return Err("o banco não tem tabelas".into()); }
            let csv = tmp.join("tabela.csv");
            let mut c = Command::new(&sqlite);
            c.args(["-header", "-csv"]).arg(input).arg(format!("SELECT * FROM \"{}\";", name.replace('"', "\"\"")));
            std::fs::write(&csv, run(c)?).map_err(|e| e.to_string())?;
            (csv, "csv")
        } else { (input.to_path_buf(), from) };
        let read = match from {
            "csv" => format!("read_csv_auto('{}')", sq(&src)),
            "tsv" => format!("read_csv_auto('{}', delim='\\t')", sq(&src)),
            "json" => format!("read_json_auto('{}')", sq(&src)),
            "parquet" => format!("read_parquet('{}')", sq(&src)),
            _ => return Err("esse formato não está disponível para este arquivo".into()),
        };
        progress("Convertendo a tabela");
        match to {
            "csv" | "tsv" | "json" | "parquet" => {
                let opts = match to { "csv" => "FORMAT CSV, HEADER", "tsv" => "FORMAT CSV, HEADER, DELIMITER '\\t'", "json" => "FORMAT JSON, ARRAY true", _ => "FORMAT PARQUET" };
                let mut c = Command::new(&duck);
                c.arg("-c").arg(format!("COPY (SELECT * FROM {read}) TO '{}' ({opts});", sq(out)));
                run(c)?;
            }
            "sql" => {
                let mut c = Command::new(&duck);
                c.args(["-cmd", ".mode insert dados", "-c"]).arg(format!("SELECT * FROM {read};"));
                std::fs::write(out, run(c)?).map_err(|e| e.to_string())?;
            }
            "sqlite" => {
                // DuckDB -> CSV -> sqlite3 .import
                let csv = tmp.join("dados.csv");
                let mut c = Command::new(&duck);
                c.arg("-c").arg(format!("COPY (SELECT * FROM {read}) TO '{}' (FORMAT CSV, HEADER);", sq(&csv)));
                run(c)?;
                let mut c = Command::new(exe("data", "sqlite3.exe")?);
                c.arg(out).arg(format!(".import --csv '{}' dados", csv.display()));
                run(c)?;
            }
            _ => return Err("esse formato não está disponível para este arquivo".into()),
        }
        must_exist(out)
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    r
}

fn pdf_pages(input: &Path) -> Result<u32, String> {
    let mut c = Command::new(exe("pandoc", "pdfinfo.exe")?);
    c.arg(input);
    let info = String::from_utf8_lossy(&run(c)?).to_string();
    Ok(info.lines().find_map(|l| l.strip_prefix("Pages:")).and_then(|n| n.trim().parse().ok()).unwrap_or(1).max(1))
}

/// a PDF's text; a scan (no text in it) is read page by page with Windows' OCR
fn pdf_text(input: &Path, tmp: &Path) -> Result<String, String> {
    progress("Lendo o texto do PDF");
    let txt = tmp.join("texto.txt");
    let mut c = Command::new(exe("pandoc", "pdftotext.exe")?);
    c.args(["-layout", "-enc", "UTF-8"]).arg(input).arg(&txt);
    run(c)?;
    let text = std::fs::read_to_string(&txt).unwrap_or_default();
    if text.chars().filter(|c| c.is_alphanumeric()).count() > 20 { return Ok(text); }
    progress("O PDF é uma imagem: lendo o texto de cada página");
    let mut c = Command::new(exe("pandoc", "pdftoppm.exe")?);
    c.args(["-r", "200", "-png"]).arg(input).arg(tmp.join("ocr"));
    run(c)?;
    let mut pages: Vec<PathBuf> = std::fs::read_dir(tmp).map_err(|e| e.to_string())?.flatten().map(|e| e.path())
        .filter(|p| p.file_name().map_or(false, |n| n.to_string_lossy().starts_with("ocr")) && ext_of(p) == "png").collect();
    pages.sort();
    let mut all = Vec::new();
    for (i, p) in pages.iter().enumerate() {
        progress(&format!("Lendo a página {} de {}", i + 1, pages.len()));
        all.push(crate::ocr::ocr_file(p)?);
    }
    Ok(all.join("\n\n"))
}

/// "conv-convert": starts converting; "conv-progress" while it runs, "conv-done" { ok, path, folder, error }
pub fn convert(path: &str, fmt: &str) -> Value {
    let Some(dir) = crate::conv::folder() else { return json!({ "ok": false, "error": "Escolha a pasta dos arquivos convertidos em Ajustes > Sistema." }) };
    let input = PathBuf::from(path);
    if !input.is_file() { return json!({ "ok": false, "error": "O arquivo não foi encontrado." }); }
    let kind = identify(&input);
    let Some((_, _, engines)) = targets(&kind).into_iter().find(|(f, _, _)| f == fmt) else {
        return json!({ "ok": false, "error": "Esse formato não está disponível para este arquivo." });
    };
    if let Some(m) = engines.iter().find(|e| !eng::ready(e)) {
        return json!({ "ok": false, "missing": m, "error": format!("Falta a extensão {}.", eng::engine(m).map(|e| e.name).unwrap_or(m)) });
    }
    if BUSY.swap(true, Ordering::SeqCst) { return json!({ "ok": false, "error": "Já tem uma conversão em andamento." }); }
    let fmt = fmt.to_string();
    std::thread::spawn(move || {
        let dir = PathBuf::from(dir);
        let _ = std::fs::create_dir_all(&dir);
        progress("Começando");
        let r = convert_now(&input, &kind, &fmt, &dir);
        BUSY.store(false, Ordering::SeqCst);
        match r {
            Ok(p) => emit("conv-done", json!({ "ok": true, "path": p, "isDir": p.is_dir(), "name": p.file_name().map(|n| n.to_string_lossy().to_string()) })),
            Err(e) => {
                core::log_launch(&format!("conversão {kind} -> {fmt}: {e}"));
                emit("conv-done", json!({ "ok": false, "error": e }));
            }
        }
    });
    json!({ "ok": true })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn kind_of(name: &str, bytes: &[u8]) -> String {
        let dir = std::env::temp_dir().join(format!("hawk-conv-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        identify(&p)
    }
    #[test]
    fn by_content_not_by_name() {
        // a WebP renamed .jpg is still WebP; a program renamed .png is blocked
        assert_eq!(kind_of("foto.jpg", b"RIFF\x10\x00\x00\x00WEBPVP8 "), "webp");
        assert_eq!(kind_of("foto.png", b"MZ\x90\x00"), "blocked");
        assert_eq!(kind_of("a.png", b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR"), "png");
        assert_eq!(kind_of("a.bin", b"\xFF\xD8\xFF\xE0\x00\x10JFIF"), "jpg");
        assert_eq!(kind_of("a.mp4", b"\x00\x00\x00\x18ftypheic\x00\x00\x00\x00mif1heic"), "heic");
        assert_eq!(kind_of("a.dat", b"\x00\x00\x00\x20ftypisom\x00\x00\x02\x00isomiso2avc1mp41"), "mp4");
        assert_eq!(kind_of("a.pdf.txt", b"%PDF-1.7\n"), "pdf");
        assert_eq!(kind_of("x.zip", b"PK\x03\x04\x14\x00\x00\x00\x08\x00[Content_Types].xml....word/document.xml"), "docx");
        assert_eq!(kind_of("x.msi", b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1"), "blocked");
    }
    #[test]
    fn text_formats() {
        assert_eq!(kind_of("t.txt", b"<svg xmlns='http://www.w3.org/2000/svg'></svg>"), "svg");
        assert_eq!(kind_of("d", b"{\"a\": [1, 2]}"), "json");
        assert_eq!(kind_of("d", b"nome,idade\nana,3\nbia,4\n"), "csv");
        assert_eq!(kind_of("d.md", b"# Titulo\n\ntexto"), "md");
        assert_eq!(kind_of("m.step", b"ISO-10303-21;\nHEADER;"), "step");
        assert_eq!(kind_of("s", b"1\n00:00:01,000 --> 00:00:02,000\noi\n"), "srt");
    }
    #[test]
    fn bridges() {
        let fmts = |k: &str| targets(k).into_iter().map(|(f, _, _)| f).collect::<Vec<_>>();
        assert!(fmts("mp4").contains(&"mp3".to_string()) && fmts("mp4").contains(&"gif".to_string()));
        assert!(fmts("pdf").contains(&"png".to_string()) && fmts("docx").contains(&"pdf".to_string()));
        assert!(!fmts("png").contains(&"png".to_string()));
    }
}
