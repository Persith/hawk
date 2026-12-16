//! Encrypted TCP channel (ports 53341..=53345) between paired PCs.
//! Handshake uses mutual HMAC + HKDF-SHA256 session keys; traffic uses ChaCha20-Poly1305 with strict
//! per-direction nonce counters, a 3-tier queue, TCP keepalive, 2s cursor return and 9s drop + auto-reconnect.

use crate::kvm::pairing::{read_json_frame, write_json_frame};
use crate::kvm::store;
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::Sha256;
use socket2::{SockRef, TcpKeepalive};
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

type HmacSha256 = Hmac<Sha256>;

pub const PORT_RANGE_START: u16 = 53341;
pub const PORT_RANGE_END: u16 = 53345;
const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(1);
const CONTROL_RX_LOSS_TIMEOUT: Duration = Duration::from_secs(2);
const HEARTBEAT_TIMEOUT: Duration = Duration::from_secs(9);
const TIE_BREAK_WINDOW: Duration = Duration::from_secs(5);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const RECONNECT_MAX_DURATION: Duration = Duration::from_secs(120);
const RECONNECT_DELAYS_SECS: &[u64] = &[1, 1, 2, 2, 5, 5, 10];
/// Moves are sent at most this often (~500 a second); the ones in between add up into the next one. A 2000 Hz mouse
/// otherwise sent 2000 encrypted frames a second, and the other PC lagged further and further behind.
const MOVE_INTERVAL: Duration = Duration::from_millis(2);
const MAX_FRAME_LEN: usize = 11 * 1024 * 1024;
pub const BULK_CHUNK_SIZE: usize = 16 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ControlRole {
    Idle,
    Controlling,
    Controlled,
}

