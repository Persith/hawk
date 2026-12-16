//! Virtual file streaming (`build_local_offer`, chunk/ack queues, transfers UI) and Windows COM
//! `IDataObject` / `IStream` (`CFSTR_FILEDESCRIPTORW` + `CFSTR_FILECONTENTS`) / Linux disk staging.

use crate::kvm::link;
#[cfg(windows)]
use crate::kvm::store;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
#[cfg(windows)]
use std::mem::ManuallyDrop;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant, UNIX_EPOCH};
#[cfg(windows)]
use windows::core::{implement, Error, Result as WinResult, HRESULT, PCWSTR, PWSTR};
#[cfg(windows)]
use windows::Win32::Foundation::{
    BOOL, DV_E_FORMATETC, DV_E_LINDEX, DV_E_TYMED, E_FAIL, E_INVALIDARG, E_NOTIMPL, E_POINTER,
    FILETIME, HGLOBAL, OLE_E_ADVISENOTSUPPORTED, S_FALSE, S_OK,
};
#[cfg(windows)]
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};
#[cfg(windows)]
use windows::Win32::System::Com::{
    CoTaskMemAlloc, IAdviseSink, IDataObject, IDataObject_Impl, IEnumFORMATETC,
    IEnumFORMATETC_Impl, IEnumSTATDATA, ISequentialStream_Impl, IStream, IStream_Impl,
    DATADIR_GET, DVASPECT_CONTENT, FORMATETC, LOCKTYPE, STATFLAG, STATFLAG_NONAME, STATSTG, STGC,
    STGMEDIUM, STGMEDIUM_0, STREAM_SEEK, STREAM_SEEK_CUR, STREAM_SEEK_END, STREAM_SEEK_SET,
    STGTY_STREAM, TYMED_HGLOBAL, TYMED_ISTREAM,
};
#[cfg(windows)]
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
#[cfg(windows)]
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE, GMEM_ZEROINIT,
};
#[cfg(windows)]
use windows::Win32::System::Ole::DROPEFFECT_COPY;
#[cfg(windows)]
use windows::Win32::UI::Shell::{
    FD_ATTRIBUTES, FD_FILESIZE, FD_PROGRESSUI, FD_WRITESTIME, FILEDESCRIPTORW,
    FILEGROUPDESCRIPTORW,
};

const STREAM_CHUNK_SIZE: usize = 64 * 1024; // 64 KB chunks over the low-priority channel
const MAX_TREE_FILES: usize = 4096;
const PROGRESS_THROTTLE_MS: u128 = 125; // At most 8 kvm-transfer events per second
const PULL_WAIT_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VirtualFileEntry {
    pub name: String,
    pub size: u64,
    pub is_dir: bool,
    pub mtime: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferRecord {
    pub id: String,
    pub name: String,
    pub size: u64,
    pub done: u64,
    pub dir: String,   // "out" | "in"
    pub state: String, // "running" | "done" | "error" | "canceled"
}

struct LocalOffer {
    seq: u64,
    items: Vec<(VirtualFileEntry, PathBuf)>,
}

struct InboundBuffer {
    buf: VecDeque<u8>,
    next_offset: u64,
    eof: bool,
    error: Option<String>,
    canceled: bool,
    last_activity: Instant,
}

struct InboundSlot {
    state: Mutex<InboundBuffer>,
    cvar: Condvar,
    last_emit: Mutex<Instant>,
}

static OFFER_SEQ: AtomicU64 = AtomicU64::new(1);
static CURRENT_LOCAL_OFFER: OnceLock<Mutex<Option<LocalOffer>>> = OnceLock::new();
static OUTBOUND_CANCELS: OnceLock<Mutex<HashMap<String, Arc<AtomicBool>>>> = OnceLock::new();
static INBOUND_SLOTS: OnceLock<Mutex<HashMap<String, Arc<InboundSlot>>>> = OnceLock::new();
static RECENT_TRANSFERS: OnceLock<Mutex<Vec<TransferRecord>>> = OnceLock::new();

fn local_offer_mutex() -> &'static Mutex<Option<LocalOffer>> {
    CURRENT_LOCAL_OFFER.get_or_init(|| Mutex::new(None))
}

fn outbound_cancels_mutex() -> &'static Mutex<HashMap<String, Arc<AtomicBool>>> {
    OUTBOUND_CANCELS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn inbound_slots_mutex() -> &'static Mutex<HashMap<String, Arc<InboundSlot>>> {
    INBOUND_SLOTS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn transfers_mutex() -> &'static Mutex<Vec<TransferRecord>> {
    RECENT_TRANSFERS.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn list_transfers() -> Vec<TransferRecord> {
    transfers_mutex().lock().unwrap().clone()
}

pub fn clear_finished_transfers() {
    let mut guard = transfers_mutex().lock().unwrap();
    guard.retain(|t| t.state == "running");
    drop(guard);
    crate::kvm::emit_state();
}

pub fn cancel_all_transfers() {
    let ids: Vec<String> = {
        let g = transfers_mutex().lock().unwrap();
        g.iter()
            .filter(|t| t.state == "running")
            .map(|t| t.id.clone())
            .collect()
    };
    for id in ids {
        cancel_transfer(&id, false);
    }
}

pub fn cancel_transfer(req_id: &str, notify_peer: bool) {
    if let Some(flag) = outbound_cancels_mutex().lock().unwrap().get(req_id) {
        flag.store(true, Ordering::SeqCst);
    }
    if let Some(slot) = inbound_slots_mutex().lock().unwrap().get(req_id).cloned() {
        let mut st = slot.state.lock().unwrap();
        st.canceled = true;
        slot.cvar.notify_all();
    }
    update_transfer_record(req_id, None, None, None, Some("canceled"), true);
    if notify_peer {
        link::send_high_json(&json!({
            "type": "file-cancel",
            "reqId": req_id,
        }));
    }
}

