use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::body::Body;
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::Response;
use futures_util::StreamExt;
use rand::RngCore;
use serde::Serialize;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt, SeekFrom};
use tokio::sync::{mpsc, oneshot, Semaphore};
use tokio_util::io::ReaderStream;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use super::dialog;
use super::mod_state;

static XFER_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();

fn xfer_client() -> &'static reqwest::Client {
    XFER_CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(4))
            .no_proxy()
            .build()
            .expect("reqwest xfer client")
    })
}

const MAX_CONCURRENT_XFERS: usize = 3;
const PROGRESS_INTERVAL_MS: u128 = 125; // max 8 emissions/sec per transfer
const THUMB_CACHE_MAX_BYTES: u64 = 200 * 1024 * 1024;
const ZIP64_THRESHOLD_BYTES: u64 = 3_500_000_000;
const PHONE_ROOT: &str = "/storage/emulated/0";

static LAST_SPEED_BPS: AtomicU64 = AtomicU64::new(0);

pub fn last_speed_bps() -> u64 {
    LAST_SPEED_BPS.load(Ordering::Relaxed)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XferKind {
    UserDownload,
    UserZipDownload,
    ZipStream,
    UserUpload,
    ThumbCache,
    AppIconCache,
    MediaCache,
    DragTemp,
}

pub struct XferEntry {
    pub id: String,
    pub kind: XferKind,
    pub name: String,
    pub phone_path: String,
    pub local_path: PathBuf,
    pub total: AtomicU64,
    pub done: AtomicU64,
    pub canceled: AtomicBool,
    pub emit_progress: bool,
    pub finished_notify: Mutex<Option<oneshot::Sender<Result<PathBuf, String>>>>,
    pub zip_chunk_tx: Mutex<Option<mpsc::Sender<bytes::Bytes>>>,
}

#[derive(Clone, Serialize)]
pub struct TransferEventPayload {
    pub id: String,
    pub dir: &'static str,
    pub name: String,
    pub done: u64,
    pub total: u64,
    pub speed: u64,
    pub state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

struct TransferRegistry {
    entries: Mutex<HashMap<String, Arc<XferEntry>>>,
    semaphore: Arc<Semaphore>,
    media_inflight: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

static REGISTRY: OnceLock<TransferRegistry> = OnceLock::new();

fn registry() -> &'static TransferRegistry {
    REGISTRY.get_or_init(|| TransferRegistry {
        entries: Mutex::new(HashMap::new()),
        semaphore: Arc::new(Semaphore::new(MAX_CONCURRENT_XFERS)),
        media_inflight: Mutex::new(HashMap::new()),
    })
}

fn new_entry(
    id: String,
    kind: XferKind,
    name: String,
    phone_path: String,
    local_path: PathBuf,
    total: u64,
    emit_progress: bool,
    done_tx: Option<oneshot::Sender<Result<PathBuf, String>>>,
) -> Arc<XferEntry> {
    Arc::new(XferEntry {
        id,
        kind,
        name,
        phone_path,
        local_path,
        total: AtomicU64::new(total),
        done: AtomicU64::new(0),
        canceled: AtomicBool::new(false),
        emit_progress,
        finished_notify: Mutex::new(done_tx),
        zip_chunk_tx: Mutex::new(None),
    })
}

pub fn random_xfer_id() -> String {
    let mut b = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn is_valid_phone_path(path: &str) -> bool {
    let trimmed = path.trim();
    if !trimmed.starts_with(PHONE_ROOT) {
        return false;
    }
    let after = &trimmed[PHONE_ROOT.len()..];
    if !after.is_empty() && !after.starts_with('/') {
        return false;
    }
    for seg in trimmed.split('/') {
        if seg == ".." {
            return false;
        }
    }
    !trimmed.contains('\0') && !trimmed.contains('\\')
}

pub fn sanitize_file_name(name: &str) -> String {
    let base = name.rsplit('/').next().unwrap_or(name).trim();
    let cleaned: String = base
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim_matches(|c| c == '.' || c == ' ');
    if trimmed.is_empty() {
        "arquivo".to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn unique_local_path(dir: &Path, desired_name: &str) -> PathBuf {
    let safe_name = sanitize_file_name(desired_name);
    let candidate = dir.join(&safe_name);
    if !candidate.exists() {
        return candidate;
    }

    let (stem, ext) = split_name_ext(&safe_name);
    for idx in 2..10000 {
        let next_name = if ext.is_empty() {
            format!("{stem} ({idx})")
        } else {
            format!("{stem} ({idx}).{ext}")
        };
        let p = dir.join(next_name);
        if !p.exists() {
            return p;
        }
    }
    dir.join(format!("{safe_name}_{}", random_xfer_id()))
}

fn split_name_ext(name: &str) -> (&str, &str) {
    if let Some(dot) = name.rfind('.') {
        if dot > 0 && dot + 1 < name.len() {
            return (&name[..dot], &name[dot + 1..]);
        }
    }
    (name, "")
}

fn format_today_label() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // Shift by -3h for BRT default display when local tz isn't queried
    let days = ((secs.saturating_sub(3 * 3600)) / 86400) as i64;
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    format!("{d:02}-{m:02}-{year:04}")
}

pub fn cache_base_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::core::home().join("AppData").join("Local"));
    base.join("Hawk").join("phone-cache")
}

pub fn thumbs_cache_dir() -> PathBuf {
    let d = cache_base_dir().join("thumbs");
    let _ = std::fs::create_dir_all(&d);
    d
}

pub fn icons_cache_dir() -> PathBuf {
    let d = cache_base_dir().join("icons");
    let _ = std::fs::create_dir_all(&d);
    d
}

pub fn media_cache_dir() -> PathBuf {
    let d = cache_base_dir().join("media");
    let _ = std::fs::create_dir_all(&d);
    d
}

pub fn drag_temp_dir() -> PathBuf {
    let d = cache_base_dir().join("drag-tmp");
    let _ = std::fs::create_dir_all(&d);
    d
}

fn hash_key(path: &str, mtime: Option<u64>) -> String {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut hasher);
    mtime.unwrap_or(0).hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

pub fn emit_transfer_event(entry: &XferEntry, state: &'static str, speed: u64, error: Option<String>) {
    if speed > 0 {
        LAST_SPEED_BPS.store(speed, Ordering::Relaxed);
    }
    if !entry.emit_progress {
        return;
    }
    let dir = match entry.kind {
        XferKind::UserUpload => "up",
        _ => "down",
    };
    let path_str = if state == "done" && dir == "down" {
        Some(entry.local_path.to_string_lossy().to_string())
    } else {
        None
    };
    crate::core::emit(
        "phone-transfer",
        TransferEventPayload {
            id: entry.id.clone(),
            dir,
            name: entry.name.clone(),
            done: entry.done.load(Ordering::Relaxed),
            total: entry.total.load(Ordering::Relaxed),
            speed,
            state,
            path: path_str,
            error,
        },
    );
}

pub fn cancel_transfer(id: &str) {
    let entry_opt = {
        let mut map = registry().entries.lock().unwrap_or_else(|e| e.into_inner());
        map.remove(id)
    };
    if let Some(entry) = entry_opt {
        entry.canceled.store(true, Ordering::SeqCst);
        if entry.kind == XferKind::ZipStream {
            let _ = entry.zip_chunk_tx.lock().unwrap_or_else(|e| e.into_inner()).take();
        } else if entry.kind != XferKind::UserUpload && !entry.local_path.as_os_str().is_empty() {
            let _ = std::fs::remove_file(&entry.local_path);
        }
        if let Some(tx) = entry
            .finished_notify
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            let _ = tx.send(Err("Transferência cancelada".to_string()));
        }
        emit_transfer_event(&entry, "canceled", 0, None);
    }
}

pub fn cancel_all_transfers(reason: &str) {
    let all: Vec<Arc<XferEntry>> = {
        let mut map = registry().entries.lock().unwrap_or_else(|e| e.into_inner());
        map.drain().map(|(_, v)| v).collect()
    };
    for entry in all {
        entry.canceled.store(true, Ordering::SeqCst);
        if entry.kind == XferKind::ZipStream {
            let _ = entry.zip_chunk_tx.lock().unwrap_or_else(|e| e.into_inner()).take();
        } else if entry.kind != XferKind::UserUpload && !entry.local_path.as_os_str().is_empty() {
            let _ = std::fs::remove_file(&entry.local_path);
        }
        if let Some(tx) = entry
            .finished_notify
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            let _ = tx.send(Err(reason.to_string()));
        }
        emit_transfer_event(&entry, "error", 0, Some(reason.to_string()));
    }
}