impl ControlRole {
    pub fn as_str(&self) -> &'static str {
        match self {
            ControlRole::Idle => "idle",
            ControlRole::Controlling => "controlling",
            ControlRole::Controlled => "controlled",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveSessionInfo {
    pub pc_id: String,
    pub name: String,
    pub ip: String,
    pub role: ControlRole,
    pub peer_edge_side: String,
}

enum QueuedPayload {
    Move { dx: i32, dy: i32 },
    Raw(Vec<u8>),
}

struct OutboundQueue {
    high: VecDeque<QueuedPayload>,
    video: VecDeque<Vec<u8>>,
    screen: Option<Vec<u8>>,
    low: VecDeque<Vec<u8>>,
    closed: bool,
}

struct SessionHandle {
    session_id: u64,
    client_pc_id: String,
    started: Instant,
    info: ActiveSessionInfo,
    queue: Arc<(Mutex<OutboundQueue>, Condvar)>,
    stream: TcpStream,
    intentional_close: Arc<AtomicBool>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReconnectInfo {
    pub pc_id: String,
    pub name: String,
}

struct ReconnectState {
    generation: u64,
    pc_id: String,
    name: String,
}

static LISTENING_PORT: AtomicU16 = AtomicU16::new(0);
static LISTENER_GEN: AtomicU64 = AtomicU64::new(0);
static SESSION_COUNTER: AtomicU64 = AtomicU64::new(1);
static RECONNECT_GEN: AtomicU64 = AtomicU64::new(1);
static SESSION_ACTIVE: AtomicBool = AtomicBool::new(false);
static ACTIVE_SESSION: OnceLock<Mutex<Option<SessionHandle>>> = OnceLock::new();
static RECONNECT_JOB: OnceLock<Mutex<Option<ReconnectState>>> = OnceLock::new();
static PROBE_STATUS: OnceLock<Mutex<HashMap<String, bool>>> = OnceLock::new();

fn session_mutex() -> &'static Mutex<Option<SessionHandle>> {
    ACTIVE_SESSION.get_or_init(|| Mutex::new(None))
}

fn reconnect_mutex() -> &'static Mutex<Option<ReconnectState>> {
    RECONNECT_JOB.get_or_init(|| Mutex::new(None))
}

fn probe_status_mutex() -> &'static Mutex<HashMap<String, bool>> {
    PROBE_STATUS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn current_reconnecting() -> Option<ReconnectInfo> {
    reconnect_mutex()
        .lock()
        .unwrap()
        .as_ref()
        .map(|r| ReconnectInfo {
            pc_id: r.pc_id.clone(),
            name: r.name.clone(),
        })
}

pub fn is_peer_probed_online(pc_id: &str) -> bool {
    probe_status_mutex()
        .lock()
        .unwrap()
        .get(pc_id)
        .copied()
        .unwrap_or(false)
}

pub fn cancel_reconnect(pc_id: &str) {
    RECONNECT_GEN.fetch_add(1, Ordering::SeqCst);
    let mut changed = false;
    {
        let mut guard = reconnect_mutex().lock().unwrap();
        if let Some(ref job) = *guard {
            if pc_id.is_empty() || job.pc_id == pc_id {
                *guard = None;
                changed = true;
            }
        }
    }
    if changed {
        crate::kvm::emit_state();
    }
}

fn apply_tcp_keepalive(stream: &TcpStream) {
    let ka = TcpKeepalive::new()
        .with_time(Duration::from_secs(5))
        .with_interval(Duration::from_secs(1));
    let _ = SockRef::from(stream).set_tcp_keepalive(&ka);
}

fn is_session_current(session_id: u64) -> bool {
    session_mutex()
        .lock()
        .unwrap()
        .as_ref()
        .map_or(false, |s| s.session_id == session_id)
}

pub fn listening_port() -> u16 {
    LISTENING_PORT.load(Ordering::SeqCst)
}

pub fn active_session() -> Option<ActiveSessionInfo> {
    session_mutex().lock().unwrap().as_ref().map(|s| s.info.clone())
}

/// Lock-free check whether a link is up (called from WH_MOUSE_LL on every mouse move).
pub fn has_session() -> bool {
    SESSION_ACTIVE.load(Ordering::Relaxed)
}

pub fn active_session_with_id() -> Option<(u64, ActiveSessionInfo)> {
    session_mutex()
        .lock()
        .unwrap()
        .as_ref()
        .map(|s| (s.session_id, s.info.clone()))
}

pub fn control_role() -> ControlRole {
    session_mutex()
        .lock()
        .unwrap()
        .as_ref()
        .map(|s| s.info.role)
        .unwrap_or(ControlRole::Idle)
}


pub fn set_control_role_reason(role: ControlRole, reason: &str) {
    let mut changed = false;
    let mut prev_role = ControlRole::Idle;
    let mut peer_name = String::new();
    let mut peer_id = String::new();
    {
        let mut guard = session_mutex().lock().unwrap();
        if let Some(sess) = guard.as_mut() {
            prev_role = sess.info.role;
            if sess.info.role != role {
                sess.info.role = role;
                changed = true;
            }
            peer_name = sess.info.name.clone();
            peer_id = sess.info.pc_id.clone();
        }
    }
    if changed {
        let why = if reason.is_empty() { "-" } else { reason };
        crate::kvm::diag_log(&format!(
            "role: {} -> {} ({}) [peer={}]",
            prev_role.as_str(),
            role.as_str(),
            why,
            peer_name
        ));
        crate::core::emit(
            "kvm-control",
            json!({
                "state": role.as_str(),
                "pcId": peer_id,
                "name": peer_name,
            }),
        );
        crate::kvm::emit_state();
    }
}

pub fn start_listener() {
    let gen = LISTENER_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let mut bound: Option<(TcpListener, u16)> = None;

    for port in PORT_RANGE_START..=PORT_RANGE_END {
        let addr = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, port));
        if let Ok(l) = TcpListener::bind(addr) {
            bound = Some((l, port));
            break;
        }
    }

    let Some((listener, port)) = bound else {
        LISTENING_PORT.store(0, Ordering::SeqCst);
        crate::core::log_launch("kvm listener failed to bind any TCP port in 53341..=53345");
        return;
    };

    let _ = listener.set_nonblocking(true);
    LISTENING_PORT.store(port, Ordering::SeqCst);

    std::thread::spawn(move || {
        while LISTENER_GEN.load(Ordering::SeqCst) == gen && crate::kvm::is_active() {
            match listener.accept() {
                Ok((mut stream, addr)) => {
                    if LISTENER_GEN.load(Ordering::SeqCst) != gen || !crate::kvm::is_active() {
                        break;
                    }
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_nodelay(true);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
                    std::thread::spawn(move || {
                        if let Ok(first) = read_json_frame(&mut stream, 16384) {
                            match first.get("mode").and_then(Value::as_str) {
                                Some("pair") => {
                                    crate::kvm::pairing::handle_incoming_tcp(stream, addr, first);
                                }
                                Some("link") => {
                                    handle_incoming_link(stream, addr, first);
                                }
                                Some("probe") => {
                                    if store::is_hidden() {
                                        let _ = write_json_frame(
                                            &mut stream,
                                            &json!({ "ok": false, "error": "Este computador está oculto na rede." }),
                                        );
                                    } else {
                                        let (my_id, _) = store::pc_identity();
                                        let _ = write_json_frame(
                                            &mut stream,
                                            &json!({ "ok": true, "pcId": my_id }),
                                        );
                                    }
                                }
                                _ => {}
                            }
                        }
                    });
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(80));
                }
                Err(_) => {
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
        if LISTENER_GEN.load(Ordering::SeqCst) == gen {
            LISTENING_PORT.store(0, Ordering::SeqCst);
        }
    });
}

pub fn stop_listener() {
    LISTENER_GEN.fetch_add(1, Ordering::SeqCst);
    LISTENING_PORT.store(0, Ordering::SeqCst);
    cancel_reconnect("");
    disconnect_current();
}

pub fn disconnect_current() {
    cancel_reconnect("");
    let prev = session_mutex().lock().unwrap().take();
    SESSION_ACTIVE.store(false, Ordering::SeqCst);
    if let Some(sess) = prev {
        if sess.info.role != ControlRole::Idle {
            crate::kvm::diag_log(&format!(
                "role: {} -> idle (desconexao) [peer={}]",
                sess.info.role.as_str(),
                sess.info.name
            ));
        }
        sess.intentional_close.store(true, Ordering::SeqCst);
        let peer_id = sess.info.pc_id.clone();

        // Send encrypted "bye" frame so the remote peer skips auto-reconnect.
        if let Ok(bye_bytes) = serde_json::to_vec(&json!({ "type": "bye" })) {
            let mut plain = Vec::with_capacity(1 + bye_bytes.len());
            plain.push(0x01);
            plain.extend_from_slice(&bye_bytes);
            let (lock, cvar) = &*sess.queue;
            let mut q = lock.lock().unwrap();
            if !q.closed {
                q.high.push_back(QueuedPayload::Raw(plain));
                cvar.notify_all();
            }
        }
        std::thread::sleep(Duration::from_millis(50));

        {
            let (lock, cvar) = &*sess.queue;
            let mut q = lock.lock().unwrap();
            q.closed = true;
            q.screen = None;
            q.video.clear();
            cvar.notify_all();
        }
        let _ = sess.stream.shutdown(std::net::Shutdown::Both);
        if store::is_temp_peer(&peer_id) {
            store::remove_temp_pc(&peer_id);
        }
        crate::kvm::dragdrop::cancel_active_drag(false);
        crate::kvm::vfiles::cancel_all_transfers();
        crate::kvm::capture::on_link_lost();
        crate::kvm::inject::on_link_lost();
        crate::kvm::screen::on_link_lost();
        crate::core::emit("kvm-control", json!({ "state": "idle" }));
        crate::kvm::emit_state();
    }
}

pub fn format_connect_error(
    target_name: &str,
    ip: &str,
    port: u16,
    err: &std::io::Error,
) -> String {
    let mut msg = match err.kind() {
        std::io::ErrorKind::TimedOut => format!(
            "{target_name} ({ip}:{port}) não respondeu a tempo. Confira se o outro PC está ligado, na mesma rede e se o Firewall de lá libera o Hawk."
        ),
        std::io::ErrorKind::ConnectionRefused => format!(
            "{target_name} ({ip}:{port}) recusou a conexão. Confira se o Compartilhamento de Teclado e Mouse está ligado lá."
        ),
        _ => format!("Não foi possível conectar a {target_name} ({ip}:{port}): {err}."),
    };
    let diag = crate::kvm::firewall::cached_diagnosis();
    if diag.estado != "ok" {
        msg.push_str("\nNeste PC, o Firewall do Windows ainda pode estar bloqueando o Hawk.");
    }
    msg
}

pub fn probe_peers() -> Value {
    if !crate::kvm::is_active() {
        probe_status_mutex().lock().unwrap().clear();
        return json!({});
    }

    let snap = store::snapshot();
    let temps = store::list_temp_pcs();
    let active_id = active_session().map(|s| s.pc_id);

    let mut targets: Vec<(String, String, u16)> = Vec::new();
    for p in &snap.paired {
        targets.push((p.pc_id.clone(), p.last_ip.clone(), if p.port == 0 { 53341 } else { p.port }));
    }
    for t in &temps {
        if !targets.iter().any(|x| x.0 == t.pc_id) {
            targets.push((t.pc_id.clone(), t.last_ip.clone(), if t.port == 0 { 53341 } else { t.port }));
        }
    }

    let mut handles = Vec::new();
    for (pc_id, ip, port) in targets {
        if active_id.as_deref() == Some(pc_id.as_str()) {
            handles.push(std::thread::spawn(move || (pc_id, true)));
            continue;
        }
        handles.push(std::thread::spawn(move || {
            let Ok(v4) = ip.trim().parse::<Ipv4Addr>() else {
                return (pc_id, false);
            };
            let addr = SocketAddr::V4(SocketAddrV4::new(v4, port));
            let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(900)) else {
                return (pc_id, false);
            };
            let _ = stream.set_nodelay(true);
            let _ = stream.set_read_timeout(Some(Duration::from_millis(900)));
            let _ = stream.set_write_timeout(Some(Duration::from_millis(900)));
            if write_json_frame(&mut stream, &json!({ "mode": "probe" })).is_err() {
                return (pc_id, false);
            }
            let Ok(resp) = read_json_frame(&mut stream, 4096) else {
                return (pc_id, false);
            };
            let matched = resp.get("ok").and_then(Value::as_bool) == Some(true)
                && resp.get("pcId").and_then(Value::as_str) == Some(pc_id.as_str());
            (pc_id, matched)
        }));
    }

    let mut result_map = serde_json::Map::new();
    let mut cache_map = HashMap::new();
    for h in handles {
        if let Ok((pc_id, online)) = h.join() {
            cache_map.insert(pc_id.clone(), online);
            result_map.insert(
                pc_id,
                Value::String(if online { "online" } else { "offline" }.to_string()),
            );
        }
    }
    *probe_status_mutex().lock().unwrap() = cache_map;
    crate::kvm::emit_state();
    Value::Object(result_map)
}