fn update_transfer_record(
    id: &str,
    meta: Option<(&str, u64, &str)>,
    done: Option<u64>,
    state: Option<&str>,
    terminal_state: Option<&str>,
    force_emit: bool,
) {
    let mut emit_rec: Option<TransferRecord> = None;
    {
        let mut list = transfers_mutex().lock().unwrap();
        if let Some(existing) = list.iter_mut().find(|r| r.id == id) {
            if let Some(d) = done {
                existing.done = d;
            }
            if let Some(s) = state {
                existing.state = s.to_string();
            }
            if let Some(ts) = terminal_state {
                existing.state = ts.to_string();
            }
            emit_rec = Some(existing.clone());
        } else if let Some((name, size, dir)) = meta {
            let rec = TransferRecord {
                id: id.to_string(),
                name: name.to_string(),
                size,
                done: done.unwrap_or(0),
                dir: dir.to_string(),
                state: terminal_state.or(state).unwrap_or("running").to_string(),
            };
            list.insert(0, rec.clone());
            if list.len() > 25 {
                list.truncate(25);
            }
            emit_rec = Some(rec);
        }
    }
    if force_emit {
        if let Some(rec) = emit_rec {
            crate::core::emit("kvm-transfer", &rec);
            if rec.state != "running" {
                crate::kvm::emit_state();
            }
        }
    }
}

// Registered clipboard format IDs (Windows)
#[cfg(windows)]
pub fn cf_file_descriptor() -> u16 {
    static ID: OnceLock<u16> = OnceLock::new();
    *ID.get_or_init(|| register_cf("FileGroupDescriptorW\0"))
}

#[cfg(windows)]
pub fn cf_file_contents() -> u16 {
    static ID: OnceLock<u16> = OnceLock::new();
    *ID.get_or_init(|| register_cf("FileContents\0"))
}

#[cfg(windows)]
pub fn cf_preferred_drop_effect() -> u16 {
    static ID: OnceLock<u16> = OnceLock::new();
    *ID.get_or_init(|| register_cf("Preferred DropEffect\0"))
}

#[cfg(windows)]
pub fn cf_hawk_marker() -> u16 {
    static ID: OnceLock<u16> = OnceLock::new();
    *ID.get_or_init(|| register_cf("HawkKvmClipboardMarker\0"))
}

#[cfg(windows)]
fn register_cf(name_nul: &str) -> u16 {
    let wide: Vec<u16> = name_nul.encode_utf16().collect();
    unsafe { RegisterClipboardFormatW(PCWSTR(wide.as_ptr())) as u16 }
}

/// Builds a new local offer from a list of root paths on this PC, expanding directories recursively
/// into relative backslash paths (`Folder\sub\file.txt`). Invalidates any previous local offer.
pub fn build_local_offer(roots: &[PathBuf]) -> Option<(u64, Vec<VirtualFileEntry>)> {
    let mut items: Vec<(VirtualFileEntry, PathBuf)> = Vec::new();
    for root in roots {
        if !root.exists() || items.len() >= MAX_TREE_FILES {
            continue;
        }
        let Some(base_name) = root.file_name().map(|n| sanitize_rel_component(&n.to_string_lossy())) else {
            continue;
        };
        if base_name.is_empty() {
            continue;
        }
        collect_path_recursive(root, &base_name, &mut items);
    }
    if items.is_empty() {
        return None;
    }

    let seq = OFFER_SEQ.fetch_add(1, Ordering::SeqCst);
    let meta: Vec<VirtualFileEntry> = items.iter().map(|(e, _)| e.clone()).collect();
    *local_offer_mutex().lock().unwrap() = Some(LocalOffer { seq, items });
    Some((seq, meta))
}

fn collect_path_recursive(
    real_path: &Path,
    rel_name: &str,
    out: &mut Vec<(VirtualFileEntry, PathBuf)>,
) {
    if out.len() >= MAX_TREE_FILES {
        return;
    }
    let Ok(md) = std::fs::metadata(real_path) else { return };
    let mtime = md
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or_else(crate::core::now_ms);

    if md.is_dir() {
        out.push((
            VirtualFileEntry {
                name: rel_name.to_string(),
                size: 0,
                is_dir: true,
                mtime,
            },
            real_path.to_path_buf(),
        ));
        if let Ok(rd) = std::fs::read_dir(real_path) {
            for entry in rd.flatten() {
                if out.len() >= MAX_TREE_FILES {
                    break;
                }
                let child_name = sanitize_rel_component(&entry.file_name().to_string_lossy());
                if child_name.is_empty() {
                    continue;
                }
                let child_rel = format!("{rel_name}\\{child_name}");
                collect_path_recursive(&entry.path(), &child_rel, out);
            }
        }
    } else if md.is_file() {
        out.push((
            VirtualFileEntry {
                name: rel_name.to_string(),
                size: md.len(),
                is_dir: false,
                mtime,
            },
            real_path.to_path_buf(),
        ));
    }
}

fn sanitize_rel_component(s: &str) -> String {
    let trimmed = s.trim().replace('/', "_").replace('\\', "_");
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        String::new()
    } else {
        trimmed
    }
}

pub fn sanitize_incoming_rel_path(raw: &str) -> Option<String> {
    let mut parts = Vec::new();
    for seg in raw.split(|c| c == '\\' || c == '/') {
        let clean: String = seg
            .trim()
            .chars()
            .filter(|&c| !matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|'))
            .collect();
        if clean.is_empty() || clean == "." || clean == ".." {
            continue;
        }
        parts.push(clean);
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("\\"))
    }
}