fn register_entry(entry: Arc<XferEntry>) {
    let mut map = registry().entries.lock().unwrap_or_else(|e| e.into_inner());
    map.insert(entry.id.clone(), entry);
}

fn remove_entry(id: &str) -> Option<Arc<XferEntry>> {
    let mut map = registry().entries.lock().unwrap_or_else(|e| e.into_inner());
    map.remove(id)
}

#[derive(Clone, Debug)]
struct RemoteFileItem {
    phone_path: String,
    rel_path: String, // forward-slash relative path inside selection
    rel_dir: PathBuf,
    file_name: String,
    size: u64,
    from_dir: bool,
}

async fn resolve_via_list_tree(paths: &[String]) -> Result<Vec<RemoteFileItem>, String> {
    if let Ok(val) = mod_state::send_ws_command(
        "listTree",
        json!({ "paths": paths }),
        Duration::from_secs(120),
    )
    .await
    {
        if let Some(arr) = val.as_array() {
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
                let Some(phone_path) = item.get("path").and_then(|v| v.as_str()) else {
                    continue;
                };
                if !is_valid_phone_path(phone_path) {
                    continue;
                }
                let raw_rel = item
                    .get("rel")
                    .and_then(|v| v.as_str())
                    .unwrap_or_else(|| phone_path.rsplit('/').next().unwrap_or("arquivo"));
                let clean_rel = sanitize_rel_path(raw_rel);
                let size = item.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
                let (rel_dir, file_name, from_dir) = if let Some((dir_part, fname)) = clean_rel.rsplit_once('/') {
                    let mut pb = PathBuf::new();
                    for seg in dir_part.split('/').filter(|s| !s.is_empty()) {
                        pb.push(seg);
                    }
                    (pb, fname.to_string(), true)
                } else {
                    (PathBuf::new(), clean_rel.clone(), false)
                };
                out.push(RemoteFileItem {
                    phone_path: phone_path.to_string(),
                    rel_path: clean_rel,
                    rel_dir,
                    file_name,
                    size,
                    from_dir,
                });
            }
            return Ok(out);
        }
    }

    // Fallback to recursive `list`
    resolve_remote_selection_fallback(paths).await
}

fn sanitize_rel_path(raw: &str) -> String {
    let segs: Vec<String> = raw
        .replace('\\', "/")
        .split('/')
        .filter(|s| !s.is_empty() && *s != "." && *s != "..")
        .map(sanitize_file_name)
        .collect();
    if segs.is_empty() {
        "arquivo".to_string()
    } else {
        segs.join("/")
    }
}

async fn resolve_remote_selection_fallback(paths: &[String]) -> Result<Vec<RemoteFileItem>, String> {
    let mut out = Vec::new();
    for raw in paths {
        if !is_valid_phone_path(raw) {
            return Err(format!("Caminho inválido: {raw}"));
        }
        let clean = raw.trim_end_matches('/').to_string();
        let parent = clean.rsplit_once('/').map(|(p, _)| p).unwrap_or(PHONE_ROOT);
        let base_name = clean.rsplit('/').next().unwrap_or("").to_string();

        let parent_path = if parent.is_empty() { PHONE_ROOT } else { parent };
        let list_val = mod_state::send_ws_command(
            "list",
            json!({ "path": parent_path }),
            Duration::from_secs(20),
        )
        .await?;

        let mut matched_dir = false;
        let mut matched_size = 0u64;
        let mut found = false;

        if let Some(arr) = list_val.as_array() {
            for item in arr {
                let item_path = item.get("path").and_then(|v| v.as_str()).unwrap_or("");
                let item_name = item.get("name").and_then(|v| v.as_str()).unwrap_or("");
                if item_path.trim_end_matches('/') == clean || item_name == base_name {
                    found = true;
                    matched_dir = item.get("dir").and_then(|v| v.as_bool()).unwrap_or(false);
                    matched_size = item.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
                    break;
                }
            }
        }

        if !found {
            if let Ok(sub) = mod_state::send_ws_command(
                "list",
                json!({ "path": clean }),
                Duration::from_secs(20),
            )
            .await
            {
                if sub.is_array() {
                    matched_dir = true;
                }
            }
        }

        if matched_dir {
            let folder_root_name = sanitize_file_name(&base_name);
            collect_remote_folder_recursive(&clean, PathBuf::from(&folder_root_name), &mut out)
                .await?;
        } else {
            let safe = sanitize_file_name(&base_name);
            out.push(RemoteFileItem {
                phone_path: clean,
                rel_path: safe.clone(),
                rel_dir: PathBuf::new(),
                file_name: safe,
                size: matched_size,
                from_dir: false,
            });
        }
    }
    Ok(out)
}