/// Non-blocking connect for UI (`kvm-connect`): immediately returns `{ ok: true, pending: true }`
/// and emits `kvm-connect-result` `{ pcId, ok, error }` from a background thread.
pub fn connect_to_peer_async(pc_id: &str) -> Value {
    if !crate::kvm::is_active() {
        return json!({ "ok": false, "error": "Compartilhamento de Teclado e Mouse indisponível." });
    }
    let Some((_, paired)) = store::get_paired_key(pc_id) else {
        return json!({ "ok": false, "error": "Computador não está pareado." });
    };
    if paired.last_ip.trim().is_empty() {
        return json!({ "ok": false, "error": "Informe o IP deste computador antes de conectar." });
    }

    let id = pc_id.to_string();
    std::thread::spawn(move || {
        let res = connect_to_peer(&id);
        let ok = res.get("ok").and_then(Value::as_bool).unwrap_or(false);
        let err = res
            .get("error")
            .and_then(Value::as_str)
            .map(|s| s.to_string());
        crate::core::emit(
            "kvm-connect-result",
            json!({
                "pcId": id,
                "ok": ok,
                "error": err,
            }),
        );
    });

    json!({ "ok": true, "pending": true })
}

/// Synchronous connect (kept for `screen.rs` compatibility) using only the saved IP and port (3s timeout).
pub fn connect_to_peer(pc_id: &str) -> Value {
    if !crate::kvm::is_active() {
        return json!({ "ok": false, "error": "Compartilhamento de Teclado e Mouse indisponível." });
    }
    let Some((longterm_key, paired)) = store::get_paired_key(pc_id) else {
        return json!({ "ok": false, "error": "Computador não está pareado." });
    };

    let clean_ip = paired.last_ip.trim();
    let target_port = if paired.port == 0 { PORT_RANGE_START } else { paired.port };
    let Ok(v4) = clean_ip.parse::<Ipv4Addr>() else {
        return json!({ "ok": false, "error": "Computador sem endereço IPv4 válido." });
    };
    let addr = SocketAddr::V4(SocketAddrV4::new(v4, target_port));

    let mut stream = match TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT) {
        Ok(s) => s,
        Err(e) => {
            return json!({
                "ok": false,
                "error": format_connect_error(&paired.name, clean_ip, target_port, &e)
            });
        }
    };

    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(4)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(4)));

    let mut c_nonce = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut c_nonce);
    let (my_id, my_name) = store::pc_identity();

    let hello = json!({
        "mode": "link",
        "pcId": my_id,
        "name": my_name,
        "port": listening_port(),
        "nonce": store::hex_encode(&c_nonce),
    });
    if let Err(e) = write_json_frame(&mut stream, &hello) {
        return json!({ "ok": false, "error": format!("Erro no handshake: {e}") });
    }

    let resp = match read_json_frame(&mut stream, 16384) {
        Ok(v) => v,
        Err(e) => return json!({ "ok": false, "error": format!("Handshake recusado: {e}") }),
    };
    if resp.get("ok").and_then(Value::as_bool) != Some(true) {
        let err = resp
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("Pareamento não reconhecido pelo outro computador.");
        return json!({ "ok": false, "error": err });
    }

    let Some(s_nonce_vec) = resp.get("nonce").and_then(Value::as_str).and_then(store::hex_decode) else {
        return json!({ "ok": false, "error": "Nonce inválido no handshake." });
    };
    if s_nonce_vec.len() != 32 {
        return json!({ "ok": false, "error": "Tamanho de nonce inválido." });
    }
    let mut s_nonce = [0u8; 32];
    s_nonce.copy_from_slice(&s_nonce_vec);

    let s_auth = resp.get("auth").and_then(Value::as_str).unwrap_or("");
    let (c2s_key, s2c_key, expected_c_auth, expected_s_auth) =
        derive_session_keys(&longterm_key, &c_nonce, &s_nonce);
    if s_auth != expected_s_auth {
        return json!({ "ok": false, "error": "Falha de autenticação HMAC do servidor." });
    }

    if let Err(e) = write_json_frame(&mut stream, &json!({ "auth": expected_c_auth })) {
        return json!({ "ok": false, "error": format!("Erro ao finalizar handshake: {e}") });
    }

    let peer_name = resp
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(&paired.name)
        .to_string();
    let peer_ip = peer_addr_ip_or(clean_ip, stream.peer_addr().ok());
    store::update_paired_peer_meta(pc_id, Some(&peer_name), Some(&peer_ip));

    spawn_encrypted_session(
        stream,
        pc_id.to_string(),
        peer_name,
        peer_ip,
        my_id,
        c2s_key,
        s2c_key,
    );
    json!({ "ok": true })
}

fn peer_addr_ip_or(fallback: &str, peer_addr: Option<SocketAddr>) -> String {
    peer_addr
        .map(|a| a.ip().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| fallback.to_string())
}

fn handle_incoming_link(mut stream: TcpStream, peer_addr: SocketAddr, init_frame: Value) {
    if !crate::kvm::is_active() {
        let _ = write_json_frame(
            &mut stream,
            &json!({ "ok": false, "error": "Compartilhamento de Teclado e Mouse indisponível." }),
        );
        return;
    }
    if store::is_hidden() {
        let _ = write_json_frame(
            &mut stream,
            &json!({ "ok": false, "error": "Este computador está oculto na rede." }),
        );
        return;
    }
    let c_id = init_frame.get("pcId").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let c_name = init_frame
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("Computador")
        .trim()
        .to_string();
    let Some(c_nonce_vec) = init_frame.get("nonce").and_then(Value::as_str).and_then(store::hex_decode) else {
        let _ = write_json_frame(&mut stream, &json!({ "ok": false, "error": "Nonce inválido." }));
        return;
    };
    if c_id.is_empty() || c_nonce_vec.len() != 32 {
        return;
    }

    let Some((longterm_key, _paired)) = store::get_paired_key(&c_id) else {
        let _ = write_json_frame(
            &mut stream,
            &json!({ "ok": false, "error": "Computador não está pareado neste destino." }),
        );
        return;
    };

    let mut c_nonce = [0u8; 32];
    c_nonce.copy_from_slice(&c_nonce_vec);
    let mut s_nonce = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut s_nonce);

    let (c2s_key, s2c_key, expected_c_auth, s_auth) =
        derive_session_keys(&longterm_key, &c_nonce, &s_nonce);
    let (my_id, my_name) = store::pc_identity();

    let reply = json!({
        "ok": true,
        "pcId": my_id,
        "name": my_name,
        "nonce": store::hex_encode(&s_nonce),
        "auth": s_auth,
    });
    if write_json_frame(&mut stream, &reply).is_err() {
        return;
    }

    let Ok(confirm) = read_json_frame(&mut stream, 16384) else { return };
    if confirm.get("auth").and_then(Value::as_str) != Some(expected_c_auth.as_str()) {
        return;
    }

    let peer_ip = peer_addr.ip().to_string();
    store::update_paired_peer_meta(&c_id, Some(&c_name), Some(&peer_ip));

    let client_id = c_id.clone();
    spawn_encrypted_session(stream, c_id, c_name, peer_ip, client_id, s2c_key, c2s_key);
}

