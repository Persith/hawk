//! Persistent configuration and encrypted paired keys for Compartilhamento de Mouse (`kvm.json`).

use rand::RngCore;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EdgeConfig {
    pub monitor_id: String,
    pub side: String, // "left" | "right" | "top" | "bottom"
}

impl Default for EdgeConfig {
    fn default() -> Self {
        Self {
            monitor_id: String::new(),
            side: "right".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairedPcEntry {
    pub pc_id: String,
    pub name: String,
    pub last_ip: String,
    #[serde(default = "default_port")]
    pub port: u16,
    pub key_dpapi: String,
    pub paired_at: i64,
    #[serde(default)]
    pub screen_trusted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KvmStoreFile {
    pub pc_id: String,
    #[serde(default)]
    pub pc_name: String,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub firewall_prompted: bool,
    #[serde(default = "default_true")]
    pub clipboard: bool,
    #[serde(default = "default_true")]
    pub screen_share: bool,
    #[serde(default)]
    pub edge: EdgeConfig,
    #[serde(default)]
    pub compat_mode: bool,
    #[serde(default)]
    pub wayland_capture_token: String,
    #[serde(default)]
    pub wayland_remote_token: String,
    #[serde(default)]
    pub wayland_screencast_token: String,
    #[serde(default)]
    pub paired: Vec<PairedPcEntry>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TempPeerInfo {
    pub pc_id: String,
    pub name: String,
    pub last_ip: String,
    pub port: u16,
    pub paired_at: i64,
}

#[derive(Debug, Clone)]
struct TempPeerRecord {
    info: TempPeerInfo,
    key: [u8; 32],
}

fn default_true() -> bool {
    true
}

fn default_port() -> u16 {
    53341
}

static TEMP_PEERS: OnceLock<Mutex<Vec<TempPeerRecord>>> = OnceLock::new();

fn temp_peers_mutex() -> &'static Mutex<Vec<TempPeerRecord>> {
    TEMP_PEERS.get_or_init(|| Mutex::new(Vec::new()))
}

static STORE_LOCK: OnceLock<Mutex<KvmStoreFile>> = OnceLock::new();

fn store_path() -> PathBuf {
    crate::core::user_file("kvm.json")
}

pub fn default_pc_name() -> String {
    #[cfg(windows)]
    {
        std::env::var("COMPUTERNAME")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Hawk-PC".to_string())
    }
    #[cfg(target_os = "linux")]
    {
        let raw = std::fs::read_to_string("/etc/hostname")
            .ok()
            .or_else(|| std::env::var("HOSTNAME").ok())
            .or_else(|| {
                let mut buf = [0u8; 128];
                let rc = unsafe { libc::gethostname(buf.as_mut_ptr() as *mut libc::c_char, buf.len()) };
                if rc == 0 {
                    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
                    String::from_utf8(buf[..end].to_vec()).ok()
                } else {
                    None
                }
            });
        raw.map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Hawk-Linux".to_string())
    }
}

pub fn effective_pc_name(stored: &str) -> String {
    let trimmed = stored.trim();
    if trimmed.is_empty() {
        default_pc_name()
    } else {
        trimmed.chars().take(40).collect()
    }
}

pub fn random_hex(bytes_len: usize) -> String {
    let mut buf = vec![0u8; bytes_len];
    rand::thread_rng().fill_bytes(&mut buf);
    hex_encode(&buf)
}

pub fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut s, "{:02x}", b);
    }
    s
}

pub fn hex_decode(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    if s.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(s.len() / 2);
    for i in (0..s.len()).step_by(2) {
        let b = u8::from_str_radix(&s[i..i + 2], 16).ok()?;
        out.push(b);
    }
    Some(out)
}

pub fn dpapi_encrypt(plain: &[u8]) -> Result<String, String> {
    crate::secure::protect(plain)
}

pub fn dpapi_decrypt(hex_cipher: &str) -> Result<Vec<u8>, String> {
    crate::secure::unprotect(hex_cipher)
}

fn load_from_disk() -> KvmStoreFile {
    let path = store_path();
    if let Ok(raw) = std::fs::read_to_string(&path) {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
            let has_legacy = val.as_object().map_or(false, |obj| {
                obj.contains_key("enabled")
                    || obj.contains_key("simultaneous")
                    || obj.contains_key("cursorLabel")
            });
            if let Ok(mut parsed) = serde_json::from_value::<KvmStoreFile>(val) {
                let mut dirty = has_legacy;
                if parsed.pc_id.trim().is_empty() {
                    parsed.pc_id = random_hex(16);
                    dirty = true;
                }
                if !matches!(parsed.edge.side.as_str(), "left" | "right" | "top" | "bottom") {
                    parsed.edge.side = "right".to_string();
                    dirty = true;
                }
                if dirty {
                    save_to_disk(&parsed);
                }
                return parsed;
            }
        }
    }
    let created = KvmStoreFile {
        pc_id: random_hex(16),
        pc_name: String::new(),
        hidden: false,
        firewall_prompted: false,
        clipboard: true,
        screen_share: true,
        edge: EdgeConfig::default(),
        compat_mode: false,
        wayland_capture_token: String::new(),
        wayland_remote_token: String::new(),
        wayland_screencast_token: String::new(),
        paired: Vec::new(),
    };
    save_to_disk(&created);
    created
}