async fn collect_remote_folder_recursive(
    phone_dir: &str,
    rel_prefix: PathBuf,
    out: &mut Vec<RemoteFileItem>,
) -> Result<(), String> {
    let mut stack = vec![(phone_dir.to_string(), rel_prefix)];
    while let Some((curr_phone, curr_rel)) = stack.pop() {
        let val = mod_state::send_ws_command(
            "list",
            json!({ "path": curr_phone }),
            Duration::from_secs(20),
        )
        .await?;
        let Some(arr) = val.as_array() else {
            continue;
        };
        for item in arr {
            let name = item.get("name").and_then(|v| v.as_str()).unwrap_or("");
            if name.is_empty() || name == "." || name == ".." {
                continue;
            }
            let path = item
                .get("path")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("{}/{}", curr_phone.trim_end_matches('/'), name));
            if !is_valid_phone_path(&path) {
                continue;
            }
            let is_dir = item.get("dir").and_then(|v| v.as_bool()).unwrap_or(false);
            let size = item.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
            let safe_name = sanitize_file_name(name);
            if is_dir {
                stack.push((path, curr_rel.join(safe_name)));
            } else {
                let rel_slash = format!(
                    "{}/{}",
                    curr_rel.to_string_lossy().replace('\\', "/"),
                    safe_name
                );
                out.push(RemoteFileItem {
                    phone_path: path,
                    rel_path: rel_slash,
                    rel_dir: curr_rel.clone(),
                    file_name: safe_name,
                    size,
                    from_dir: true,
                });
            }
        }
    }
    Ok(())
}

fn is_already_compressed(name: &str) -> bool {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "jpg"
            | "jpeg"
            | "png"
            | "webp"
            | "gif"
            | "heic"
            | "heif"
            | "avif"
            | "mp4"
            | "m4v"
            | "mkv"
            | "mov"
            | "avi"
            | "3gp"
            | "webm"
            | "mp3"
            | "aac"
            | "m4a"
            | "ogg"
            | "oga"
            | "opus"
            | "flac"
            | "zip"
            | "rar"
            | "7z"
            | "gz"
            | "bz2"
            | "xz"
            | "zst"
            | "apk"
            | "apks"
            | "pdf"
            | "docx"
            | "xlsx"
            | "pptx"
    )
}

pub fn queue_downloads(paths: Vec<String>, mode: &str) -> Result<Vec<String>, String> {
    if paths.is_empty() {
        return Err("Nenhum caminho informado para download".to_string());
    }
    for p in &paths {
        if !is_valid_phone_path(p) {
            return Err(format!("Caminho inválido: {p}"));
        }
    }
    if !mod_state::is_phone_connected() {
        return Err("Celular não está conectado".to_string());
    }

    let items = tauri::async_runtime::block_on(resolve_via_list_tree(&paths))?;
    if items.is_empty() {
        return Err("Nenhum arquivo encontrado para baixar".to_string());
    }

    if mode == "zip" {
        let id = queue_zip_download(&paths, items)?;
        return Ok(vec![id]);
    }

    let downloads_root = dialog::downloads_dir();
    let mut ids = Vec::with_capacity(items.len());
    let mut folder_remap: HashMap<String, PathBuf> = HashMap::new();

    for item in items {
        let target_dir = if item.rel_dir.as_os_str().is_empty() {
            downloads_root.clone()
        } else {
            let mut comps = item.rel_dir.components();
            let top = comps
                .next()
                .map(|c| c.as_os_str().to_string_lossy().to_string())
                .unwrap_or_else(|| "Pasta".to_string());
            let rest: PathBuf = comps.collect();
            let mapped_top = folder_remap
                .entry(top.clone())
                .or_insert_with(|| unique_local_path(&downloads_root, &top))
                .clone();
            if rest.as_os_str().is_empty() {
                mapped_top
            } else {
                mapped_top.join(rest)
            }
        };

        let _ = std::fs::create_dir_all(&target_dir);
        let local_path = unique_local_path(&target_dir, &item.file_name);
        let display_name = local_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| item.file_name.clone());

        let xfer_id = random_xfer_id();
        let entry = new_entry(
            xfer_id.clone(),
            XferKind::UserDownload,
            display_name,
            item.phone_path.clone(),
            local_path,
            item.size,
            true,
            None,
        );

        register_entry(entry.clone());
        emit_transfer_event(&entry, "queued", 0, None);
        ids.push(xfer_id.clone());

        let sem = registry().semaphore.clone();
        tauri::async_runtime::spawn(async move {
            let _permit = match sem.acquire_owned().await {
                Ok(p) => p,
                Err(_) => return,
            };
            if entry.canceled.load(Ordering::SeqCst) {
                return;
            }
            emit_transfer_event(&entry, "running", 0, None);

            let cmd_res = mod_state::send_ws_command(
                "send",
                json!({
                    "path": entry.phone_path,
                    "xfer": entry.id,
                }),
                Duration::from_secs(30),
            )
            .await;

            match cmd_res {
                Ok(val) => {
                    let remote_id = remote_xfer_id(&val, &entry.id);
                    if let Err(err) = pull_xfer_to_entry(&entry, &remote_id).await {
                        let _ = remove_entry(&entry.id);
                        let _ = tokio::fs::remove_file(&entry.local_path).await;
                        if !entry.canceled.load(Ordering::SeqCst) {
                            emit_transfer_event(&entry, "error", 0, Some(err));
                        }
                    }
                }
                Err(err) => {
                    let _ = remove_entry(&entry.id);
                    let _ = std::fs::remove_file(&entry.local_path);
                    emit_transfer_event(&entry, "error", 0, Some(err));
                }
            }
        });
    }

    Ok(ids)
}

enum ZipWriterCmd {
    StartFile {
        rel_path: String,
        method: CompressionMethod,
        large_file: bool,
    },
    Chunk(bytes::Bytes),
    FinishZip,
}