fn derive_session_keys(
    longterm_key: &[u8; 32],
    c_nonce: &[u8; 32],
    s_nonce: &[u8; 32],
) -> ([u8; 32], [u8; 32], String, String) {
    let mut salt = Vec::with_capacity(64);
    salt.extend_from_slice(c_nonce);
    salt.extend_from_slice(s_nonce);

    let hk = Hkdf::<Sha256>::new(Some(&salt), longterm_key);
    let mut c2s = [0u8; 32];
    let mut s2c = [0u8; 32];
    let _ = hk.expand(b"hawk-kvm-session-c2s-v1", &mut c2s);
    let _ = hk.expand(b"hawk-kvm-session-s2c-v1", &mut s2c);

    let mut mac_c = <HmacSha256 as Mac>::new_from_slice(longterm_key).expect("HMAC");
    mac_c.update(b"hawk-kvm-c-auth-v1|");
    mac_c.update(c_nonce);
    mac_c.update(s_nonce);
    let c_auth = store::hex_encode(&mac_c.finalize().into_bytes());

    let mut mac_s = <HmacSha256 as Mac>::new_from_slice(longterm_key).expect("HMAC");
    mac_s.update(b"hawk-kvm-s-auth-v1|");
    mac_s.update(s_nonce);
    mac_s.update(c_nonce);
    let s_auth = store::hex_encode(&mac_s.finalize().into_bytes());

    (c2s, s2c, c_auth, s_auth)
}

fn spawn_encrypted_session(
    stream: TcpStream,
    peer_id: String,
    peer_name: String,
    peer_ip: String,
    client_pc_id: String,
    tx_key_bytes: [u8; 32],
    rx_key_bytes: [u8; 32],
) {
    apply_tcp_keepalive(&stream);

    let prev_to_close = {
        let mut guard = session_mutex().lock().unwrap();
        if let Some(existing) = guard.as_ref() {
            // Simultaneous opposite-direction tie-breaking: TCP client with lexicographically smaller pcId wins.
            // Only for a fresh session: an older one may be a dead link the other PC already gave up on.
            if existing.info.pc_id == peer_id
                && existing.started.elapsed() < TIE_BREAK_WINDOW
                && existing.client_pc_id != client_pc_id
                && existing.client_pc_id < client_pc_id
            {
                drop(guard);
                let _ = stream.shutdown(std::net::Shutdown::Both);
                return;
            }
        }
        guard.take()
    };

    if let Some(old) = prev_to_close {
        old.intentional_close.store(true, Ordering::SeqCst);
        {
            let (lock, cvar) = &*old.queue;
            let mut q = lock.lock().unwrap();
            q.closed = true;
            q.screen = None;
            q.video.clear();
            cvar.notify_all();
        }
        let _ = old.stream.shutdown(std::net::Shutdown::Both);
        crate::kvm::dragdrop::cancel_active_drag(false);
        crate::kvm::vfiles::cancel_all_transfers();
        crate::kvm::capture::on_link_lost();
        crate::kvm::inject::on_link_lost();
        crate::kvm::screen::on_link_lost();
    }

    cancel_reconnect("");

    let Ok(writer_stream) = stream.try_clone() else { return };
    let Ok(ctrl_stream) = stream.try_clone() else { return };

    let session_id = SESSION_COUNTER.fetch_add(1, Ordering::SeqCst);
    let queue = Arc::new((
        Mutex::new(OutboundQueue {
            high: VecDeque::new(),
            video: VecDeque::new(),
            screen: None,
            low: VecDeque::new(),
            closed: false,
        }),
        Condvar::new(),
    ));
    let intentional_close = Arc::new(AtomicBool::new(false));

    let info = ActiveSessionInfo {
        pc_id: peer_id.clone(),
        name: peer_name.clone(),
        ip: peer_ip,
        role: ControlRole::Idle,
        peer_edge_side: "left".to_string(),
    };

    {
        let mut guard = session_mutex().lock().unwrap();
        *guard = Some(SessionHandle {
            session_id,
            client_pc_id,
            started: Instant::now(),
            info,
            queue: queue.clone(),
            stream: ctrl_stream,
            intentional_close,
        });
        SESSION_ACTIVE.store(true, Ordering::SeqCst);
    }

    probe_status_mutex().lock().unwrap().insert(peer_id.clone(), true);
    crate::core::emit("kvm-control", json!({ "state": "idle", "pcId": peer_id, "name": peer_name }));
    crate::kvm::emit_state();

    // Send initial `hello` and `config` frames immediately
    send_hello_and_config();

    // Spawn writer + 1s heartbeat thread
    let q_writer = queue.clone();
    std::thread::spawn(move || {
        writer_loop(session_id, writer_stream, tx_key_bytes, q_writer);
    });

    // Spawn reader + 2s cursor loss + 9s timeout watchdog thread
    std::thread::spawn(move || {
        reader_loop(session_id, stream, rx_key_bytes);
    });
}

pub fn send_hello_and_config() {
    let (my_id, my_name) = store::pc_identity();
    let snap = store::snapshot();
    let monitors = crate::kvm::monitors::list_monitors();
    send_high_json(&json!({
        "type": "hello",
        "pcId": my_id,
        "name": my_name,
        "v": 1,
    }));
    send_high_json(&json!({
        "type": "config",
        "pcId": my_id,
        "name": my_name,
        "edge": snap.edge,
        "monitors": monitors,
    }));
}

pub(crate) fn encode_json_payload(val: &Value) -> Option<Vec<u8>> {
    let json_bytes = serde_json::to_vec(val).ok()?;
    let mut payload = Vec::with_capacity(1 + json_bytes.len());
    payload.push(0x01); // 0x01 = JSON message
    payload.extend_from_slice(&json_bytes);
    Some(payload)
}

pub(crate) fn encode_move_payload(dx: i32, dy: i32) -> Vec<u8> {
    // 0x03 = binary move: dx, dy as little-endian i32 (no JSON to build or parse)
    let mut p = Vec::with_capacity(9);
    p.push(0x03);
    p.extend_from_slice(&dx.to_le_bytes());
    p.extend_from_slice(&dy.to_le_bytes());
    p
}

/// Enqueues a high-priority JSON control/input frame (`enter`, `button`, `wheel`, `key`, `leave`, `release`, `config`, etc.).
pub fn send_high_json(val: &Value) {
    let Some(payload) = encode_json_payload(val) else { return };

    let guard = session_mutex().lock().unwrap();
    let Some(sess) = guard.as_ref() else { return };
    let (lock, cvar) = &*sess.queue;
    let mut q = lock.lock().unwrap();
    if !q.closed {
        q.high.push_back(QueuedPayload::Raw(payload));
        cvar.notify_one();
    }
}

/// Enqueues a high-priority relative mouse move `(dx, dy)` and coalesces consecutive pending moves.
pub fn send_mouse_move(dx: i32, dy: i32) {
    if dx == 0 && dy == 0 {
        return;
    }
    let guard = session_mutex().lock().unwrap();
    let Some(sess) = guard.as_ref() else { return };
    let (lock, cvar) = &*sess.queue;
    let mut q = lock.lock().unwrap();
    if q.closed {
        return;
    }
    if let Some(QueuedPayload::Move {
        dx: last_dx,
        dy: last_dy,
    }) = q.high.back_mut()
    {
        *last_dx += dx;
        *last_dy += dy;
    } else {
        q.high.push_back(QueuedPayload::Move { dx, dy });
    }
    cvar.notify_one();
}