/// Handles `file-req { reqId, offerSeq, index, offset }` from the remote PC.
/// Strict security check: only serves indices from the active `CURRENT_LOCAL_OFFER` matching `offerSeq`.
pub fn handle_file_req(msg: &Value) {
    let req_id = msg.get("reqId").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let offer_seq = msg.get("offerSeq").and_then(Value::as_u64).unwrap_or(0);
    let index = msg.get("index").and_then(Value::as_u64).unwrap_or(u64::MAX) as usize;
    let offset = msg.get("offset").and_then(Value::as_u64).unwrap_or(0);
    if req_id.is_empty() {
        return;
    }

    let lookup = {
        let guard = local_offer_mutex().lock().unwrap();
        match guard.as_ref() {
            Some(off) if off.seq == offer_seq => off.items.get(index).cloned(),
            _ => None,
        }
    };

    let Some((meta, real_path)) = lookup else {
        link::send_high_json(&json!({
            "type": "file-err",
            "reqId": req_id,
            "offerSeq": offer_seq,
            "index": index,
            "error": "Oferta de arquivo expirada ou índice inválido.",
        }));
        return;
    };

    if meta.is_dir {
        link::send_high_json(&json!({
            "type": "file-end",
            "reqId": req_id,
            "offerSeq": offer_seq,
            "index": index,
        }));
        return;
    }

    let cancel_flag = Arc::new(AtomicBool::new(false));
    outbound_cancels_mutex()
        .lock()
        .unwrap()
        .insert(req_id.clone(), cancel_flag.clone());

    let display_name = meta
        .name
        .rsplit('\\')
        .next()
        .unwrap_or(&meta.name)
        .to_string();
    update_transfer_record(
        &req_id,
        Some((&display_name, meta.size, "out")),
        Some(offset),
        Some("running"),
        None,
        true,
    );

    std::thread::spawn(move || {
        let mut file = match File::open(&real_path) {
            Ok(f) => f,
            Err(e) => {
                outbound_cancels_mutex().lock().unwrap().remove(&req_id);
                update_transfer_record(&req_id, None, None, None, Some("error"), true);
                link::send_high_json(&json!({
                    "type": "file-err",
                    "reqId": req_id,
                    "offerSeq": offer_seq,
                    "index": index,
                    "error": format!("Erro ao abrir arquivo: {e}"),
                }));
                return;
            }
        };

        if offset > 0 {
            if let Err(e) = file.seek(SeekFrom::Start(offset)) {
                outbound_cancels_mutex().lock().unwrap().remove(&req_id);
                update_transfer_record(&req_id, None, None, None, Some("error"), true);
                link::send_high_json(&json!({
                    "type": "file-err",
                    "reqId": req_id,
                    "offerSeq": offer_seq,
                    "index": index,
                    "error": format!("Erro de seek: {e}"),
                }));
                return;
            }
        }

        let mut cur_offset = offset;
        let mut buf = vec![0u8; STREAM_CHUNK_SIZE];
        let mut last_emit = Instant::now();

        loop {
            if cancel_flag.load(Ordering::SeqCst) || link::active_session().is_none() {
                outbound_cancels_mutex().lock().unwrap().remove(&req_id);
                update_transfer_record(&req_id, None, Some(cur_offset), None, Some("canceled"), true);
                return;
            }

            // Pace reading so the low-priority queue never buffers excessive chunks in RAM
            while link::low_queue_len() > 20 {
                if cancel_flag.load(Ordering::SeqCst) || link::active_session().is_none() {
                    outbound_cancels_mutex().lock().unwrap().remove(&req_id);
                    update_transfer_record(&req_id, None, Some(cur_offset), None, Some("canceled"), true);
                    return;
                }
                std::thread::sleep(Duration::from_millis(8));
            }

            match file.read(&mut buf) {
                Ok(0) => {
                    link::send_low_json(&json!({
                        "type": "file-end",
                        "reqId": req_id,
                        "offerSeq": offer_seq,
                        "index": index,
                    }));
                    outbound_cancels_mutex().lock().unwrap().remove(&req_id);
                    update_transfer_record(&req_id, None, Some(cur_offset), None, Some("done"), true);
                    break;
                }
                Ok(n) => {
                    link::send_file_chunk(&req_id, offer_seq, index, cur_offset, &buf[..n]);
                    cur_offset += n as u64;
                    let should_emit = last_emit.elapsed().as_millis() >= PROGRESS_THROTTLE_MS;
                    if should_emit {
                        last_emit = Instant::now();
                    }
                    update_transfer_record(
                        &req_id,
                        None,
                        Some(cur_offset),
                        Some("running"),
                        None,
                        should_emit,
                    );
                }
                Err(e) => {
                    outbound_cancels_mutex().lock().unwrap().remove(&req_id);
                    update_transfer_record(&req_id, None, Some(cur_offset), None, Some("error"), true);
                    link::send_high_json(&json!({
                        "type": "file-err",
                        "reqId": req_id,
                        "offerSeq": offer_seq,
                        "index": index,
                        "error": format!("Erro de leitura: {e}"),
                    }));
                    break;
                }
            }
        }
    });
}

pub fn handle_file_chunk(hdr: &Value, bytes: &[u8]) {
    let req_id = hdr.get("reqId").and_then(Value::as_str).unwrap_or("");
    if req_id.is_empty() {
        return;
    }
    let Some(slot) = inbound_slots_mutex().lock().unwrap().get(req_id).cloned() else {
        return;
    };
    let mut st = slot.state.lock().unwrap();
    st.buf.extend(bytes);
    st.last_activity = Instant::now();
    slot.cvar.notify_all();
}