fn queue_zip_download(orig_paths: &[String], items: Vec<RemoteFileItem>) -> Result<String, String> {
    let downloads_root = dialog::downloads_dir();
    let zip_base_name = if orig_paths.len() == 1 && items.iter().any(|i| i.from_dir) {
        let folder_name = orig_paths[0]
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or("Pasta");
        format!("{}.zip", sanitize_file_name(folder_name))
    } else {
        format!("Celular {}.zip", format_today_label())
    };

    let zip_local_path = unique_local_path(&downloads_root, &zip_base_name);
    let display_name = zip_local_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or(zip_base_name);

    let total_bytes: u64 = items.iter().map(|i| i.size).sum();
    let zip_id = random_xfer_id();

    let parent_entry = new_entry(
        zip_id.clone(),
        XferKind::UserZipDownload,
        display_name,
        String::new(),
        zip_local_path.clone(),
        total_bytes,
        true,
        None,
    );

    register_entry(parent_entry.clone());
    emit_transfer_event(&parent_entry, "queued", 0, None);

    let sem = registry().semaphore.clone();
    tauri::async_runtime::spawn(async move {
        let _permit = match sem.acquire_owned().await {
            Ok(p) => p,
            Err(_) => return,
        };
        if parent_entry.canceled.load(Ordering::SeqCst) {
            return;
        }
        emit_transfer_event(&parent_entry, "running", 0, None);

        let (writer_tx, mut writer_rx) = mpsc::channel::<ZipWriterCmd>(24);
        let zip_path_for_thread = parent_entry.local_path.clone();
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let cancel_for_thread = cancel_flag.clone();

        let writer_handle = tokio::task::spawn_blocking(move || -> Result<(), String> {
            let file = std::fs::File::create(&zip_path_for_thread)
                .map_err(|e| format!("Erro ao criar arquivo ZIP: {e}"))?;
            let buf = std::io::BufWriter::with_capacity(256 * 1024, file);
            let mut zip = ZipWriter::new(buf);

            while let Some(cmd) = writer_rx.blocking_recv() {
                if cancel_for_thread.load(Ordering::SeqCst) {
                    return Err("Transferência cancelada".to_string());
                }
                match cmd {
                    ZipWriterCmd::StartFile {
                        rel_path,
                        method,
                        large_file,
                    } => {
                        let opts = SimpleFileOptions::default()
                            .compression_method(method)
                            .large_file(large_file);
                        zip.start_file(&rel_path, opts)
                            .map_err(|e| format!("Erro ao iniciar entrada no ZIP: {e}"))?;
                    }
                    ZipWriterCmd::Chunk(bytes) => {
                        zip.write_all(&bytes)
                            .map_err(|e| format!("Erro ao escrever no ZIP: {e}"))?;
                    }
                    ZipWriterCmd::FinishZip => {
                        zip.finish()
                            .map_err(|e| format!("Erro ao finalizar ZIP: {e}"))?;
                        return Ok(());
                    }
                }
            }
            Err("ZIP interrompido".to_string())
        });

        let started = Instant::now();
        let mut last_emit = Instant::now();
        let mut total_done: u64 = 0;
        let use_zip64 = total_bytes > ZIP64_THRESHOLD_BYTES;
        let mut seen_rel = HashMap::<String, usize>::new();

        for item in items {
            if parent_entry.canceled.load(Ordering::SeqCst) {
                cancel_flag.store(true, Ordering::SeqCst);
                drop(writer_tx);
                let _ = writer_handle.await;
                let _ = tokio::fs::remove_file(&parent_entry.local_path).await;
                let _ = remove_entry(&parent_entry.id);
                return;
            }

            // Ensure unique entry name inside ZIP
            let rel_entry_name = {
                let count = seen_rel.entry(item.rel_path.clone()).or_insert(0);
                *count += 1;
                if *count == 1 {
                    item.rel_path.clone()
                } else {
                    let (stem, ext) = split_name_ext(&item.rel_path);
                    if ext.is_empty() {
                        format!("{stem} ({})", *count)
                    } else {
                        format!("{stem} ({}).{ext}", *count)
                    }
                }
            };

            let method = if is_already_compressed(&item.file_name) {
                CompressionMethod::Stored
            } else {
                CompressionMethod::Deflated
            };
            let large_file = use_zip64 || item.size > ZIP64_THRESHOLD_BYTES;

            if writer_tx
                .send(ZipWriterCmd::StartFile {
                    rel_path: rel_entry_name,
                    method,
                    large_file,
                })
                .await
                .is_err()
            {
                break;
            }

            let sub_id = random_xfer_id();
            let (chunk_tx, mut chunk_rx) = mpsc::channel::<bytes::Bytes>(16);
            let sub_entry = new_entry(
                sub_id.clone(),
                XferKind::ZipStream,
                item.file_name.clone(),
                item.phone_path.clone(),
                PathBuf::new(),
                item.size,
                false,
                None,
            );
            *sub_entry.zip_chunk_tx.lock().unwrap_or_else(|e| e.into_inner()) = Some(chunk_tx);
            register_entry(sub_entry.clone());

            let cmd_res = mod_state::send_ws_command(
                "send",
                json!({ "path": item.phone_path, "xfer": sub_id }),
                Duration::from_secs(30),
            )
            .await;

            let remote_sub_id = match cmd_res {
                Ok(val) => remote_xfer_id(&val, &sub_id),
                Err(err) => {
                    let _ = remove_entry(&sub_id);
                    cancel_flag.store(true, Ordering::SeqCst);
                    drop(writer_tx);
                    let _ = writer_handle.await;
                    let _ = tokio::fs::remove_file(&parent_entry.local_path).await;
                    let _ = remove_entry(&parent_entry.id);
                    emit_transfer_event(&parent_entry, "error", 0, Some(err));
                    return;
                }
            };

            let sub_entry_pull = sub_entry.clone();
            let pull_task = tauri::async_runtime::spawn(async move {
                pull_xfer_to_entry(&sub_entry_pull, &remote_sub_id).await
            });

            while let Some(chunk) = chunk_rx.recv().await {
                if parent_entry.canceled.load(Ordering::SeqCst) {
                    sub_entry.canceled.store(true, Ordering::SeqCst);
                    break;
                }
                total_done += chunk.len() as u64;
                parent_entry.done.store(total_done, Ordering::Relaxed);

                if writer_tx.send(ZipWriterCmd::Chunk(chunk)).await.is_err() {
                    break;
                }

                if last_emit.elapsed().as_millis() >= PROGRESS_INTERVAL_MS {
                    let elapsed = started.elapsed().as_secs_f64().max(0.001);
                    let speed = (total_done as f64 / elapsed) as u64;
                    emit_transfer_event(&parent_entry, "running", speed, None);
                    last_emit = Instant::now();
                }
            }

            let sub_res = pull_task.await;
            let _ = remove_entry(&sub_id);
            if parent_entry.canceled.load(Ordering::SeqCst)
                || !matches!(sub_res, Ok(Ok(())))
            {
                let err_msg = match sub_res {
                    Ok(Err(e)) => e,
                    _ => "Falha ao transferir arquivo para o ZIP".to_string(),
                };
                cancel_flag.store(true, Ordering::SeqCst);
                drop(writer_tx);
                let _ = writer_handle.await;
                let _ = tokio::fs::remove_file(&parent_entry.local_path).await;
                let _ = remove_entry(&parent_entry.id);
                if !parent_entry.canceled.load(Ordering::SeqCst) {
                    emit_transfer_event(&parent_entry, "error", 0, Some(err_msg));
                }
                return;
            }
        }

        if parent_entry.canceled.load(Ordering::SeqCst) {
            cancel_flag.store(true, Ordering::SeqCst);
            drop(writer_tx);
            let _ = writer_handle.await;
            let _ = tokio::fs::remove_file(&parent_entry.local_path).await;
            let _ = remove_entry(&parent_entry.id);
            return;
        }

        let _ = writer_tx.send(ZipWriterCmd::FinishZip).await;
        drop(writer_tx);

        match writer_handle.await {
            Ok(Ok(())) => {
                parent_entry
                    .total
                    .store(total_done.max(parent_entry.total.load(Ordering::Relaxed)), Ordering::Relaxed);
                let _ = remove_entry(&parent_entry.id);
                emit_transfer_event(&parent_entry, "done", 0, None);
            }
            Ok(Err(e)) => {
                let _ = tokio::fs::remove_file(&parent_entry.local_path).await;
                let _ = remove_entry(&parent_entry.id);
                if !parent_entry.canceled.load(Ordering::SeqCst) {
                    emit_transfer_event(&parent_entry, "error", 0, Some(e));
                }
            }
            Err(_) => {
                let _ = tokio::fs::remove_file(&parent_entry.local_path).await;
                let _ = remove_entry(&parent_entry.id);
                emit_transfer_event(&parent_entry, "error", 0, Some("Falha interna no ZIP".to_string()));
            }
        }
    });

    Ok(zip_id)
}