/// Slices an H.264 video frame into `BULK_CHUNK_SIZE` `0x04` packets on the video lane so high-priority
/// mouse and keyboard events always preempt between chunks.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn send_video_frame(seq: u32, is_keyframe: bool, ts_ms: u32, data: &[u8]) -> bool {
    if data.is_empty() || data.len() + 64 > MAX_FRAME_LEN {
        return false;
    }
    let chunk_count = (data.len() + BULK_CHUNK_SIZE - 1) / BULK_CHUNK_SIZE;
    if chunk_count == 0 || chunk_count > u16::MAX as usize {
        return false;
    }
    let flags: u8 = if is_keyframe { 0x01 } else { 0x00 };
    let count_be = (chunk_count as u16).to_be_bytes();
    let seq_be = seq.to_be_bytes();
    let ts_be = ts_ms.to_be_bytes();

    let guard = session_mutex().lock().unwrap();
    let Some(sess) = guard.as_ref() else { return false };
    let (lock, cvar) = &*sess.queue;
    let mut q = lock.lock().unwrap();
    if q.closed {
        return false;
    }

    for (idx, slice) in data.chunks(BULK_CHUNK_SIZE).enumerate() {
        let mut pkt = Vec::with_capacity(14 + slice.len());
        pkt.push(0x04);
        pkt.extend_from_slice(&seq_be);
        pkt.extend_from_slice(&(idx as u16).to_be_bytes());
        pkt.extend_from_slice(&count_be);
        pkt.push(flags);
        pkt.extend_from_slice(&ts_be);
        pkt.extend_from_slice(slice);
        q.video.push_back(pkt);
    }
    cvar.notify_one();
    true
}

pub fn clear_video_queue() {
    let guard = session_mutex().lock().unwrap();
    if let Some(sess) = guard.as_ref() {
        let (lock, _) = &*sess.queue;
        let mut q = lock.lock().unwrap();
        q.video.clear();
        q.screen = None;
    }
}

/// Returns current queued video chunks and approximate unacked/pending video bytes in `q.video`.
/// Places a binary `0x02` `screen-frame` into the single-slot screen lane (replaces any unsent pending frame).
/// Drops frames whose encrypted size would exceed `MAX_FRAME_LEN`.
pub fn send_screen_frame(header: &Value, jpeg: &[u8]) -> bool {
    let Ok(hdr_bytes) = serde_json::to_vec(header) else { return false };
    if hdr_bytes.len() > u16::MAX as usize {
        return false;
    }
    let plain_len = 1 + 2 + hdr_bytes.len() + jpeg.len();
    // AEAD adds a 16-byte tag; reject oversized frames before queuing
    if plain_len + 16 > MAX_FRAME_LEN {
        return false;
    }

    let mut frame = Vec::with_capacity(plain_len);
    frame.push(0x02);
    frame.extend_from_slice(&(hdr_bytes.len() as u16).to_be_bytes());
    frame.extend_from_slice(&hdr_bytes);
    frame.extend_from_slice(jpeg);

    let guard = session_mutex().lock().unwrap();
    let Some(sess) = guard.as_ref() else { return false };
    let (lock, cvar) = &*sess.queue;
    let mut q = lock.lock().unwrap();
    if q.closed {
        return false;
    }
    q.screen = Some(frame);
    cvar.notify_one();
    true
}

/// Enqueues a low-priority JSON frame (e.g. `file-end` after all `file-chunk` frames, or large `clip-text`).
pub fn send_low_json(val: &Value) {
    let Ok(json_bytes) = serde_json::to_vec(val) else { return };
    let mut payload = Vec::with_capacity(1 + json_bytes.len());
    payload.push(0x01);
    payload.extend_from_slice(&json_bytes);

    let guard = session_mutex().lock().unwrap();
    let Some(sess) = guard.as_ref() else { return };
    let (lock, cvar) = &*sess.queue;
    let mut q = lock.lock().unwrap();
    if !q.closed {
        q.low.push_back(payload);
        cvar.notify_one();
    }
}

pub fn low_queue_len() -> usize {
    let guard = session_mutex().lock().unwrap();
    let Some(sess) = guard.as_ref() else { return 0 };
    let (lock, _) = &*sess.queue;
    let q = lock.lock().unwrap();
    q.low.len()
}

/// Enqueues a file data block on the low-priority queue, sliced into `BULK_CHUNK_SIZE` (16 KB) binary frames
/// so high-priority mouse and keyboard frames always preempt between chunks.
pub fn send_file_chunk(req_id: &str, offer_seq: u64, index: usize, offset: u64, data: &[u8]) {
    let guard = session_mutex().lock().unwrap();
    let Some(sess) = guard.as_ref() else { return };
    let (lock, cvar) = &*sess.queue;
    let mut q = lock.lock().unwrap();
    if q.closed {
        return;
    }

    let mut cur_off = offset;
    for slice in data.chunks(BULK_CHUNK_SIZE) {
        let header = json!({
            "type": "file-chunk",
            "reqId": req_id,
            "offerSeq": offer_seq,
            "index": index,
            "offset": cur_off,
        });
        if let Ok(hdr_bytes) = serde_json::to_vec(&header) {
            let hdr_len = (hdr_bytes.len() as u16).to_be_bytes();
            let mut frame = Vec::with_capacity(1 + 2 + hdr_bytes.len() + slice.len());
            frame.push(0x02);
            frame.extend_from_slice(&hdr_len);
            frame.extend_from_slice(&hdr_bytes);
            frame.extend_from_slice(slice);
            q.low.push_back(frame);
        }
        cur_off += slice.len() as u64;
    }
    cvar.notify_one();
}

fn make_nonce(seq: u64) -> Nonce {
    let mut n = [0u8; 12];
    n[4..12].copy_from_slice(&seq.to_be_bytes());
    *Nonce::from_slice(&n)
}

fn writer_loop(
    session_id: u64,
    mut stream: TcpStream,
    tx_key_bytes: [u8; 32],
    queue: Arc<(Mutex<OutboundQueue>, Condvar)>,
) {
    let cipher = ChaCha20Poly1305::new(Key::from_slice(&tx_key_bytes));
    let mut tx_seq: u64 = 0;
    let mut last_ping = Instant::now();
    let mut last_move_at = Instant::now() - MOVE_INTERVAL;
    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));

    loop {
        let next_payload: Option<Vec<u8>> = {
            let (lock, cvar) = &*queue;
            let mut q = lock.lock().unwrap();
            if q.high.is_empty()
                && q.video.is_empty()
                && q.screen.is_none()
                && q.low.is_empty()
                && !q.closed
            {
                let wait_dur = HEARTBEAT_INTERVAL.saturating_sub(last_ping.elapsed());
                if !wait_dur.is_zero() {
                    let (q_after, _) = cvar.wait_timeout(q, wait_dur).unwrap();
                    q = q_after;
                }
            }
            // a lone move waits out MOVE_INTERVAL so the next ones join it; anything queued behind it (a click,
            // a key) sends it at once, in order. Meanwhile the other lanes (video, screen, files) keep going.
            let lone_move_early = |q: &OutboundQueue| {
                q.high.len() == 1
                    && matches!(q.high.front(), Some(QueuedPayload::Move { .. }))
                    && last_move_at.elapsed() < MOVE_INTERVAL
            };
            while !q.closed
                && lone_move_early(&q)
                && q.video.is_empty()
                && q.screen.is_none()
                && q.low.is_empty()
            {
                let left = MOVE_INTERVAL.saturating_sub(last_move_at.elapsed());
                let (q_after, _) = cvar.wait_timeout(q, left).unwrap();
                q = q_after;
            }
            if q.closed {
                break;
            }
            let hold_move = lone_move_early(&q);
            if let Some(high_item) = if hold_move { None } else { q.high.pop_front() } {
                match high_item {
                    QueuedPayload::Move { dx, dy } => {
                        last_move_at = Instant::now();
                        Some(encode_move_payload(dx, dy))
                    }
                    QueuedPayload::Raw(raw) => Some(raw),
                }
            } else if let Some(video_chunk) = q.video.pop_front() {
                Some(video_chunk)
            } else if let Some(screen_frame) = q.screen.take() {
                Some(screen_frame)
            } else {
                q.low.pop_front()
            }
        };

        if let Some(plain) = next_payload {
            if write_encrypted_frame(&mut stream, &cipher, &mut tx_seq, &plain).is_err() {
                break;
            }
        }

        if last_ping.elapsed() >= HEARTBEAT_INTERVAL {
            last_ping = Instant::now();
            let ping_json = serde_json::to_vec(&json!({
                "type": "ping",
                "ts": crate::core::now_ms(),
            }))
            .unwrap_or_default();
            let mut plain = Vec::with_capacity(1 + ping_json.len());
            plain.push(0x01);
            plain.extend_from_slice(&ping_json);
            if write_encrypted_frame(&mut stream, &cipher, &mut tx_seq, &plain).is_err() {
                break;
            }
        }
    }

    drop_session_if_id(session_id);
}