pub fn handle_file_end(msg: &Value) {
    let req_id = msg.get("reqId").and_then(Value::as_str).unwrap_or("");
    if let Some(slot) = inbound_slots_mutex().lock().unwrap().get(req_id).cloned() {
        let mut st = slot.state.lock().unwrap();
        st.eof = true;
        st.last_activity = Instant::now();
        slot.cvar.notify_all();
    }
}

pub fn handle_file_err(msg: &Value) {
    let req_id = msg.get("reqId").and_then(Value::as_str).unwrap_or("");
    let err = msg
        .get("error")
        .and_then(Value::as_str)
        .unwrap_or("Falha na transferência remota.")
        .to_string();
    if let Some(slot) = inbound_slots_mutex().lock().unwrap().get(req_id).cloned() {
        let mut st = slot.state.lock().unwrap();
        st.error = Some(err);
        st.last_activity = Instant::now();
        slot.cvar.notify_all();
    }
    update_transfer_record(req_id, None, None, None, Some("error"), true);
}

pub fn handle_file_cancel(msg: &Value) {
    let req_id = msg.get("reqId").and_then(Value::as_str).unwrap_or("");
    if !req_id.is_empty() {
        cancel_transfer(req_id, false);
    }
}

#[cfg(target_os = "linux")]
mod linux_pull {
    use super::*;
    use std::io::Write;

    /// Materializes an incoming virtual file offer from a peer into `dest_dir` on Linux,
    /// returning the top-level local paths created inside `dest_dir`.
    pub fn pull_offer_to_dir(
        offer_seq: u64,
        files: &[VirtualFileEntry],
        dest_dir: &Path,
        avoid_overwrite: bool,
    ) -> Result<Vec<PathBuf>, String> {
        std::fs::create_dir_all(dest_dir).map_err(|e| format!("Falha ao criar pasta: {e}"))?;
        let mut top_names: Vec<String> = Vec::new();
        let mut top_paths: Vec<PathBuf> = Vec::new();

        // When saving into Downloads/Hawk, avoid overwriting an existing file/folder root by renaming root segment.
        let mut root_rename: HashMap<String, String> = HashMap::new();

        for (index, entry) in files.iter().enumerate() {
            let Some(clean_rel) = sanitize_incoming_rel_path(&entry.name) else {
                continue;
            };
            let mut segs: Vec<String> = clean_rel.split('\\').map(|s| s.to_string()).collect();
            if segs.is_empty() {
                continue;
            }
            let orig_root = segs[0].clone();
            let eff_root = if let Some(existing) = root_rename.get(&orig_root) {
                existing.clone()
            } else if avoid_overwrite {
                let unique = unique_name_in_dir(dest_dir, &orig_root);
                root_rename.insert(orig_root.clone(), unique.clone());
                unique
            } else {
                orig_root.clone()
            };
            segs[0] = eff_root.clone();

            let mut target = dest_dir.to_path_buf();
            for s in &segs {
                target.push(s);
            }
            if !top_names.contains(&eff_root) {
                top_names.push(eff_root.clone());
                top_paths.push(dest_dir.join(&eff_root));
            }

            if entry.is_dir {
                std::fs::create_dir_all(&target).map_err(|e| format!("Falha ao criar subpasta: {e}"))?;
                continue;
            }
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent).map_err(|e| format!("Falha ao criar pasta destino: {e}"))?;
            }

            let req_id = format!("in_{offer_seq}_{index}_{}", crate::core::now_ms());
            let slot = Arc::new(InboundSlot {
                state: Mutex::new(InboundBuffer {
                    buf: VecDeque::new(),
                    next_offset: 0,
                    eof: false,
                    error: None,
                    canceled: false,
                    last_activity: Instant::now(),
                }),
                cvar: Condvar::new(),
                last_emit: Mutex::new(Instant::now() - Duration::from_secs(1)),
            });
            inbound_slots_mutex().lock().unwrap().insert(req_id.clone(), slot.clone());

            let display_name = segs.last().cloned().unwrap_or_else(|| "arquivo".to_string());
            update_transfer_record(
                &req_id,
                Some((&display_name, entry.size, "in")),
                Some(0),
                Some("running"),
                None,
                true,
            );

            link::send_high_json(&json!({
                "type": "file-req",
                "reqId": req_id,
                "offerSeq": offer_seq,
                "index": index,
                "offset": 0,
            }));

            let mut out_file = match File::create(&target) {
                Ok(f) => f,
                Err(e) => {
                    inbound_slots_mutex().lock().unwrap().remove(&req_id);
                    update_transfer_record(&req_id, None, None, None, Some("error"), true);
                    return Err(format!("Falha ao criar arquivo local: {e}"));
                }
            };

            let mut written: u64 = 0;
            let mut transfer_err: Option<String> = None;
            loop {
                let mut st = slot.state.lock().unwrap();
                while st.buf.is_empty() && !st.eof && st.error.is_none() && !st.canceled {
                    let wait_for = PULL_WAIT_TIMEOUT.saturating_sub(st.last_activity.elapsed());
                    if wait_for.is_zero() {
                        st.error = Some("Tempo esgotado recebendo arquivo.".to_string());
                        break;
                    }
                    let (new_st, _) = slot.cvar.wait_timeout(st, wait_for).unwrap();
                    st = new_st;
                }

                if st.canceled {
                    transfer_err = Some("Transferência cancelada.".to_string());
                    break;
                }
                if let Some(ref e) = st.error {
                    transfer_err = Some(e.clone());
                    break;
                }

                if !st.buf.is_empty() {
                    let drained: Vec<u8> = st.buf.drain(..).collect();
                    st.next_offset += drained.len() as u64;
                    let total_done = st.next_offset;
                    drop(st);

                    if let Err(e) = out_file.write_all(&drained) {
                        transfer_err = Some(format!("Erro de escrita: {e}"));
                        break;
                    }
                    written = total_done;
                    let mut last_e = slot.last_emit.lock().unwrap();
                    let emit_now = last_e.elapsed().as_millis() >= PROGRESS_THROTTLE_MS;
                    if emit_now {
                        *last_e = Instant::now();
                    }
                    drop(last_e);
                    update_transfer_record(&req_id, None, Some(written), None, None, emit_now);
                    continue;
                }

                if st.eof {
                    break;
                }
            }