fn save_to_disk(store: &KvmStoreFile) {
    let path = store_path();
    if let Ok(json) = serde_json::to_string_pretty(store) {
        let _ = std::fs::write(path, json);
    }
}

fn store_mutex() -> &'static Mutex<KvmStoreFile> {
    STORE_LOCK.get_or_init(|| Mutex::new(load_from_disk()))
}

pub fn snapshot() -> KvmStoreFile {
    let mut guard = store_mutex().lock().unwrap();
    if guard.edge.monitor_id.is_empty() {
        let monitors = crate::kvm::monitors::list_monitors();
        if let Some(primary) = monitors.iter().find(|m| m.primary).or_else(|| monitors.first()) {
            guard.edge.monitor_id = primary.id.clone();
            save_to_disk(&guard);
        }
    }
    guard.clone()
}

pub fn pc_identity() -> (String, String) {
    let s = snapshot();
    (s.pc_id.clone(), effective_pc_name(&s.pc_name))
}

pub fn edge_config() -> EdgeConfig {
    let g = store_mutex().lock().unwrap();
    if g.edge.monitor_id.is_empty() {
        drop(g);
        return snapshot().edge;
    }
    g.edge.clone()
}

pub fn is_hidden() -> bool {
    store_mutex().lock().unwrap().hidden
}

#[cfg(windows)]
pub fn is_firewall_prompted() -> bool {
    store_mutex().lock().unwrap().firewall_prompted
}

pub fn is_clipboard_enabled() -> bool {
    store_mutex().lock().unwrap().clipboard
}

pub fn is_screen_share_enabled() -> bool {
    store_mutex().lock().unwrap().screen_share
}

pub fn set_hidden(on: bool) -> KvmStoreFile {
    let mut guard = store_mutex().lock().unwrap();
    guard.hidden = on;
    save_to_disk(&guard);
    guard.clone()
}

#[cfg(windows)]
pub fn mark_firewall_prompted() {
    let mut guard = store_mutex().lock().unwrap();
    if !guard.firewall_prompted {
        guard.firewall_prompted = true;
        save_to_disk(&guard);
    }
}

pub fn set_clipboard_enabled(on: bool) -> KvmStoreFile {
    let mut guard = store_mutex().lock().unwrap();
    guard.clipboard = on;
    save_to_disk(&guard);
    guard.clone()
}

pub fn set_screen_share_enabled(on: bool) -> KvmStoreFile {
    let mut guard = store_mutex().lock().unwrap();
    guard.screen_share = on;
    save_to_disk(&guard);
    guard.clone()
}