pub fn queue_apk_download(package: String, suggested_name: String) -> Result<Vec<String>, String> {
    let pkg = package.trim();
    if pkg.is_empty() || pkg.contains('/') || pkg.contains('\\') || pkg.contains("..") {
        return Err("Nome de pacote inválido".to_string());
    }
    if !mod_state::is_phone_connected() {
        return Err("Celular não está conectado".to_string());
    }

    let downloads_root = dialog::downloads_dir();
    let local_path = unique_local_path(&downloads_root, &suggested_name);
    let display_name = local_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or(suggested_name);

    let xfer_id = random_xfer_id();
    let entry = new_entry(
        xfer_id.clone(),
        XferKind::UserDownload,
        display_name,
        format!("package:{pkg}"),
        local_path,
        0,
        true,
        None,
    );

    register_entry(entry.clone());
    emit_transfer_event(&entry, "queued", 0, None);

    let pkg_owned = pkg.to_string();
    let sem = registry().semaphore.clone();
    tauri::async_runtime::spawn(async move {
        let _permit = match sem.acquire_owned().await {
            Ok(p) => p,
            Err(_) => return,
        };
        if entry.canceled.load(Ordering::SeqCst) {
            return;
        }
        emit_transfer_event(&entry, "running", 0, None);

        let cmd_res = mod_state::send_ws_command(
            "sendApk",
            json!({
                "package": pkg_owned,
                "xferId": entry.id,
                "xfer": entry.id,
            }),
            Duration::from_secs(120),
        )
        .await;

        match cmd_res {
            Ok(val) => {
                let remote_id = remote_xfer_id(&val, &entry.id);
                if let Err(err) = pull_xfer_to_entry(&entry, &remote_id).await {
                    let _ = remove_entry(&entry.id);
                    let _ = tokio::fs::remove_file(&entry.local_path).await;
                    if !entry.canceled.load(Ordering::SeqCst) {
                        emit_transfer_event(&entry, "error", 0, Some(err));
                    }
                }
            }
            Err(err) => {
                let _ = remove_entry(&entry.id);
                let _ = std::fs::remove_file(&entry.local_path);
                emit_transfer_event(&entry, "error", 0, Some(err));
            }
        }
    });

    Ok(vec![xfer_id])
}

#[derive(Clone, Debug)]
struct LocalUploadItem {
    local_path: PathBuf,
    phone_dest_dir: String,
    file_name: String,
    size: u64,
}

fn collect_local_uploads(local_paths: &[PathBuf], dest_dir: &str) -> Result<Vec<LocalUploadItem>, String> {
    let base_dest = dest_dir.trim_end_matches('/');
    if !is_valid_phone_path(base_dest) {
        return Err("Pasta de destino inválida no celular".to_string());
    }
    let mut out = Vec::new();
    for p in local_paths {
        if !p.exists() {
            continue;
        }
        if p.is_file() {
            let meta = std::fs::metadata(p).map_err(|e| format!("Erro ao ler arquivo: {e}"))?;
            let name = p
                .file_name()
                .map(|n| sanitize_file_name(&n.to_string_lossy()))
                .unwrap_or_else(|| "arquivo".to_string());
            out.push(LocalUploadItem {
                local_path: p.clone(),
                phone_dest_dir: base_dest.to_string(),
                file_name: name,
                size: meta.len(),
            });
        } else if p.is_dir() {
            let root_name = p
                .file_name()
                .map(|n| sanitize_file_name(&n.to_string_lossy()))
                .unwrap_or_else(|| "Pasta".to_string());
            let mut stack = vec![(p.clone(), format!("{base_dest}/{root_name}"))];
            while let Some((curr_local, curr_phone_dir)) = stack.pop() {
                let rd = match std::fs::read_dir(&curr_local) {
                    Ok(r) => r,
                    Err(_) => continue,
                };
                for entry in rd.flatten() {
                    let ep = entry.path();
                    let ename = sanitize_file_name(&entry.file_name().to_string_lossy());
                    if ep.is_dir() {
                        stack.push((ep, format!("{curr_phone_dir}/{ename}")));
                    } else if ep.is_file() {
                        if let Ok(m) = entry.metadata() {
                            out.push(LocalUploadItem {
                                local_path: ep,
                                phone_dest_dir: curr_phone_dir.clone(),
                                file_name: ename,
                                size: m.len(),
                            });
                        }
                    }
                }
            }
        }
    }
    Ok(out)
}

pub fn queue_uploads(local_paths: Vec<PathBuf>, dest_dir: &str) -> Result<Vec<String>, String> {
    if !mod_state::is_phone_connected() {
        return Err("Celular não está conectado".to_string());
    }
    let items = collect_local_uploads(&local_paths, dest_dir)?;
    if items.is_empty() {
        return Err("Nenhum arquivo válido selecionado para envio".to_string());
    }

    let mut ids = Vec::with_capacity(items.len());
    for item in items {
        let xfer_id = random_xfer_id();
        let entry = new_entry(
            xfer_id.clone(),
            XferKind::UserUpload,
            item.file_name.clone(),
            item.phone_dest_dir.clone(),
            item.local_path.clone(),
            item.size,
            true,
            None,
        );

        register_entry(entry.clone());
        emit_transfer_event(&entry, "queued", 0, None);
        ids.push(xfer_id.clone());

        let sem = registry().semaphore.clone();
        tauri::async_runtime::spawn(async move {
            let _permit = match sem.acquire_owned().await {
                Ok(p) => p,
                Err(_) => return,
            };
            if entry.canceled.load(Ordering::SeqCst) {
                return;
            }
            emit_transfer_event(&entry, "running", 0, None);

            if entry.phone_path != PHONE_ROOT {
                let _ = mod_state::send_ws_command(
                    "mkdir",
                    json!({ "path": entry.phone_path }),
                    Duration::from_secs(15),
                )
                .await;
            }

            let recv_res = mod_state::send_ws_command(
                "receive",
                json!({
                    "xfer": entry.id,
                    "dest": entry.phone_path,
                    "name": entry.name,
                    "size": entry.total.load(Ordering::Relaxed),
                }),
                Duration::from_secs(30),
            )
            .await;

            match recv_res {
                Ok(val) => {
                    let remote_id = remote_xfer_id(&val, &entry.id);
                    if let Err(err) = push_upload_xfer(&entry, &remote_id).await {
                        let _ = remove_entry(&entry.id);
                        if !entry.canceled.load(Ordering::SeqCst) {
                            emit_transfer_event(&entry, "error", 0, Some(err));
                        }
                    }
                }
                Err(err) => {
                    let _ = remove_entry(&entry.id);
                    if !entry.canceled.load(Ordering::SeqCst) {
                        emit_transfer_event(&entry, "error", 0, Some(err));
                    }
                }
            }
        });
    }

    Ok(ids)
}