            inbound_slots_mutex().lock().unwrap().remove(&req_id);
            if let Some(err) = transfer_err {
                let _ = std::fs::remove_file(&target);
                let final_st = if err.contains("cancelada") { "canceled" } else { "error" };
                update_transfer_record(&req_id, None, Some(written), None, Some(final_st), true);
                return Err(err);
            }
            update_transfer_record(&req_id, None, Some(written), None, Some("done"), true);
        }

        Ok(top_paths)
    }

    fn unique_name_in_dir(dir: &Path, name: &str) -> String {
        if !dir.join(name).exists() {
            return name.to_string();
        }
        let p = Path::new(name);
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or(name);
        let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("");
        for n in 2..=9999 {
            let cand = if ext.is_empty() {
                format!("{stem} ({n})")
            } else {
                format!("{stem} ({n}).{ext}")
            };
            if !dir.join(&cand).exists() {
                return cand;
            }
        }
        format!("{stem}_{}", crate::core::now_ms())
    }
}

#[cfg(target_os = "linux")]
pub use linux_pull::pull_offer_to_dir;

#[cfg(windows)]
mod win_com {
use super::*;

fn unix_ms_to_filetime(ms: i64) -> FILETIME {
    let ticks = ((ms.max(0) as u64) + 11_644_473_600_000) * 10_000;
    FILETIME {
        dwLowDateTime: (ticks & 0xFFFF_FFFF) as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    }
}

// ============================================================================
// COM Implementation: IEnumFORMATETC
// ============================================================================

#[implement(IEnumFORMATETC)]
pub struct VirtualEnumFormatEtc {
    formats: Vec<FORMATETC>,
    cursor: Mutex<usize>,
}

impl VirtualEnumFormatEtc {
    pub fn new(formats: Vec<FORMATETC>) -> Self {
        Self {
            formats,
            cursor: Mutex::new(0),
        }
    }
}

#[allow(non_snake_case)]
impl IEnumFORMATETC_Impl for VirtualEnumFormatEtc_Impl {
    fn Next(
        &self,
        celt: u32,
        rgelt: *mut FORMATETC,
        pceltfetched: *mut u32,
    ) -> HRESULT {
        if rgelt.is_null() {
            return E_POINTER;
        }
        let mut cur = self.cursor.lock().unwrap();
        let mut fetched = 0u32;
        while fetched < celt && *cur < self.formats.len() {
            unsafe {
                *rgelt.add(fetched as usize) = self.formats[*cur];
            }
            *cur += 1;
            fetched += 1;
        }
        if !pceltfetched.is_null() {
            unsafe {
                *pceltfetched = fetched;
            }
        }
        if fetched == celt {
            S_OK
        } else {
            S_FALSE
        }
    }

    fn Skip(&self, celt: u32) -> WinResult<()> {
        let mut cur = self.cursor.lock().unwrap();
        let next = *cur + celt as usize;
        *cur = next.min(self.formats.len());
        if next <= self.formats.len() {
            Ok(())
        } else {
            Err(Error::from(S_FALSE))
        }
    }

    fn Reset(&self) -> WinResult<()> {
        *self.cursor.lock().unwrap() = 0;
        Ok(())
    }

    fn Clone(&self) -> WinResult<IEnumFORMATETC> {
        let cur = *self.cursor.lock().unwrap();
        let cloned = VirtualEnumFormatEtc {
            formats: self.formats.clone(),
            cursor: Mutex::new(cur),
        };
        Ok(cloned.into())
    }
}

// ============================================================================
// COM Implementation: VirtualDataObject (IDataObject)
// ============================================================================

#[implement(IDataObject)]
pub struct VirtualDataObject {
    offer_seq: u64,
    files: Vec<VirtualFileEntry>,
}

impl VirtualDataObject {
    pub fn new(offer_seq: u64, files: Vec<VirtualFileEntry>) -> Self {
        Self { offer_seq, files }
    }

    fn supported_formats() -> Vec<FORMATETC> {
        vec![
            FORMATETC {
                cfFormat: cf_file_descriptor(),
                ptd: std::ptr::null_mut(),
                dwAspect: DVASPECT_CONTENT.0,
                lindex: -1,
                tymed: TYMED_HGLOBAL.0 as u32,
            },
            FORMATETC {
                cfFormat: cf_file_contents(),
                ptd: std::ptr::null_mut(),
                dwAspect: DVASPECT_CONTENT.0,
                lindex: -1,
                tymed: TYMED_ISTREAM.0 as u32,
            },
            FORMATETC {
                cfFormat: cf_preferred_drop_effect(),
                ptd: std::ptr::null_mut(),
                dwAspect: DVASPECT_CONTENT.0,
                lindex: -1,
                tymed: TYMED_HGLOBAL.0 as u32,
            },
            FORMATETC {
                cfFormat: cf_hawk_marker(),
                ptd: std::ptr::null_mut(),
                dwAspect: DVASPECT_CONTENT.0,
                lindex: -1,
                tymed: TYMED_HGLOBAL.0 as u32,
            },
        ]
    }

    unsafe fn alloc_file_group_descriptor(&self) -> WinResult<HGLOBAL> {
        let count = self.files.len();
        let total_bytes = std::mem::size_of::<u32>() + count * std::mem::size_of::<FILEDESCRIPTORW>();
        let hmem = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, total_bytes)?;
        let ptr = GlobalLock(hmem);
        if ptr.is_null() {
            return Err(Error::from(E_FAIL));
        }