pub fn is_peer_screen_trusted(pc_id: &str) -> bool {
    let guard = store_mutex().lock().unwrap();
    guard
        .paired
        .iter()
        .find(|p| p.pc_id == pc_id)
        .map_or(false, |p| p.screen_trusted)
}

pub fn set_peer_screen_trusted(pc_id: &str, trusted: bool) -> bool {
    let mut guard = store_mutex().lock().unwrap();
    let Some(entry) = guard.paired.iter_mut().find(|p| p.pc_id == pc_id) else {
        return false;
    };
    if entry.screen_trusted != trusted {
        entry.screen_trusted = trusted;
        save_to_disk(&guard);
    }
    true
}

pub fn set_pc_name(name: &str) -> (String, String) {
    let cleaned: String = name
        .chars()
        .filter(|c| *c != '\r' && *c != '\n')
        .collect::<String>()
        .trim()
        .chars()
        .take(40)
        .collect();
    let mut guard = store_mutex().lock().unwrap();
    guard.pc_name = cleaned;
    save_to_disk(&guard);
    (effective_pc_name(&guard.pc_name), default_pc_name())
}

pub fn set_edge(monitor_id: &str, side: &str) -> Result<EdgeConfig, String> {
    let side_clean = side.trim().to_lowercase();
    if !matches!(side_clean.as_str(), "left" | "right" | "top" | "bottom") {
        return Err("Borda inválida. Escolha left, right, top ou bottom.".to_string());
    }
    let mut guard = store_mutex().lock().unwrap();
    if !monitor_id.trim().is_empty() {
        guard.edge.monitor_id = monitor_id.trim().to_string();
    }
    guard.edge.side = side_clean;
    save_to_disk(&guard);
    Ok(guard.edge.clone())
}

pub fn save_paired_pc(pc_id: &str, name: &str, ip: &str, port: u16, key: &[u8; 32]) -> Result<(), String> {
    let encrypted = dpapi_encrypt(key)?;
    let now = crate::core::now_ms();
    let clean_name: String = name.trim().chars().take(40).collect();
    let display = if clean_name.is_empty() { "Computador".to_string() } else { clean_name };
    let eff_port = if port == 0 { 53341 } else { port };

    // Remove temporary session copy if promoting a "once" connection to permanent
    remove_temp_pc(pc_id);

    let mut guard = store_mutex().lock().unwrap();
    if let Some(existing) = guard.paired.iter_mut().find(|p| p.pc_id == pc_id) {
        existing.name = display;
        if !ip.is_empty() {
            existing.last_ip = ip.to_string();
        }
        existing.port = eff_port;
        existing.key_dpapi = encrypted;
        existing.paired_at = now;
    } else {
        guard.paired.push(PairedPcEntry {
            pc_id: pc_id.to_string(),
            name: display,
            last_ip: ip.to_string(),
            port: eff_port,
            key_dpapi: encrypted,
            paired_at: now,
            screen_trusted: false,
        });
    }
    save_to_disk(&guard);
    Ok(())
}

pub fn save_temp_pc(pc_id: &str, name: &str, ip: &str, port: u16, key: &[u8; 32]) {
    let now = crate::core::now_ms();
    let clean_name: String = name.trim().chars().take(40).collect();
    let display = if clean_name.is_empty() { "Computador".to_string() } else { clean_name };
    let eff_port = if port == 0 { 53341 } else { port };

    let mut guard = temp_peers_mutex().lock().unwrap();
    if let Some(existing) = guard.iter_mut().find(|p| p.info.pc_id == pc_id) {
        existing.info.name = display;
        if !ip.is_empty() {
            existing.info.last_ip = ip.to_string();
        }
        existing.info.port = eff_port;
        existing.info.paired_at = now;
        existing.key = *key;
    } else {
        guard.push(TempPeerRecord {
            info: TempPeerInfo {
                pc_id: pc_id.to_string(),
                name: display,
                last_ip: ip.to_string(),
                port: eff_port,
                paired_at: now,
            },
            key: *key,
        });
    }
}