pub async fn download_to_temp_for_drag(
    paths: &[String],
    max_total_bytes: u64,
) -> Result<Vec<PathBuf>, String> {
    if !mod_state::is_phone_connected() {
        return Err("Celular não está conectado".to_string());
    }
    let items = resolve_via_list_tree(paths).await?;
    if items.is_empty() {
        return Err("Nenhum arquivo encontrado".to_string());
    }
    let total_bytes: u64 = items.iter().map(|i| i.size).sum();
    if total_bytes > max_total_bytes {
        return Err("Arquivos grandes: use Baixar".to_string());
    }

    let batch_dir = drag_temp_dir().join(random_xfer_id());
    std::fs::create_dir_all(&batch_dir)
        .map_err(|e| format!("Erro ao criar pasta temporária: {e}"))?;

    let mut top_level_outputs: Vec<PathBuf> = Vec::new();

    for item in items {
        let target_dir = if item.rel_dir.as_os_str().is_empty() {
            batch_dir.clone()
        } else {
            let d = batch_dir.join(&item.rel_dir);
            let _ = std::fs::create_dir_all(&d);
            if let Some(first_comp) = item.rel_dir.components().next() {
                let top_p = batch_dir.join(first_comp.as_os_str());
                if !top_level_outputs.contains(&top_p) {
                    top_level_outputs.push(top_p);
                }
            }
            d
        };

        let local_path = unique_local_path(&target_dir, &item.file_name);
        if item.rel_dir.as_os_str().is_empty() {
            top_level_outputs.push(local_path.clone());
        }

        let xfer_id = random_xfer_id();
        let entry = new_entry(
            xfer_id.clone(),
            XferKind::DragTemp,
            item.file_name.clone(),
            item.phone_path.clone(),
            local_path.clone(),
            item.size,
            false,
            None,
        );

        register_entry(entry.clone());
        let val = mod_state::send_ws_command(
            "send",
            json!({ "path": item.phone_path, "xfer": xfer_id }),
            Duration::from_secs(20),
        )
        .await?;

        let remote_id = remote_xfer_id(&val, &entry.id);
        let pull_res = tokio::time::timeout(
            Duration::from_secs(120),
            pull_xfer_to_entry(&entry, &remote_id),
        )
        .await;
        match pull_res {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                let _ = remove_entry(&entry.id);
                return Err(e);
            }
            Err(_) => {
                let _ = remove_entry(&entry.id);
                return Err("Tempo esgotado ao preparar arquivos para arrastar".to_string());
            }
        }
    }

    Ok(top_level_outputs)
}

fn remote_xfer_id(val: &Value, fallback: &str) -> String {
    val.get("xfer")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback)
        .to_string()
}