        let fgd = ptr as *mut FILEGROUPDESCRIPTORW;
        (*fgd).cItems = count as u32;
        let table = (*fgd).fgd.as_mut_ptr();

        for (i, entry) in self.files.iter().enumerate() {
            let mut desc = FILEDESCRIPTORW::default();
            if entry.is_dir {
                desc.dwFlags = (FD_ATTRIBUTES.0 | FD_WRITESTIME.0 | FD_PROGRESSUI.0) as u32;
                desc.dwFileAttributes = FILE_ATTRIBUTE_DIRECTORY.0;
            } else {
                desc.dwFlags = (FD_ATTRIBUTES.0 | FD_FILESIZE.0 | FD_WRITESTIME.0 | FD_PROGRESSUI.0) as u32;
                desc.dwFileAttributes = FILE_ATTRIBUTE_NORMAL.0;
                desc.nFileSizeHigh = (entry.size >> 32) as u32;
                desc.nFileSizeLow = (entry.size & 0xFFFF_FFFF) as u32;
            }
            desc.ftLastWriteTime = unix_ms_to_filetime(entry.mtime);

            let wide: Vec<u16> = entry.name.encode_utf16().take(259).collect();
            for (ci, &ch) in wide.iter().enumerate() {
                desc.cFileName[ci] = ch;
            }
            *table.add(i) = desc;
        }

        let _ = GlobalUnlock(hmem);
        Ok(hmem)
    }

    unsafe fn alloc_u32_hglobal(val: u32) -> WinResult<HGLOBAL> {
        let hmem = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, 4)?;
        let ptr = GlobalLock(hmem) as *mut u32;
        if ptr.is_null() {
            return Err(Error::from(E_FAIL));
        }
        *ptr = val;
        let _ = GlobalUnlock(hmem);
        Ok(hmem)
    }
}

#[allow(non_snake_case)]
impl IDataObject_Impl for VirtualDataObject_Impl {
    fn GetData(&self, pformatetcin: *const FORMATETC) -> WinResult<STGMEDIUM> {
        if pformatetcin.is_null() {
            return Err(Error::from(E_INVALIDARG));
        }
        let fmt = unsafe { &*pformatetcin };

        if fmt.cfFormat == cf_file_descriptor() {
            if (fmt.tymed & (TYMED_HGLOBAL.0 as u32)) == 0 {
                return Err(Error::from(DV_E_TYMED));
            }
            let hglobal = unsafe { self.alloc_file_group_descriptor()? };
            return Ok(STGMEDIUM {
                tymed: TYMED_HGLOBAL.0 as u32,
                u: STGMEDIUM_0 { hGlobal: hglobal },
                pUnkForRelease: ManuallyDrop::new(None),
            });
        }

        if fmt.cfFormat == cf_file_contents() {
            if (fmt.tymed & (TYMED_ISTREAM.0 as u32)) == 0 {
                return Err(Error::from(DV_E_TYMED));
            }
            let idx = fmt.lindex;
            if idx < 0 || (idx as usize) >= self.files.len() {
                return Err(Error::from(DV_E_LINDEX));
            }
            let entry = self.files[idx as usize].clone();
            let stream: IStream = VirtualFileStream::new(self.offer_seq, idx as usize, entry).into();
            return Ok(STGMEDIUM {
                tymed: TYMED_ISTREAM.0 as u32,
                u: STGMEDIUM_0 {
                    pstm: ManuallyDrop::new(Some(stream)),
                },
                pUnkForRelease: ManuallyDrop::new(None),
            });
        }

        if fmt.cfFormat == cf_preferred_drop_effect() {
            if (fmt.tymed & (TYMED_HGLOBAL.0 as u32)) == 0 {
                return Err(Error::from(DV_E_TYMED));
            }
            let hglobal = unsafe { VirtualDataObject::alloc_u32_hglobal(DROPEFFECT_COPY.0)? };
            return Ok(STGMEDIUM {
                tymed: TYMED_HGLOBAL.0 as u32,
                u: STGMEDIUM_0 { hGlobal: hglobal },
                pUnkForRelease: ManuallyDrop::new(None),
            });
        }

        if fmt.cfFormat == cf_hawk_marker() {
            if (fmt.tymed & (TYMED_HGLOBAL.0 as u32)) == 0 {
                return Err(Error::from(DV_E_TYMED));
            }
            let hglobal = unsafe { VirtualDataObject::alloc_u32_hglobal(1)? };
            return Ok(STGMEDIUM {
                tymed: TYMED_HGLOBAL.0 as u32,
                u: STGMEDIUM_0 { hGlobal: hglobal },
                pUnkForRelease: ManuallyDrop::new(None),
            });
        }

        Err(Error::from(DV_E_FORMATETC))
    }

    fn GetDataHere(&self, _pformatetc: *const FORMATETC, _pmedium: *mut STGMEDIUM) -> WinResult<()> {
        Err(Error::from(E_NOTIMPL))
    }

    fn QueryGetData(&self, pformatetc: *const FORMATETC) -> HRESULT {
        if pformatetc.is_null() {
            return E_INVALIDARG;
        }
        let fmt = unsafe { &*pformatetc };
        if fmt.cfFormat == cf_file_descriptor() {
            return if (fmt.tymed & (TYMED_HGLOBAL.0 as u32)) != 0 {
                S_OK
            } else {
                DV_E_TYMED
            };
        }
        if fmt.cfFormat == cf_file_contents() {
            if (fmt.tymed & (TYMED_ISTREAM.0 as u32)) == 0 {
                return DV_E_TYMED;
            }
            return S_OK;
        }
        if fmt.cfFormat == cf_preferred_drop_effect() || fmt.cfFormat == cf_hawk_marker() {
            return if (fmt.tymed & (TYMED_HGLOBAL.0 as u32)) != 0 {
                S_OK
            } else {
                DV_E_TYMED
            };
        }
        DV_E_FORMATETC
    }