fn write_encrypted_frame(
    stream: &mut TcpStream,
    cipher: &ChaCha20Poly1305,
    tx_seq: &mut u64,
    plain: &[u8],
) -> Result<(), String> {
    let seq = *tx_seq;
    *tx_seq = tx_seq.checked_add(1).ok_or_else(|| "Nonce overflow".to_string())?;
    let nonce = make_nonce(seq);
    let ciphertext = cipher
        .encrypt(&nonce, plain)
        .map_err(|_| "AEAD encrypt error".to_string())?;

    // header and body in one write: with TCP_NODELAY two writes went out as two packets for every mouse move
    let mut out = Vec::with_capacity(12 + ciphertext.len());
    out.extend_from_slice(&seq.to_be_bytes());
    out.extend_from_slice(&(ciphertext.len() as u32).to_be_bytes());
    out.extend_from_slice(&ciphertext);
    stream.write_all(&out).map_err(|e| e.to_string())?;
    Ok(())
}

#[derive(Default)]
struct VideoReassembly {
    seq: u32,
    count: u16,
    received: u16,
    flags: u8,
    ts: u32,
    chunks: Vec<Option<Vec<u8>>>,
    total_bytes: usize,
    last_completed_seq: u32,
}

impl VideoReassembly {
    fn reset_for(&mut self, seq: u32, count: u16, flags: u8, ts: u32) {
        self.seq = seq;
        self.count = count;
        self.received = 0;
        self.flags = flags;
        self.ts = ts;
        self.total_bytes = 0;
        self.chunks.clear();
        self.chunks.resize(count as usize, None);
    }

    fn ingest(&mut self, session_id: u64, pkt: &[u8]) {
        if pkt.len() < 14 {
            return;
        }
        let seq = u32::from_be_bytes([pkt[1], pkt[2], pkt[3], pkt[4]]);
        let idx = u16::from_be_bytes([pkt[5], pkt[6]]);
        let count = u16::from_be_bytes([pkt[7], pkt[8]]);
        let flags = pkt[9];
        let ts = u32::from_be_bytes([pkt[10], pkt[11], pkt[12], pkt[13]]);
        let body = &pkt[14..];

        if count == 0 || idx >= count || seq == 0 {
            return;
        }
        if seq <= self.last_completed_seq || (self.count > 0 && seq < self.seq) {
            return;
        }

        if self.count == 0 || seq > self.seq {
            if self.count > 0
                || (self.last_completed_seq > 0 && seq > self.last_completed_seq.saturating_add(1))
            {
                // Previous frame was incomplete or a whole sequence was skipped; reset decoder to next IDR
                crate::kvm::screen::handle_incoming_video_gap(session_id);
            }
            self.reset_for(seq, count, flags, ts);
        }

        if self.count != count {
            self.count = 0;
            crate::kvm::screen::handle_incoming_video_gap(session_id);
            return;
        }

        let slot = &mut self.chunks[idx as usize];
        if slot.is_none() {
            if self.total_bytes.saturating_add(body.len()) > MAX_FRAME_LEN {
                self.count = 0;
                self.chunks.clear();
                crate::kvm::screen::handle_incoming_video_gap(session_id);
                return;
            }
            self.total_bytes += body.len();
            *slot = Some(body.to_vec());
            self.received += 1;
        }

        if self.received == self.count {
            let mut full = Vec::with_capacity(self.total_bytes);
            for part in self.chunks.drain(..) {
                if let Some(bytes) = part {
                    full.extend_from_slice(&bytes);
                }
            }
            let done_seq = self.seq;
            let is_key = (self.flags & 0x01) != 0;
            let done_ts = self.ts;
            self.count = 0;
            self.received = 0;
            self.total_bytes = 0;
            self.last_completed_seq = done_seq;
            crate::kvm::screen::handle_incoming_video_frame(
                session_id, done_seq, is_key, done_ts, full,
            );
        }
    }
}