/// Pulls a file/thumb/icon/APK/zip stream from `GET http://<phone>/xfer/<id>?t=<token>`.
async fn pull_xfer_to_entry(entry: &Arc<XferEntry>, remote_id: &str) -> Result<(), String> {
    let (ip, port, token) = mod_state::active_phone_endpoint()
        .ok_or_else(|| "Celular não está conectado".to_string())?;
    let url = format!(
        "http://{ip}:{port}/xfer/{}?t={}",
        super::server::url_encode(remote_id),
        super::server::url_encode(&token)
    );

    let resp = xfer_client()
        .get(&url)
        .header("X-Hawk-Token", &token)
        .send()
        .await
        .map_err(|e| format!("Falha ao baixar do celular: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("Celular recusou transferência ({})", resp.status()));
    }

    if let Some(cl) = resp.content_length() {
        if cl > 0 {
            entry.total.store(cl, Ordering::Relaxed);
        }
    }

    if entry.kind == XferKind::ZipStream {
        let chunk_tx = entry
            .zip_chunk_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .ok_or_else(|| "Canal de ZIP indisponível".to_string())?;

        let mut stream = resp.bytes_stream();
        while let Some(chunk_res) = stream.next().await {
            if entry.canceled.load(Ordering::SeqCst) {
                let _ = remove_entry(&entry.id);
                return Err("Transferência cancelada".to_string());
            }
            let chunk = chunk_res.map_err(|e| format!("Fluxo interrompido: {e}"))?;
            if chunk_tx.send(chunk).await.is_err() {
                return Err("Escritor ZIP encerrado".to_string());
            }
        }
        drop(chunk_tx);
        let _ = remove_entry(&entry.id);
        return Ok(());
    }

    if let Some(parent) = entry.local_path.parent() {
        let _ = tokio::fs::create_dir_all(parent).await;
    }

    let mut file = tokio::fs::File::create(&entry.local_path)
        .await
        .map_err(|e| format!("Erro ao criar arquivo no PC: {e}"))?;

    let mut stream = resp.bytes_stream();
    let started = Instant::now();
    let mut last_emit = Instant::now();
    let mut written: u64 = 0;

    while let Some(chunk_res) = stream.next().await {
        if entry.canceled.load(Ordering::SeqCst) {
            drop(file);
            let _ = tokio::fs::remove_file(&entry.local_path).await;
            let _ = remove_entry(&entry.id);
            return Err("Transferência cancelada".to_string());
        }

        let chunk = match chunk_res {
            Ok(c) => c,
            Err(e) => {
                drop(file);
                let _ = tokio::fs::remove_file(&entry.local_path).await;
                return Err(format!("Fluxo interrompido: {e}"));
            }
        };

        if let Err(e) = file.write_all(&chunk).await {
            drop(file);
            let _ = tokio::fs::remove_file(&entry.local_path).await;
            return Err(format!("Erro de escrita no disco: {e}"));
        }

        written += chunk.len() as u64;
        entry.done.store(written, Ordering::Relaxed);

        if entry.emit_progress && last_emit.elapsed().as_millis() >= PROGRESS_INTERVAL_MS {
            let elapsed_secs = started.elapsed().as_secs_f64().max(0.001);
            let speed = (written as f64 / elapsed_secs) as u64;
            emit_transfer_event(entry, "running", speed, None);
            last_emit = Instant::now();
        }
    }

    if let Err(e) = file.flush().await {
        drop(file);
        let _ = tokio::fs::remove_file(&entry.local_path).await;
        return Err(format!("Erro ao finalizar arquivo: {e}"));
    }
    drop(file);

    if entry.canceled.load(Ordering::SeqCst) {
        let _ = tokio::fs::remove_file(&entry.local_path).await;
        let _ = remove_entry(&entry.id);
        return Err("Transferência cancelada".to_string());
    }

    let elapsed_secs = started.elapsed().as_secs_f64();
    if entry.emit_progress && written > 64 * 1024 && elapsed_secs > 0.01 {
        LAST_SPEED_BPS.store((written as f64 / elapsed_secs) as u64, Ordering::Relaxed);
    }

    entry
        .total
        .store(written.max(entry.total.load(Ordering::Relaxed)), Ordering::Relaxed);
    let _ = remove_entry(&entry.id);
    emit_transfer_event(entry, "done", 0, None);
    Ok(())
}

/// Pushes a local file to `POST http://<phone>/xfer/<id>?t=<token>` with exact `Content-Length`.
async fn push_upload_xfer(entry: &Arc<XferEntry>, remote_id: &str) -> Result<(), String> {
    let (ip, port, token) = mod_state::active_phone_endpoint()
        .ok_or_else(|| "Celular não está conectado".to_string())?;
    let file = tokio::fs::File::open(&entry.local_path)
        .await
        .map_err(|e| format!("Erro ao abrir arquivo para envio: {e}"))?;
    let meta = file
        .metadata()
        .await
        .map_err(|e| format!("Erro ao ler tamanho do arquivo: {e}"))?;
    let total_size = meta.len();
    entry.total.store(total_size, Ordering::Relaxed);

    let reader_stream = ReaderStream::with_capacity(file, 64 * 1024);
    let started = Instant::now();
    let tracked_stream = async_stream_TrackUpload {
        inner: reader_stream,
        entry: entry.clone(),
        started,
        last_emit: Instant::now(),
        sent_bytes: 0,
    };

    let url = format!(
        "http://{ip}:{port}/xfer/{}?t={}",
        super::server::url_encode(remote_id),
        super::server::url_encode(&token)
    );
    let resp = xfer_client()
        .post(&url)
        .header("X-Hawk-Token", &token)
        .header(reqwest::header::CONTENT_LENGTH, total_size)
        .body(reqwest::Body::wrap_stream(tracked_stream))
        .send()
        .await
        .map_err(|e| format!("Falha ao enviar ao celular: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("Celular recusou recebimento ({})", resp.status()));
    }

    let elapsed_secs = started.elapsed().as_secs_f64();
    if total_size > 64 * 1024 && elapsed_secs > 0.01 {
        LAST_SPEED_BPS.store((total_size as f64 / elapsed_secs) as u64, Ordering::Relaxed);
    }

    let _ = remove_entry(&entry.id);
    if !entry.canceled.load(Ordering::SeqCst) {
        entry.done.store(total_size, Ordering::Relaxed);
        emit_transfer_event(entry, "done", 0, None);
    }
    Ok(())
}

#[allow(non_camel_case_types)]
struct async_stream_TrackUpload<S> {
    inner: S,
    entry: Arc<XferEntry>,
    started: Instant,
    last_emit: Instant,
    sent_bytes: u64,
}

impl<S> futures_util::Stream for async_stream_TrackUpload<S>
where
    S: futures_util::Stream<Item = Result<bytes::Bytes, std::io::Error>> + Unpin,
{
    type Item = Result<bytes::Bytes, std::io::Error>;

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        if self.entry.canceled.load(Ordering::SeqCst) {
            return std::task::Poll::Ready(Some(Err(std::io::Error::new(
                std::io::ErrorKind::Interrupted,
                "Transferência cancelada",
            ))));
        }

        match std::pin::Pin::new(&mut self.inner).poll_next(cx) {
            std::task::Poll::Ready(Some(Ok(bytes))) => {
                self.sent_bytes += bytes.len() as u64;
                self.entry.done.store(self.sent_bytes, Ordering::Relaxed);

                if self.entry.emit_progress
                    && self.last_emit.elapsed().as_millis() >= PROGRESS_INTERVAL_MS
                {
                    let elapsed = self.started.elapsed().as_secs_f64().max(0.001);
                    let speed = (self.sent_bytes as f64 / elapsed) as u64;
                    emit_transfer_event(&self.entry, "running", speed, None);
                    self.last_emit = Instant::now();
                }
                std::task::Poll::Ready(Some(Ok(bytes)))
            }
            std::task::Poll::Ready(Some(Err(e))) => std::task::Poll::Ready(Some(Err(e))),
            std::task::Poll::Ready(None) => {
                if let Some(tx) = self
                    .entry
                    .finished_notify
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .take()
                {
                    let _ = tx.send(Ok(self.entry.local_path.clone()));
                }
                std::task::Poll::Ready(None)
            }
            std::task::Poll::Pending => std::task::Poll::Pending,
        }
    }
}

pub async fn serve_thumb(phone_path: String, mtime: Option<u64>) -> Result<Response, StatusCode> {
    if !is_valid_phone_path(&phone_path) {
        return Err(StatusCode::BAD_REQUEST);
    }

    let key = hash_key(&phone_path, mtime);
    let cache_path = thumbs_cache_dir().join(format!("{key}.jpg"));

    if cache_path.exists() {
        if let Ok(bytes) = tokio::fs::read(&cache_path).await {
            if !bytes.is_empty() {
                return Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, "image/jpeg")
                    .header(header::CACHE_CONTROL, "private, max-age=86400")
                    .body(Body::from(bytes))
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR);
            }
        }
    }

    let xfer_id = random_xfer_id();
    let entry = new_entry(
        xfer_id.clone(),
        XferKind::ThumbCache,
        "thumb.jpg".to_string(),
        phone_path.clone(),
        cache_path.clone(),
        0,
        false,
        None,
    );

    register_entry(entry.clone());

    let cmd_res = mod_state::send_ws_command(
        "thumb",
        json!({ "path": phone_path, "size": 256, "xfer": xfer_id }),
        Duration::from_secs(20),
    )
    .await;

    let Ok(val) = cmd_res else {
        let _ = remove_entry(&xfer_id);
        return Err(StatusCode::BAD_GATEWAY);
    };

    let remote_id = remote_xfer_id(&val, &xfer_id);
    match tokio::time::timeout(
        Duration::from_secs(20),
        pull_xfer_to_entry(&entry, &remote_id),
    )
    .await
    {
        Ok(Ok(())) => {
            let bytes = tokio::fs::read(&cache_path)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            tauri::async_runtime::spawn_blocking(prune_thumb_cache);
            Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, "image/jpeg")
                .header(header::CACHE_CONTROL, "private, max-age=86400")
                .body(Body::from(bytes))
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
        }
        _ => {
            let _ = remove_entry(&xfer_id);
            let _ = tokio::fs::remove_file(&cache_path).await;
            Err(StatusCode::GATEWAY_TIMEOUT)
        }
    }
}