    fn GetCanonicalFormatEtc(
        &self,
        _pformatectin: *const FORMATETC,
        pformatetcout: *mut FORMATETC,
    ) -> HRESULT {
        if !pformatetcout.is_null() {
            unsafe {
                (*pformatetcout).ptd = std::ptr::null_mut();
            }
        }
        E_NOTIMPL
    }

    fn SetData(
        &self,
        _pformatetc: *const FORMATETC,
        _pmedium: *const STGMEDIUM,
        _frelease: BOOL,
    ) -> WinResult<()> {
        Err(Error::from(E_NOTIMPL))
    }

    fn EnumFormatEtc(&self, dwdirection: u32) -> WinResult<IEnumFORMATETC> {
        if dwdirection == (DATADIR_GET.0 as u32) {
            let enumerator = VirtualEnumFormatEtc::new(VirtualDataObject::supported_formats());
            Ok(enumerator.into())
        } else {
            Err(Error::from(E_NOTIMPL))
        }
    }

    fn DAdvise(
        &self,
        _pformatetc: *const FORMATETC,
        _advf: u32,
        _padvsink: Option<&IAdviseSink>,
    ) -> WinResult<u32> {
        Err(Error::from(OLE_E_ADVISENOTSUPPORTED))
    }

    fn DUnadvise(&self, _dwconnection: u32) -> WinResult<()> {
        Err(Error::from(OLE_E_ADVISENOTSUPPORTED))
    }

    fn EnumDAdvise(&self) -> WinResult<IEnumSTATDATA> {
        Err(Error::from(OLE_E_ADVISENOTSUPPORTED))
    }
}

// ============================================================================
// COM Implementation: VirtualFileStream (IStream)
// ============================================================================

struct StreamInner {
    pos: u64,
    active_req_id: Option<String>,
    slot: Option<Arc<InboundSlot>>,
}

#[implement(IStream)]
pub struct VirtualFileStream {
    offer_seq: u64,
    index: usize,
    file: VirtualFileEntry,
    inner: Mutex<StreamInner>,
}

impl VirtualFileStream {
    pub fn new(offer_seq: u64, index: usize, file: VirtualFileEntry) -> Self {
        Self {
            offer_seq,
            index,
            file,
            inner: Mutex::new(StreamInner {
                pos: 0,
                active_req_id: None,
                slot: None,
            }),
        }
    }

    fn close_active_pull(inner: &mut StreamInner, cancel_if_unfinished: bool) {
        if let Some(req_id) = inner.active_req_id.take() {
            let slot = inbound_slots_mutex().lock().unwrap().remove(&req_id);
            if cancel_if_unfinished {
                let unfinished = slot
                    .as_ref()
                    .map(|s| {
                        let st = s.state.lock().unwrap();
                        !st.eof && st.error.is_none() && !st.canceled
                    })
                    .unwrap_or(false);
                if unfinished {
                    link::send_high_json(&json!({
                        "type": "file-cancel",
                        "reqId": req_id,
                    }));
                    update_transfer_record(&req_id, None, None, None, Some("canceled"), true);
                }
            }
        }
        inner.slot = None;
    }

    fn ensure_pull_at(&self, inner: &mut StreamInner) -> Option<(String, Arc<InboundSlot>)> {
        if let (Some(ref req_id), Some(ref slot)) = (&inner.active_req_id, &inner.slot) {
            let st = slot.state.lock().unwrap();
            if st.next_offset == inner.pos {
                return Some((req_id.clone(), slot.clone()));
            }
            drop(st);
        }

        Self::close_active_pull(inner, true);
        if link::active_session().is_none() {
            return None;
        }

        let req_id = format!("xf_{}", store::random_hex(8));
        let slot = Arc::new(InboundSlot {
            state: Mutex::new(InboundBuffer {
                buf: VecDeque::with_capacity(STREAM_CHUNK_SIZE * 2),
                next_offset: inner.pos,
                eof: false,
                error: None,
                canceled: false,
                last_activity: Instant::now(),
            }),
            cvar: Condvar::new(),
            last_emit: Mutex::new(Instant::now()),
        });

        inbound_slots_mutex()
            .lock()
            .unwrap()
            .insert(req_id.clone(), slot.clone());

        let display_name = self
            .file
            .name
            .rsplit('\\')
            .next()
            .unwrap_or(&self.file.name)
            .to_string();
        update_transfer_record(
            &req_id,
            Some((&display_name, self.file.size, "in")),
            Some(inner.pos),
            Some("running"),
            None,
            true,
        );

        link::send_high_json(&json!({
            "type": "file-req",
            "reqId": req_id,
            "offerSeq": self.offer_seq,
            "index": self.index,
            "offset": inner.pos,
        }));

        inner.active_req_id = Some(req_id.clone());
        inner.slot = Some(slot.clone());
        Some((req_id, slot))
    }
}

impl Drop for VirtualFileStream {
    fn drop(&mut self) {
        if let Ok(mut inner) = self.inner.lock() {
            Self::close_active_pull(&mut inner, true);
        }
    }
}