fn read_exact_tracked(
    stream: &mut TcpStream,
    buf: &mut [u8],
    session_id: u64,
    last_rx: &mut Instant,
    rx_loss_returned: &mut bool,
) -> Result<(), ()> {
    let mut offset = 0;
    while offset < buf.len() {
        if last_rx.elapsed() > HEARTBEAT_TIMEOUT {
            return Err(());
        }
        if !is_session_current(session_id) || !crate::kvm::is_active() {
            return Err(());
        }
        let end = (offset + 64 * 1024).min(buf.len());
        match stream.read(&mut buf[offset..end]) {
            Ok(0) => return Err(()),
            Ok(n) => {
                offset += n;
                *last_rx = Instant::now();
                if *rx_loss_returned {
                    // the cursor already came home during the silence: tell the other PC to drop its remote cursor too
                    *rx_loss_returned = false;
                    send_high_json(&json!({ "type": "release" }));
                }
            }
            Err(ref e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut =>
            {
                if !*rx_loss_returned
                    && last_rx.elapsed() >= CONTROL_RX_LOSS_TIMEOUT
                    && control_role() == ControlRole::Controlling
                {
                    *rx_loss_returned = true;
                    crate::kvm::capture::on_link_lost();
                }
            }
            Err(_) => return Err(()),
        }
    }
    Ok(())
}

fn reader_loop(session_id: u64, mut stream: TcpStream, rx_key_bytes: [u8; 32]) {
    let cipher = ChaCha20Poly1305::new(Key::from_slice(&rx_key_bytes));
    let mut expected_seq: u64 = 0;
    let mut last_rx = Instant::now();
    let mut rx_loss_returned = false;
    let mut video_reasm = VideoReassembly::default();
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));

    loop {
        let mut hdr = [0u8; 12];
        if read_exact_tracked(&mut stream, &mut hdr, session_id, &mut last_rx, &mut rx_loss_returned).is_err() {
            break;
        }

        let seq = u64::from_be_bytes([hdr[0], hdr[1], hdr[2], hdr[3], hdr[4], hdr[5], hdr[6], hdr[7]]);
        let ct_len = u32::from_be_bytes([hdr[8], hdr[9], hdr[10], hdr[11]]) as usize;

        // Out-of-order nonce or oversized frame immediately drops connection
        if seq != expected_seq || ct_len < 16 || ct_len > MAX_FRAME_LEN {
            break;
        }
        expected_seq += 1;

        let mut ct = vec![0u8; ct_len];
        if read_exact_tracked(&mut stream, &mut ct, session_id, &mut last_rx, &mut rx_loss_returned).is_err() {
            break;
        }

        let nonce = make_nonce(seq);
        let Ok(plain) = cipher.decrypt(&nonce, ct.as_ref()) else {
            // Decryption failure immediately drops connection
            break;
        };

        last_rx = Instant::now();
        rx_loss_returned = false;
        if plain.is_empty() {
            continue;
        }

        match plain[0] {
            0x01 => {
                if let Ok(val) = serde_json::from_slice::<Value>(&plain[1..]) {
                    dispatch_incoming_json(session_id, &val);
                }
            }
            0x03 => {
                if plain.len() >= 9 {
                    let dx = i32::from_le_bytes([plain[1], plain[2], plain[3], plain[4]]);
                    let dy = i32::from_le_bytes([plain[5], plain[6], plain[7], plain[8]]);
                    crate::kvm::inject::handle_remote_move(dx, dy);
                }
            }
            0x02 => {
                if plain.len() >= 3 {
                    let hdr_len = u16::from_be_bytes([plain[1], plain[2]]) as usize;
                    if plain.len() >= 3 + hdr_len {
                        if let Ok(hdr_json) = serde_json::from_slice::<Value>(&plain[3..3 + hdr_len]) {
                            let bin_slice = &plain[3 + hdr_len..];
                            dispatch_incoming_binary(session_id, &hdr_json, bin_slice);
                        }
                    }
                }
            }
            0x04 => {
                video_reasm.ingest(session_id, &plain);
            }
            _ => {}
        }
    }

    drop_session_if_id(session_id);
}

fn dispatch_incoming_json(session_id: u64, msg: &Value) {
    let Some(msg_type) = msg.get("type").and_then(Value::as_str) else { return };
    match msg_type {
        "ping" => {
            let ts = msg.get("ts").and_then(Value::as_i64).unwrap_or(0);
            send_high_json(&json!({ "type": "pong", "ts": ts }));
        }
        "pong" => {
            let ts = msg.get("ts").and_then(Value::as_i64).unwrap_or(0);
            if ts > 0 {
                let rtt = (crate::core::now_ms() - ts).max(0) as u64;
                crate::kvm::screen::update_link_rtt(rtt);
            }
        }
        "hello" | "config" => {
            let new_name = msg
                .get("name")
                .and_then(Value::as_str)
                .map(|s| s.trim().chars().take(40).collect::<String>())
                .filter(|s| !s.is_empty());
            let new_edge_side = msg
                .get("edge")
                .and_then(|e| e.get("side"))
                .and_then(Value::as_str)
                .map(|s| s.to_string());

            let mut changed = false;
            let mut peer_id = String::new();
            {
                let mut guard = session_mutex().lock().unwrap();
                if let Some(sess) = guard.as_mut() {
                    if sess.session_id == session_id {
                        peer_id = sess.info.pc_id.clone();
                        if let Some(ref n) = new_name {
                            if sess.info.name != *n {
                                sess.info.name = n.clone();
                                changed = true;
                            }
                        }
                        if let Some(ref side) = new_edge_side {
                            if sess.info.peer_edge_side != *side {
                                sess.info.peer_edge_side = side.clone();
                                changed = true;
                            }
                        }
                    }
                }
            }
            if let Some(ref n) = new_name {
                store::update_paired_peer_meta(&peer_id, Some(n), None);
            }
            if changed {
                crate::kvm::emit_state();
            }
        }
        "bye" => {
            let mut peer_id = String::new();
            {
                let guard = session_mutex().lock().unwrap();
                if let Some(sess) = guard.as_ref() {
                    if sess.session_id == session_id {
                        sess.intentional_close.store(true, Ordering::SeqCst);
                        peer_id = sess.info.pc_id.clone();
                    }
                }
            }
            if store::is_temp_peer(&peer_id) {
                store::remove_temp_pc(&peer_id);
            }
            drop_session_if_id(session_id);
        }
        "enter" => {
            let pos = msg.get("pos").and_then(Value::as_f64).unwrap_or(0.5);
            let (peer_id, peer_name) = active_session()
                .map(|s| (s.pc_id, s.name))
                .unwrap_or_else(|| (String::new(), "Computador".to_string()));
            crate::kvm::inject::handle_remote_enter(pos, &peer_id, &peer_name);
        }
        "move" => {
            let dx = msg.get("dx").and_then(Value::as_i64).unwrap_or(0) as i32;
            let dy = msg.get("dy").and_then(Value::as_i64).unwrap_or(0) as i32;
            crate::kvm::inject::handle_remote_move(dx, dy);
        }
        "button" => {
            let button = msg.get("button").and_then(Value::as_str).unwrap_or("left");
            let down = msg.get("down").and_then(Value::as_bool).unwrap_or(false);
            crate::kvm::inject::handle_remote_button(button, down);
        }
        "wheel" => {
            let delta = msg.get("delta").and_then(Value::as_i64).unwrap_or(0) as i32;
            let horizontal = msg.get("horizontal").and_then(Value::as_bool).unwrap_or(false);
            crate::kvm::inject::handle_remote_wheel(delta, horizontal);
        }
        "key" => {
            let vk = msg.get("vk").and_then(Value::as_u64).unwrap_or(0) as u16;
            let scan = msg.get("scan").and_then(Value::as_u64).unwrap_or(0) as u16;
            let down = msg.get("down").and_then(Value::as_bool).unwrap_or(false);
            let extended = msg.get("extended").and_then(Value::as_bool).unwrap_or(false);
            crate::kvm::inject::handle_remote_key(vk, scan, down, extended);
        }
        "leave" => {
            let pos = msg.get("pos").and_then(Value::as_f64).unwrap_or(0.5);
            crate::kvm::capture::handle_remote_leave(pos);
        }
        "release" => {
            crate::kvm::dragdrop::cancel_active_drag(false);
            crate::kvm::capture::on_remote_release();
            crate::kvm::inject::on_remote_release();
        }
        "owner-pause" => {
            let paused = msg.get("paused").and_then(Value::as_bool).unwrap_or(false);
            let peer_name = active_session()
                .map(|s| s.name)
                .unwrap_or_else(|| "Outro PC".to_string());
            if paused {
                let notice = format!("{peer_name} está usando o mouse dele, aguardando…");
                crate::kvm::diag_log(&format!("remote owner pause: {notice}"));
                crate::core::emit("kvm-owner-pause", json!({ "paused": true, "name": peer_name, "message": notice }));
            } else {
                crate::kvm::diag_log(&format!("remote owner pause ended [peer={peer_name}]"));
                crate::core::emit("kvm-owner-pause", json!({ "paused": false, "name": peer_name }));
            }
        }
        "clip-text" => {
            crate::kvm::clipboard::handle_incoming_clip_text(msg);
        }
        "clip-offer" => {
            crate::kvm::clipboard::handle_incoming_clip_offer(msg);
        }
        "file-req" => {
            crate::kvm::vfiles::handle_file_req(msg);
        }
        "file-end" => {
            crate::kvm::vfiles::handle_file_end(msg);
        }
        "file-err" => {
            crate::kvm::vfiles::handle_file_err(msg);
        }
        "file-cancel" => {
            crate::kvm::vfiles::handle_file_cancel(msg);
        }
        "drag-begin" => {
            crate::kvm::dragdrop::handle_incoming_drag_begin(msg);
        }
        "drag-cancel" => {
            crate::kvm::dragdrop::handle_incoming_drag_cancel();
        }
        "screen-req" => {
            crate::kvm::screen::handle_incoming_req(session_id, msg);
        }
        "screen-answer" => {
            crate::kvm::screen::handle_incoming_answer(session_id, msg);
        }
        "screen-monitors" => {
            crate::kvm::screen::handle_incoming_monitors(session_id, msg);
        }
        "screen-select" => {
            crate::kvm::screen::handle_incoming_select(session_id, msg);
        }
        "screen-ack" => {
            crate::kvm::screen::handle_incoming_ack(session_id, msg);
        }
        "screen-stop" => {
            crate::kvm::screen::handle_incoming_stop(session_id, msg);
        }
        "screen-meta" => {
            crate::kvm::screen::handle_incoming_meta(session_id, msg);
        }
        "screen-keyframe" => {
            crate::kvm::screen::handle_incoming_keyframe(session_id);
        }
        "screen-cursor" => {
            crate::kvm::screen::handle_incoming_cursor(session_id, msg);
        }
        "screen-control" => {
            crate::kvm::screen::handle_incoming_control(session_id, msg);
        }
        "abs-move" => {
            crate::kvm::screen::handle_incoming_abs_move(session_id, msg);
        }
        _ => {}
    }
}

