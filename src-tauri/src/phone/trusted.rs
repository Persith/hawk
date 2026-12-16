use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use rand::RngCore;
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
struct PcSettingsFile {
    #[serde(rename = "pcId")]
    pc_id: String,
    #[serde(rename = "pcName", default)]
    pc_name: String,
    #[serde(rename = "lastIp", default)]
    last_ip: String,
}

static STORE_LOCK: OnceLock<Mutex<Option<PcSettingsFile>>> = OnceLock::new();

fn store_mutex() -> &'static Mutex<Option<PcSettingsFile>> {
    STORE_LOCK.get_or_init(|| Mutex::new(None))
}

fn store_path() -> PathBuf {
    crate::core::user_file("phone-trusted.json")
}

pub fn default_pc_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            std::fs::read_to_string("/etc/hostname")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| "Hawk PC".to_string())
}

fn load_or_init_store(guard: &mut Option<PcSettingsFile>) -> PcSettingsFile {
    if let Some(cached) = guard.as_ref() {
        return cached.clone();
    }
    let path = store_path();
    if let Ok(bytes) = std::fs::read(&path) {
        if let Ok(mut parsed) = serde_json::from_slice::<PcSettingsFile>(&bytes) {
            if parsed.pc_id.is_empty() {
                parsed.pc_id = random_hex(16);
            }
            *guard = Some(parsed.clone());
            return parsed;
        }
    }
    let fresh = PcSettingsFile {
        pc_id: random_hex(16),
        pc_name: String::new(),
        last_ip: String::new(),
    };
    save_store_to_disk(&fresh);
    *guard = Some(fresh.clone());
    fresh
}

fn effective_pc_name(store: &PcSettingsFile) -> String {
    let trimmed = store.pc_name.trim();
    if trimmed.is_empty() {
        default_pc_name()
    } else {
        trimmed.to_string()
    }
}

pub fn get_pc_name() -> (String, String) {
    let mut guard = store_mutex().lock().unwrap_or_else(|e| e.into_inner());
    let store = load_or_init_store(&mut guard);
    (effective_pc_name(&store), default_pc_name())
}

pub fn set_pc_name(raw: &str) -> String {
    let clean: String = raw
        .chars()
        .filter(|&c| c != '\r' && c != '\n')
        .collect::<String>()
        .trim()
        .chars()
        .take(40)
        .collect();
    let final_stored = clean.trim().to_string();

    let mut guard = store_mutex().lock().unwrap_or_else(|e| e.into_inner());
    let mut store = load_or_init_store(&mut guard);
    store.pc_name = final_stored;
    save_store_to_disk(&store);
    let eff = effective_pc_name(&store);
    *guard = Some(store);
    eff
}

pub fn get_last_ip() -> String {
    let mut guard = store_mutex().lock().unwrap_or_else(|e| e.into_inner());
    load_or_init_store(&mut guard).last_ip
}

pub fn set_last_ip(raw: &str) {
    let mut guard = store_mutex().lock().unwrap_or_else(|e| e.into_inner());
    let mut store = load_or_init_store(&mut guard);
    let clean = raw.trim().to_string();
    if store.last_ip != clean {
        store.last_ip = clean;
        save_store_to_disk(&store);
        *guard = Some(store);
    }
}

pub fn pc_identity() -> (String, String) {
    let mut guard = store_mutex().lock().unwrap_or_else(|e| e.into_inner());
    let store = load_or_init_store(&mut guard);
    let name = effective_pc_name(&store);
    (store.pc_id, name)
}

fn save_store_to_disk(store: &PcSettingsFile) {
    let path = store_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json_str) = serde_json::to_string_pretty(store) {
        let _ = std::fs::write(path, json_str);
    }
}

pub fn random_hex(num_bytes: usize) -> String {
    let mut b = vec![0u8; num_bytes];
    rand::thread_rng().fill_bytes(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}