#[allow(non_snake_case)]
impl ISequentialStream_Impl for VirtualFileStream_Impl {
    fn Read(&self, pv: *mut core::ffi::c_void, cb: u32, pcbread: *mut u32) -> HRESULT {
        if pv.is_null() {
            return E_POINTER;
        }
        if !pcbread.is_null() {
            unsafe {
                *pcbread = 0;
            }
        }
        if cb == 0 || self.file.is_dir || self.file.size == 0 {
            return S_OK;
        }

        let mut inner = self.inner.lock().unwrap();
        if inner.pos >= self.file.size {
            return S_OK;
        }

        let Some((req_id, slot)) = self.this.ensure_pull_at(&mut inner) else {
            return E_FAIL;
        };

        let want = (cb as usize).min((self.file.size - inner.pos) as usize);
        let dst = unsafe { std::slice::from_raw_parts_mut(pv as *mut u8, want) };
        let mut copied = 0usize;

        while copied < want {
            let mut st = slot.state.lock().unwrap();
            while st.buf.is_empty() && !st.eof && st.error.is_none() && !st.canceled {
                if link::active_session().is_none() || st.last_activity.elapsed() > PULL_WAIT_TIMEOUT {
                    st.error = Some("Tempo esgotado ou conexão perdida.".to_string());
                    break;
                }
                let (next_st, _) = slot
                    .cvar
                    .wait_timeout(st, Duration::from_millis(200))
                    .unwrap();
                st = next_st;
            }

            if st.canceled || st.error.is_some() {
                drop(st);
                VirtualFileStream::close_active_pull(&mut inner, true);
                update_transfer_record(&req_id, None, None, None, Some("error"), true);
                return E_FAIL;
            }

            while copied < want {
                if let Some(b) = st.buf.pop_front() {
                    dst[copied] = b;
                    copied += 1;
                    st.next_offset += 1;
                } else {
                    break;
                }
            }

            let reached_eof = st.eof && st.buf.is_empty();
            drop(st);

            if copied > 0 || reached_eof {
                break;
            }
        }

        inner.pos += copied as u64;
        if !pcbread.is_null() {
            unsafe {
                *pcbread = copied as u32;
            }
        }

        let finished = inner.pos >= self.file.size;
        let should_emit = {
            let mut le = slot.last_emit.lock().unwrap();
            if finished || le.elapsed().as_millis() >= PROGRESS_THROTTLE_MS {
                *le = Instant::now();
                true
            } else {
                false
            }
        };

        update_transfer_record(
            &req_id,
            None,
            Some(inner.pos),
            Some(if finished { "done" } else { "running" }),
            if finished { Some("done") } else { None },
            should_emit,
        );

        if finished {
            VirtualFileStream::close_active_pull(&mut inner, false);
        }

        S_OK
    }

    fn Write(&self, _pv: *const core::ffi::c_void, _cb: u32, _pcbwritten: *mut u32) -> HRESULT {
        E_NOTIMPL
    }
}

#[allow(non_snake_case)]
impl IStream_Impl for VirtualFileStream_Impl {
    fn Seek(&self, dlibmove: i64, dworigin: STREAM_SEEK, plibnewposition: *mut u64) -> WinResult<()> {
        let mut inner = self.inner.lock().unwrap();
        let base: i64 = match dworigin {
            STREAM_SEEK_SET => 0,
            STREAM_SEEK_CUR => inner.pos as i64,
            STREAM_SEEK_END => self.file.size as i64,
            _ => return Err(Error::from(E_INVALIDARG)),
        };
        let next = (base + dlibmove).max(0) as u64;
        inner.pos = next.min(self.file.size);
        if !plibnewposition.is_null() {
            unsafe {
                *plibnewposition = inner.pos;
            }
        }
        Ok(())
    }

    fn SetSize(&self, _libnewsize: u64) -> WinResult<()> {
        Err(Error::from(E_NOTIMPL))
    }

    fn CopyTo(
        &self,
        _pstm: Option<&IStream>,
        _cb: u64,
        _pcbread: *mut u64,
        _pcbwritten: *mut u64,
    ) -> WinResult<()> {
        Err(Error::from(E_NOTIMPL))
    }

    fn Commit(&self, _grfcommitflags: &STGC) -> WinResult<()> {
        Ok(())
    }

    fn Revert(&self) -> WinResult<()> {
        Err(Error::from(E_NOTIMPL))
    }

    fn LockRegion(&self, _liboffset: u64, _cb: u64, _dwlocktype: &LOCKTYPE) -> WinResult<()> {
        Err(Error::from(E_NOTIMPL))
    }

    fn UnlockRegion(&self, _liboffset: u64, _cb: u64, _dwlocktype: u32) -> WinResult<()> {
        Err(Error::from(E_NOTIMPL))
    }

    fn Stat(&self, pstatstg: *mut STATSTG, grfstatflag: &STATFLAG) -> WinResult<()> {
        if pstatstg.is_null() {
            return Err(Error::from(E_POINTER));
        }
        let mut st = STATSTG::default();
        st.r#type = STGTY_STREAM.0 as u32;
        st.cbSize = self.file.size;
        st.mtime = unix_ms_to_filetime(self.file.mtime);
        st.grfLocksSupported = 0;

        if (grfstatflag.0 & STATFLAG_NONAME.0) == 0 {
            let leaf = self.file.name.rsplit('\\').next().unwrap_or(&self.file.name);
            let wide: Vec<u16> = format!("{leaf}\0").encode_utf16().collect();
            let byte_len = wide.len() * 2;
            unsafe {
                let mem = CoTaskMemAlloc(byte_len) as *mut u16;
                if !mem.is_null() {
                    std::ptr::copy_nonoverlapping(wide.as_ptr(), mem, wide.len());
                    st.pwcsName = PWSTR(mem);
                }
            }
        }

        unsafe {
            *pstatstg = st;
        }
        Ok(())
    }

    fn Clone(&self) -> WinResult<IStream> {
        let cloned = VirtualFileStream::new(self.offer_seq, self.index, self.file.clone());
        Ok(cloned.into())
    }
}
} // mod win_com

#[cfg(windows)]
pub use win_com::VirtualDataObject;