pub fn list_temp_pcs() -> Vec<TempPeerInfo> {
    temp_peers_mutex()
        .lock()
        .unwrap()
        .iter()
        .map(|r| r.info.clone())
        .collect()
}

pub fn is_temp_peer(pc_id: &str) -> bool {
    temp_peers_mutex()
        .lock()
        .unwrap()
        .iter()
        .any(|r| r.info.pc_id == pc_id)
}

pub fn remove_temp_pc(pc_id: &str) -> bool {
    let mut guard = temp_peers_mutex().lock().unwrap();
    let before = guard.len();
    guard.retain(|r| r.info.pc_id != pc_id);
    guard.len() != before
}

pub fn clear_temp_pcs() {
    temp_peers_mutex().lock().unwrap().clear();
}

pub fn set_peer_ip(pc_id: &str, ip: &str, port: u16) -> Result<(), String> {
    let clean_ip = ip.trim();
    if clean_ip.parse::<std::net::Ipv4Addr>().is_err() {
        return Err("Endereço IPv4 inválido.".to_string());
    }
    let eff_port = if port == 0 { 53341 } else { port };

    {
        let mut guard = store_mutex().lock().unwrap();
        if let Some(entry) = guard.paired.iter_mut().find(|p| p.pc_id == pc_id) {
            entry.last_ip = clean_ip.to_string();
            entry.port = eff_port;
            save_to_disk(&guard);
            return Ok(());
        }
    }

    {
        let mut temp = temp_peers_mutex().lock().unwrap();
        if let Some(entry) = temp.iter_mut().find(|p| p.info.pc_id == pc_id) {
            entry.info.last_ip = clean_ip.to_string();
            entry.info.port = eff_port;
            return Ok(());
        }
    }

    Err("Computador não encontrado.".to_string())
}

pub fn update_paired_peer_meta(pc_id: &str, name: Option<&str>, ip: Option<&str>) {
    {
        let mut temp = temp_peers_mutex().lock().unwrap();
        if let Some(t) = temp.iter_mut().find(|p| p.info.pc_id == pc_id) {
            if let Some(n) = name {
                let clean: String = n.trim().chars().take(40).collect();
                if !clean.is_empty() {
                    t.info.name = clean;
                }
            }
            if let Some(addr) = ip {
                let clean = addr.trim();
                if !clean.is_empty() {
                    t.info.last_ip = clean.to_string();
                }
            }
        }
    }

    let mut guard = store_mutex().lock().unwrap();
    let Some(entry) = guard.paired.iter_mut().find(|p| p.pc_id == pc_id) else { return };
    let mut changed = false;
    if let Some(n) = name {
        let clean: String = n.trim().chars().take(40).collect();
        if !clean.is_empty() && entry.name != clean {
            entry.name = clean;
            changed = true;
        }
    }
    if let Some(addr) = ip {
        let clean = addr.trim();
        if !clean.is_empty() && entry.last_ip != clean {
            entry.last_ip = clean.to_string();
            changed = true;
        }
    }
    if changed {
        save_to_disk(&guard);
    }
}

pub fn remove_paired_pc(pc_id: &str) -> bool {
    let temp_removed = remove_temp_pc(pc_id);
    let mut guard = store_mutex().lock().unwrap();
    let before = guard.paired.len();
    guard.paired.retain(|p| p.pc_id != pc_id);
    let removed = guard.paired.len() != before;
    if removed {
        save_to_disk(&guard);
    }
    removed || temp_removed
}