pub async fn serve_app_icon(package: String) -> Result<Response, StatusCode> {
    let clean_pkg = package.trim();
    if clean_pkg.is_empty()
        || clean_pkg.contains('/')
        || clean_pkg.contains('\\')
        || clean_pkg.contains("..")
    {
        return Err(StatusCode::BAD_REQUEST);
    }

    let safe_name = sanitize_file_name(clean_pkg);
    let cache_path = icons_cache_dir().join(format!("{safe_name}.png"));

    if cache_path.exists() {
        if let Ok(bytes) = tokio::fs::read(&cache_path).await {
            if !bytes.is_empty() {
                return Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, "image/png")
                    .header(header::CACHE_CONTROL, "private, max-age=86400")
                    .body(Body::from(bytes))
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR);
            }
        }
    }

    let xfer_id = random_xfer_id();
    let entry = new_entry(
        xfer_id.clone(),
        XferKind::AppIconCache,
        format!("{safe_name}.png"),
        format!("package:{clean_pkg}"),
        cache_path.clone(),
        0,
        false,
        None,
    );

    register_entry(entry.clone());

    let cmd_res = mod_state::send_ws_command(
        "appIcon",
        json!({ "package": clean_pkg, "xfer": xfer_id }),
        Duration::from_secs(20),
    )
    .await;

    let Ok(val) = cmd_res else {
        let _ = remove_entry(&xfer_id);
        return Err(StatusCode::BAD_GATEWAY);
    };

    let remote_id = remote_xfer_id(&val, &xfer_id);
    match tokio::time::timeout(
        Duration::from_secs(20),
        pull_xfer_to_entry(&entry, &remote_id),
    )
    .await
    {
        Ok(Ok(())) => {
            let bytes = tokio::fs::read(&cache_path)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, "image/png")
                .header(header::CACHE_CONTROL, "private, max-age=86400")
                .body(Body::from(bytes))
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
        }
        _ => {
            let _ = remove_entry(&xfer_id);
            let _ = tokio::fs::remove_file(&cache_path).await;
            Err(StatusCode::GATEWAY_TIMEOUT)
        }
    }
}

fn prune_thumb_cache() {
    let dir = thumbs_cache_dir();
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, u64, std::time::SystemTime)> = Vec::new();
    let mut total: u64 = 0;

    for entry in rd.flatten() {
        if let Ok(meta) = entry.metadata() {
            if meta.is_file() {
                let len = meta.len();
                let mtime = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
                total += len;
                files.push((entry.path(), len, mtime));
            }
        }
    }

    if total <= THUMB_CACHE_MAX_BYTES {
        return;
    }

    files.sort_by_key(|(_, _, mtime)| *mtime);
    for (path, len, _) in files {
        if total <= THUMB_CACHE_MAX_BYTES {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(len);
        }
    }
}

pub async fn serve_media(
    phone_path: String,
    mtime: Option<u64>,
    headers: HeaderMap,
) -> Result<Response, StatusCode> {
    if !is_valid_phone_path(&phone_path) {
        return Err(StatusCode::BAD_REQUEST);
    }

    let ext = phone_path
        .rsplit('.')
        .next()
        .unwrap_or("bin")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>();
    let key = hash_key(&phone_path, mtime);
    let cache_path = media_cache_dir().join(format!("{key}.{ext}"));

    let lock = {
        let mut map = registry()
            .media_inflight
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        map.entry(key.clone())
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
            .clone()
    };

    if !cache_path.exists() || std::fs::metadata(&cache_path).map(|m| m.len() == 0).unwrap_or(true)
    {
        let _guard = lock.lock().await;
        if !cache_path.exists()
            || std::fs::metadata(&cache_path)
                .map(|m| m.len() == 0)
                .unwrap_or(true)
        {
            let xfer_id = random_xfer_id();
            let entry = new_entry(
                xfer_id.clone(),
                XferKind::MediaCache,
                sanitize_file_name(&phone_path),
                phone_path.clone(),
                cache_path.clone(),
                0,
                false,
                None,
            );
            register_entry(entry.clone());

            let cmd_res = mod_state::send_ws_command(
                "send",
                json!({ "path": phone_path, "xfer": xfer_id }),
                Duration::from_secs(30),
            )
            .await;

            let Ok(val) = cmd_res else {
                let _ = remove_entry(&xfer_id);
                return Err(StatusCode::BAD_GATEWAY);
            };

            let remote_id = remote_xfer_id(&val, &xfer_id);
            match tokio::time::timeout(
                Duration::from_secs(300),
                pull_xfer_to_entry(&entry, &remote_id),
            )
            .await
            {
                Ok(Ok(())) => {}
                _ => {
                    let _ = remove_entry(&xfer_id);
                    let _ = tokio::fs::remove_file(&cache_path).await;
                    return Err(StatusCode::GATEWAY_TIMEOUT);
                }
            }
        }
    }

    serve_file_with_range(&cache_path, &phone_path, &headers).await
}

async fn serve_file_with_range(
    local_path: &Path,
    phone_path: &str,
    headers: &HeaderMap,
) -> Result<Response, StatusCode> {
    let mut file = tokio::fs::File::open(local_path)
        .await
        .map_err(|_| StatusCode::NOT_FOUND)?;
    let meta = file
        .metadata()
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let total_size = meta.len();
    let mime = guess_mime(phone_path);

    if total_size == 0 {
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, mime)
            .header(header::CONTENT_LENGTH, "0")
            .body(Body::empty())
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR);
    }

    if let Some(range_val) = headers.get(header::RANGE).and_then(|v| v.to_str().ok()) {
        if let Some((start, end)) = parse_byte_range(range_val, total_size) {
            let chunk_len = end - start + 1;
            file.seek(SeekFrom::Start(start))
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            let limited = file.take(chunk_len);
            let stream = ReaderStream::with_capacity(limited, 64 * 1024);

            return Response::builder()
                .status(StatusCode::PARTIAL_CONTENT)
                .header(header::CONTENT_TYPE, mime)
                .header(header::ACCEPT_RANGES, "bytes")
                .header(
                    header::CONTENT_RANGE,
                    format!("bytes {start}-{end}/{total_size}"),
                )
                .header(header::CONTENT_LENGTH, chunk_len.to_string())
                .body(Body::from_stream(stream))
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR);
        } else {
            return Response::builder()
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, format!("bytes */{total_size}"))
                .body(Body::empty())
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR);
        }
    }

    let stream = ReaderStream::with_capacity(file, 64 * 1024);
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, total_size.to_string())
        .body(Body::from_stream(stream))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

fn parse_byte_range(header_str: &str, total: u64) -> Option<(u64, u64)> {
    let s = header_str.strip_prefix("bytes=")?;
    let first_part = s.split(',').next()?.trim();
    let (start_s, end_s) = first_part.split_once('-')?;

    if start_s.is_empty() {
        let suffix: u64 = end_s.parse().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = total.saturating_sub(suffix);
        Some((start, total - 1))
    } else {
        let start: u64 = start_s.parse().ok()?;
        if start >= total {
            return None;
        }
        let end = if end_s.is_empty() {
            total - 1
        } else {
            end_s.parse::<u64>().ok()?.min(total - 1)
        };
        if start <= end {
            Some((start, end))
        } else {
            None
        }
    }
}

pub fn guess_mime(path: &str) -> &'static str {
    let ext = path
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        "heic" | "heif" => "image/heic",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "mov" => "video/quicktime",
        "3gp" => "video/3gpp",
        "mp3" => "audio/mpeg",
        "m4a" | "aac" => "audio/mp4",
        "ogg" | "oga" | "opus" => "audio/ogg",
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        "pdf" => "application/pdf",
        "txt" | "log" | "md" | "json" | "xml" | "csv" => "text/plain; charset=utf-8",
        "apk" => "application/vnd.android.package-archive",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
}