fn dispatch_incoming_binary(session_id: u64, hdr: &Value, chunk: &[u8]) {
    let Some(msg_type) = hdr.get("type").and_then(Value::as_str) else { return };
    match msg_type {
        "file-chunk" => crate::kvm::vfiles::handle_file_chunk(hdr, chunk),
        "screen-frame" => crate::kvm::screen::handle_incoming_frame(session_id, hdr, chunk),
        _ => {}
    }
}

fn start_reconnect_loop(pc_id: String, name: String) {
    let gen = RECONNECT_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    {
        let mut guard = reconnect_mutex().lock().unwrap();
        *guard = Some(ReconnectState {
            generation: gen,
            pc_id: pc_id.clone(),
            name: name.clone(),
        });
    }
    crate::kvm::emit_state();

    std::thread::spawn(move || {
        let started = Instant::now();
        let mut idx = 0usize;

        while started.elapsed() < RECONNECT_MAX_DURATION {
            if RECONNECT_GEN.load(Ordering::SeqCst) != gen
                || !crate::kvm::is_active()
                || has_session()
                || store::get_paired_key(&pc_id).is_none()
            {
                break;
            }

            let delay_s = RECONNECT_DELAYS_SECS
                .get(idx)
                .copied()
                .unwrap_or(10);
            idx = idx.saturating_add(1);

            let wait_start = Instant::now();
            while wait_start.elapsed() < Duration::from_secs(delay_s) {
                if RECONNECT_GEN.load(Ordering::SeqCst) != gen
                    || !crate::kvm::is_active()
                    || has_session()
                {
                    break;
                }
                std::thread::sleep(Duration::from_millis(200));
            }

            if RECONNECT_GEN.load(Ordering::SeqCst) != gen
                || !crate::kvm::is_active()
                || has_session()
                || started.elapsed() >= RECONNECT_MAX_DURATION
            {
                break;
            }

            let res = connect_to_peer(&pc_id);
            if res.get("ok").and_then(Value::as_bool) == Some(true) || has_session() {
                break;
            }
        }

        let mut cleared = false;
        {
            let mut guard = reconnect_mutex().lock().unwrap();
            if guard.as_ref().map_or(false, |j| j.generation == gen) {
                *guard = None;
                cleared = true;
            }
        }
        if cleared {
            crate::kvm::emit_state();
        }
    });
}

fn drop_session_if_id(session_id: u64) {
    let removed = {
        let mut guard = session_mutex().lock().unwrap();
        if guard.as_ref().map_or(false, |s| s.session_id == session_id) {
            let s = guard.take();
            SESSION_ACTIVE.store(false, Ordering::SeqCst);
            s
        } else {
            None
        }
    };
    if let Some(sess) = removed {
        let intentional = sess.intentional_close.load(Ordering::SeqCst);
        let peer_id = sess.info.pc_id.clone();
        let peer_name = sess.info.name.clone();
        if sess.info.role != ControlRole::Idle {
            crate::kvm::diag_log(&format!(
                "role: {} -> idle ({}) [peer={}]",
                sess.info.role.as_str(),
                if intentional { "desconexao" } else { "queda" },
                peer_name
            ));
            // the notch's "the mouse is on the other PC" notice must go away when the link drops too
            crate::core::emit(
                "kvm-control",
                json!({ "state": ControlRole::Idle.as_str(), "pcId": peer_id, "name": peer_name }),
            );
        }
        {
            let (lock, cvar) = &*sess.queue;
            let mut q = lock.lock().unwrap();
            q.closed = true;
            q.screen = None;
            q.video.clear();
            cvar.notify_all();
        }
        let _ = sess.stream.shutdown(std::net::Shutdown::Both);
        crate::kvm::dragdrop::cancel_active_drag(false);
        crate::kvm::vfiles::cancel_all_transfers();
        crate::kvm::capture::on_link_lost();
        crate::kvm::inject::on_link_lost();
        crate::kvm::screen::on_link_lost();
        crate::core::emit("kvm-control", json!({ "state": "idle" }));

        if !intentional && crate::kvm::is_active() && store::get_paired_key(&peer_id).is_some() {
            start_reconnect_loop(peer_id, peer_name);
        } else {
            crate::kvm::emit_state();
        }
    }
}

#[cfg(test)]
mod wire_tests {
    use super::*;

    #[test]
    fn wire_frame_bytes_match_windows_protocol_invariance() {
        let enter = encode_json_payload(&json!({ "type": "enter", "pos": 0.5 })).unwrap();
        assert_eq!(enter[0], 0x01);
        assert_eq!(
            std::str::from_utf8(&enter[1..]).unwrap(),
            r#"{"type":"enter","pos":0.5}"#
        );

        let mv = encode_move_payload(-12, 340);
        assert_eq!(
            mv,
            vec![0x03, 0xf4, 0xff, 0xff, 0xff, 0x54, 0x01, 0x00, 0x00]
        );

        let key = encode_json_payload(&json!({
            "type": "key",
            "vk": 0xBAu16,
            "scan": 0x27u16,
            "down": true,
            "extended": false
        }))
        .unwrap();
        assert_eq!(key[0], 0x01);
        assert_eq!(
            std::str::from_utf8(&key[1..]).unwrap(),
            r#"{"type":"key","vk":186,"scan":39,"down":true,"extended":false}"#
        );

        let leave = encode_json_payload(&json!({ "type": "leave", "pos": 0.25 })).unwrap();
        assert_eq!(leave[0], 0x01);
        assert_eq!(
            std::str::from_utf8(&leave[1..]).unwrap(),
            r#"{"type":"leave","pos":0.25}"#
        );
    }
}