pub fn get_paired_key(pc_id: &str) -> Option<([u8; 32], PairedPcEntry)> {
    let saved = {
        let guard = store_mutex().lock().unwrap();
        guard.paired.iter().find(|p| p.pc_id == pc_id).cloned()
    };
    if let Some(entry) = saved {
        let raw = dpapi_decrypt(&entry.key_dpapi).ok()?;
        if raw.len() != 32 {
            return None;
        }
        let mut key = [0u8; 32];
        key.copy_from_slice(&raw);
        return Some((key, entry));
    }

    let temp = temp_peers_mutex()
        .lock()
        .unwrap()
        .iter()
        .find(|r| r.info.pc_id == pc_id)
        .cloned()?;
    Some((
        temp.key,
        PairedPcEntry {
            pc_id: temp.info.pc_id,
            name: temp.info.name,
            last_ip: temp.info.last_ip,
            port: temp.info.port,
            key_dpapi: String::new(),
            paired_at: temp.info.paired_at,
            screen_trusted: false,
        },
    ))
}

#[cfg_attr(windows, allow(dead_code))]
pub fn is_compat_mode() -> bool {
    store_mutex().lock().unwrap().compat_mode
}

#[cfg_attr(windows, allow(dead_code))]
pub fn set_compat_mode(on: bool) -> KvmStoreFile {
    let mut guard = store_mutex().lock().unwrap();
    guard.compat_mode = on;
    save_to_disk(&guard);
    guard.clone()
}

#[allow(dead_code)]
pub fn wayland_capture_token() -> Option<String> {
    let t = store_mutex().lock().unwrap().wayland_capture_token.clone();
    if t.trim().is_empty() { None } else { Some(t) }
}

#[allow(dead_code)]
pub fn set_wayland_capture_token(token: Option<&str>) {
    let val = token.unwrap_or("").trim().to_string();
    let mut guard = store_mutex().lock().unwrap();
    if guard.wayland_capture_token != val {
        guard.wayland_capture_token = val;
        save_to_disk(&guard);
    }
}

#[cfg_attr(windows, allow(dead_code))]
pub fn wayland_remote_token() -> Option<String> {
    let t = store_mutex().lock().unwrap().wayland_remote_token.clone();
    if t.trim().is_empty() { None } else { Some(t) }
}

#[cfg_attr(windows, allow(dead_code))]
pub fn set_wayland_remote_token(token: Option<&str>) {
    let val = token.unwrap_or("").trim().to_string();
    let mut guard = store_mutex().lock().unwrap();
    if guard.wayland_remote_token != val {
        guard.wayland_remote_token = val;
        save_to_disk(&guard);
    }
}

#[cfg_attr(windows, allow(dead_code))]
pub fn wayland_screencast_token() -> Option<String> {
    let t = store_mutex().lock().unwrap().wayland_screencast_token.clone();
    if t.trim().is_empty() { None } else { Some(t) }
}

#[cfg_attr(windows, allow(dead_code))]
pub fn set_wayland_screencast_token(token: Option<&str>) {
    let val = token.unwrap_or("").trim().to_string();
    let mut guard = store_mutex().lock().unwrap();
    if guard.wayland_screencast_token != val {
        guard.wayland_screencast_token = val;
        save_to_disk(&guard);
    }
}

#[cfg(all(test, windows))]
mod win_dpapi_tests {
    use super::*;
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    #[test]
    fn legacy_dpapi_hex_decrypts_with_new_store() {
        let key: [u8; 32] = *b"hawk-kvm-legacy-dpapi-compat-32!";
        let legacy_hex = unsafe {
            let in_blob = CRYPT_INTEGER_BLOB {
                cbData: key.len() as u32,
                pbData: key.as_ptr() as *mut u8,
            };
            let mut out_blob = CRYPT_INTEGER_BLOB::default();
            CryptProtectData(
                &in_blob,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
            .expect("legacy CryptProtectData");
            let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
            let encoded = hex_encode(slice);
            let _ = LocalFree(HLOCAL(out_blob.pbData as *mut _));
            encoded
        };

        let restored = dpapi_decrypt(&legacy_hex).expect("dpapi_decrypt must decode legacy DPAPI hex");
        assert_eq!(restored.as_slice(), &key);

        let re_encrypted = dpapi_encrypt(&key).expect("dpapi_encrypt");
        assert_eq!(dpapi_decrypt(&re_encrypted).unwrap().as_slice(), &key);
    }
}
