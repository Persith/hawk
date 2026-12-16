//! Secure X25519 pairing over TCP with 6-digit confirmation code, HKDF-SHA256 key derivation,
//! 60-second expiration, per-IP rate limiting, and window auto-open on incoming requests.

use crate::kvm::store;
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use rand::RngCore;
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use x25519_dalek::{PublicKey, StaticSecret};

type HmacSha256 = Hmac<Sha256>;

const PAIR_TIMEOUT_SECS: u64 = 60;
const RATE_LIMIT_MS: i64 = 4000;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingIncomingPair {
    pub req_id: String,
    pub pc_id: String,
    pub name: String,
    pub ip: String,
    pub code: String,
    pub expires_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingOutgoingPair {
    pub req_id: String,
    pub pc_id: String,
    pub name: String,
    pub ip: String,
    pub code: String,
    pub expires_at: i64,
}

struct IncomingDecisionSlot {
    info: PendingIncomingPair,
    decision: Option<String>,
}

static INCOMING_SLOT: OnceLock<Mutex<Option<IncomingDecisionSlot>>> = OnceLock::new();
static OUTGOING_SLOT: OnceLock<Mutex<Option<PendingOutgoingPair>>> = OnceLock::new();
static IP_RATE_LIMIT: OnceLock<Mutex<HashMap<String, i64>>> = OnceLock::new();

fn incoming_mutex() -> &'static Mutex<Option<IncomingDecisionSlot>> {
    INCOMING_SLOT.get_or_init(|| Mutex::new(None))
}

fn outgoing_mutex() -> &'static Mutex<Option<PendingOutgoingPair>> {
    OUTGOING_SLOT.get_or_init(|| Mutex::new(None))
}

fn rate_mutex() -> &'static Mutex<HashMap<String, i64>> {
    IP_RATE_LIMIT.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn current_incoming() -> Option<PendingIncomingPair> {
    let now = crate::core::now_ms();
    let mut guard = incoming_mutex().lock().unwrap();
    if let Some(slot) = guard.as_ref() {
        if slot.info.expires_at > now && slot.decision.is_none() {
            return Some(slot.info.clone());
        }
    }
    if guard.as_ref().map_or(false, |s| s.info.expires_at <= now) {
        *guard = None;
    }
    None
}

pub fn current_outgoing() -> Option<PendingOutgoingPair> {
    let now = crate::core::now_ms();
    let mut guard = outgoing_mutex().lock().unwrap();
    if let Some(out) = guard.as_ref() {
        if out.expires_at > now {
            return Some(out.clone());
        }
    }
    *guard = None;
    None
}

pub fn clear_all() {
    *incoming_mutex().lock().unwrap() = None;
    *outgoing_mutex().lock().unwrap() = None;
}

/// Derives the 6-digit verification code and 32-byte long-term key from the X25519 shared secret and both public keys.
fn derive_code_and_key(
    shared_secret: &[u8; 32],
    init_pub: &[u8; 32],
    resp_pub: &[u8; 32],
    init_id: &str,
    resp_id: &str,
) -> (String, [u8; 32]) {
    let mut hasher = Sha256::new();
    hasher.update(b"hawk-kvm-pair-code-v1");
    hasher.update(shared_secret);
    hasher.update(init_pub);
    hasher.update(resp_pub);
    let digest = hasher.finalize();
    let raw_num = u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]) % 1_000_000;
    let code = format!("{:06}", raw_num);

    let mut salt = Vec::with_capacity(64);
    salt.extend_from_slice(init_pub);
    salt.extend_from_slice(resp_pub);
    let hk = Hkdf::<Sha256>::new(Some(&salt), shared_secret);
    let info = format!("hawk-kvm-longterm-v1|{init_id}|{resp_id}");
    let mut okm = [0u8; 32];
    let _ = hk.expand(info.as_bytes(), &mut okm);
    (code, okm)
}

fn compute_accept_proof(key: &[u8; 32], req_id: &str, resp_id: &str, modo: &str) -> String {
    let mut mac = <HmacSha256 as Mac>::new_from_slice(key).expect("HMAC key");
    mac.update(b"hawk-kvm-pair-accept-v1|");
    mac.update(req_id.as_bytes());
    mac.update(b"|");
    mac.update(resp_id.as_bytes());
    mac.update(b"|");
    mac.update(modo.as_bytes());
    store::hex_encode(&mac.finalize().into_bytes())
}

pub fn write_json_frame(stream: &mut TcpStream, val: &Value) -> Result<(), String> {
    let data = serde_json::to_vec(val).map_err(|e| e.to_string())?;
    let len = (data.len() as u32).to_be_bytes();
    stream.write_all(&len).map_err(|e| e.to_string())?;
    stream.write_all(&data).map_err(|e| e.to_string())?;
    stream.flush().map_err(|e| e.to_string())
}

pub fn read_json_frame(stream: &mut TcpStream, max_len: usize) -> Result<Value, String> {
    let mut len_buf = [0u8; 4];
    stream.read_exact(&mut len_buf).map_err(|e| e.to_string())?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if len == 0 || len > max_len {
        return Err("Frame JSON inválido".to_string());
    }
    let mut buf = vec![0u8; len];
    stream.read_exact(&mut buf).map_err(|e| e.to_string())?;
    serde_json::from_slice(&buf).map_err(|e| e.to_string())
}

/// Initiates pairing directly by IPv4 and TCP port (default 53341).
pub fn start_pair_request(ip: &str, porta: u16, nome: &str) -> Value {
    if !crate::kvm::is_active() {
        return json!({ "ok": false, "error": "Compartilhamento de Teclado e Mouse indisponível." });
    }
    if current_outgoing().is_some() {
        return json!({ "ok": false, "error": "Já existe um pedido de pareamento em andamento." });
    }

    let clean_ip = ip.trim();
    let Ok(v4) = clean_ip.parse::<std::net::Ipv4Addr>() else {
        return json!({ "ok": false, "error": "Endereço IP inválido. Informe um IPv4 como 192.168.1.50." });
    };
    let target_port = if porta == 0 { 53341 } else { porta };
    let typed_name: String = nome
        .chars()
        .filter(|c| *c != '\r' && *c != '\n')
        .collect::<String>()
        .trim()
        .chars()
        .take(40)
        .collect();
    let addr = SocketAddr::V4(std::net::SocketAddrV4::new(v4, target_port));

    let mut stream = match TcpStream::connect_timeout(&addr, Duration::from_secs(4)) {
        Ok(s) => s,
        Err(e) => {
            let label = if typed_name.is_empty() { clean_ip } else { &typed_name };
            return json!({
                "ok": false,
                "error": crate::kvm::link::format_connect_error(label, clean_ip, target_port, &e)
            });
        }
    };
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(6)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(6)));

    let mut secret_bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut secret_bytes);
    let my_secret = StaticSecret::from(secret_bytes);
    let my_pub = PublicKey::from(&my_secret);

    let (my_id, my_name) = store::pc_identity();
    let req_id = store::random_hex(12);
    let init_frame = json!({
        "mode": "pair",
        "reqId": req_id,
        "pcId": my_id,
        "name": my_name,
        "port": crate::kvm::link::listening_port(),
        "pubKey": store::hex_encode(my_pub.as_bytes()),
    });

    if let Err(e) = write_json_frame(&mut stream, &init_frame) {
        return json!({ "ok": false, "error": format!("Falha ao enviar pedido: {e}") });
    }

    let challenge = match read_json_frame(&mut stream, 16384) {
        Ok(v) => v,
        Err(e) => return json!({ "ok": false, "error": format!("O outro computador não respondeu ao pareamento: {e}") }),
    };

    if challenge.get("ok").and_then(Value::as_bool) == Some(false) {
        let err = challenge
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("Pedido recusado pelo outro computador.");
        return json!({ "ok": false, "error": err });
    }

    let resp_id = challenge.get("pcId").and_then(Value::as_str).unwrap_or("").trim().to_string();
    if resp_id.is_empty() || resp_id == my_id {
        return json!({
            "ok": false,
            "error": if resp_id == my_id {
                "Esse IP aponta para este próprio computador."
            } else {
                "Resposta de identificação inválida do outro computador."
            }
        });
    }
    let resp_name = challenge
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("Computador")
        .trim()
        .chars()
        .take(40)
        .collect::<String>();
    let display_name = if typed_name.is_empty() {
        if resp_name.is_empty() { "Computador".to_string() } else { resp_name }
    } else {
        typed_name
    };
    let Some(resp_pub_vec) = challenge.get("pubKey").and_then(Value::as_str).and_then(store::hex_decode) else {
        return json!({ "ok": false, "error": "Chave pública inválida recebida do outro computador." });
    };
    if resp_pub_vec.len() != 32 {
        return json!({ "ok": false, "error": "Tamanho de chave X25519 inválido." });
    }
    let mut resp_pub_bytes = [0u8; 32];
    resp_pub_bytes.copy_from_slice(&resp_pub_vec);
    let resp_pub = PublicKey::from(resp_pub_bytes);

    let shared = my_secret.diffie_hellman(&resp_pub);
    let (code, longterm_key) = derive_code_and_key(
        shared.as_bytes(),
        my_pub.as_bytes(),
        resp_pub.as_bytes(),
        &my_id,
        &resp_id,
    );

    let expires_at = crate::core::now_ms() + (PAIR_TIMEOUT_SECS as i64) * 1000;
    let outgoing = PendingOutgoingPair {
        req_id: req_id.clone(),
        pc_id: resp_id.clone(),
        name: display_name.clone(),
        ip: clean_ip.to_string(),
        code: code.clone(),
        expires_at,
    };
    *outgoing_mutex().lock().unwrap() = Some(outgoing.clone());
    crate::kvm::emit_state();

    let req_id_wait = req_id.clone();
    let peer_ip = clean_ip.to_string();
    let save_name = display_name.clone();
    std::thread::spawn(move || {
        let _ = stream.set_read_timeout(Some(Duration::from_millis(400)));
        let start = Instant::now();
        let mut decision_frame: Option<Value> = None;

        while start.elapsed() < Duration::from_secs(PAIR_TIMEOUT_SECS) {
            let still_active = outgoing_mutex()
                .lock()
                .unwrap()
                .as_ref()
                .map_or(false, |o| o.req_id == req_id_wait);
            if !still_active || !crate::kvm::is_active() {
                let _ = write_json_frame(&mut stream, &json!({ "step": "cancel" }));
                return;
            }

            match read_json_frame(&mut stream, 16384) {
                Ok(frame) => {
                    decision_frame = Some(frame);
                    break;
                }
                Err(_) => {
                    // Timeout tick or stream closed
                }
            }
        }

        // Clear outgoing slot if it still belongs to this request
        {
            let mut guard = outgoing_mutex().lock().unwrap();
            if guard.as_ref().map_or(false, |o| o.req_id == req_id_wait) {
                *guard = None;
            }
        }

        let Some(frame) = decision_frame else {
            crate::core::emit(
                "kvm-pair-result",
                json!({
                    "ok": false,
                    "reqId": req_id_wait,
                    "pcId": resp_id,
                    "name": save_name,
                    "error": "Tempo esgotado aguardando aprovação no outro computador."
                }),
            );
            crate::kvm::emit_state();
            return;
        };

        let accepted = frame.get("accepted").and_then(Value::as_bool).unwrap_or(false);
        let modo = frame.get("modo").and_then(Value::as_str).unwrap_or("save");
        let valid_modo = matches!(modo, "once" | "save");
        let proof = frame.get("proof").and_then(Value::as_str).unwrap_or("");
        let expected_proof = compute_accept_proof(&longterm_key, &req_id_wait, &resp_id, modo);

        if accepted && valid_modo && proof == expected_proof {
            if modo == "once" {
                store::save_temp_pc(&resp_id, &save_name, &peer_ip, target_port, &longterm_key);
                crate::core::emit(
                    "kvm-pair-result",
                    json!({
                        "ok": true,
                        "reqId": req_id_wait,
                        "pcId": resp_id,
                        "name": save_name,
                        "modo": "once"
                    }),
                );
                crate::kvm::emit_state();
                let target_id = resp_id.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(300));
                    let _ = crate::kvm::link::connect_to_peer(&target_id);
                });
                return;
            }

            if let Err(e) = store::save_paired_pc(&resp_id, &save_name, &peer_ip, target_port, &longterm_key) {
                crate::core::emit(
                    "kvm-pair-result",
                    json!({ "ok": false, "reqId": req_id_wait, "error": e }),
                );
            } else {
                crate::core::emit(
                    "kvm-pair-result",
                    json!({
                        "ok": true,
                        "reqId": req_id_wait,
                        "pcId": resp_id,
                        "name": save_name,
                        "modo": "save"
                    }),
                );
                crate::kvm::emit_state();
                // Automatically connect after pairing succeeds
                let target_id = resp_id.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(300));
                    let _ = crate::kvm::link::connect_to_peer(&target_id);
                });
                return;
            }
        } else {
            let reason = frame
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("Pareamento recusado pelo outro computador.");
            crate::core::emit(
                "kvm-pair-result",
                json!({
                    "ok": false,
                    "reqId": req_id_wait,
                    "pcId": resp_id,
                    "name": save_name,
                    "error": reason
                }),
            );
        }
        crate::kvm::emit_state();
    });

    json!({
        "ok": true,
        "reqId": req_id,
        "pcId": outgoing.pc_id,
        "name": outgoing.name,
        "code": code,
        "expiresAt": expires_at,
    })
}

pub fn cancel_outgoing_pair() -> Value {
    let removed = outgoing_mutex().lock().unwrap().take();
    crate::kvm::emit_state();
    json!({ "ok": removed.is_some() })
}

pub fn answer_incoming_pair(req_id: &str, modo: &str) -> Value {
    let clean_modo = match modo.trim() {
        "once" => "once",
        "save" => "save",
        "reject" => "reject",
        _ => return json!({ "ok": false, "error": "Modo de resposta inválido." }),
    };
    let mut guard = incoming_mutex().lock().unwrap();
    let Some(slot) = guard.as_mut() else {
        return json!({ "ok": false, "error": "Pedido de pareamento expirado ou inexistente." });
    };
    if !req_id.is_empty() && slot.info.req_id != req_id {
        return json!({ "ok": false, "error": "ID do pedido não corresponde." });
    }
    slot.decision = Some(clean_modo.to_string());
    json!({ "ok": true })
}

/// Handles an incoming TCP connection whose first JSON frame has `"mode": "pair"`.
pub fn handle_incoming_tcp(mut stream: TcpStream, peer_addr: SocketAddr, init_frame: Value) {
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

    let peer_ip = peer_addr.ip().to_string();
    let now = crate::core::now_ms();

    // Per-IP rate limiting against consecutive requests
    {
        let mut rate = rate_mutex().lock().unwrap();
        if let Some(&last_ms) = rate.get(&peer_ip) {
            if now - last_ms < RATE_LIMIT_MS {
                let _ = write_json_frame(
                    &mut stream,
                    &json!({ "ok": false, "error": "Aguarde alguns segundos antes de tentar parear novamente." }),
                );
                return;
            }
        }
        rate.insert(peer_ip.clone(), now);
    }

    if current_incoming().is_some() {
        let _ = write_json_frame(
            &mut stream,
            &json!({ "ok": false, "error": "Este computador já está respondendo a outro pedido de pareamento." }),
        );
        return;
    }

    let req_id = init_frame.get("reqId").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let init_id = init_frame.get("pcId").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let init_port = init_frame
        .get("port")
        .and_then(Value::as_u64)
        .and_then(|p| u16::try_from(p).ok())
        .filter(|&p| p > 0)
        .unwrap_or(53341);
    let init_name: String = init_frame
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("Computador")
        .trim()
        .chars()
        .take(40)
        .collect();
    let Some(init_pub_vec) = init_frame.get("pubKey").and_then(Value::as_str).and_then(store::hex_decode) else {
        let _ = write_json_frame(&mut stream, &json!({ "ok": false, "error": "Chave pública ausente." }));
        return;
    };
    if req_id.is_empty() || init_id.is_empty() || init_pub_vec.len() != 32 {
        let _ = write_json_frame(&mut stream, &json!({ "ok": false, "error": "Pedido de pareamento malformado." }));
        return;
    }
    if init_id == store::pc_identity().0 {
        let _ = write_json_frame(&mut stream, &json!({ "ok": false, "error": "Esse IP aponta para este próprio computador." }));
        return;
    }

    let mut init_pub_bytes = [0u8; 32];
    init_pub_bytes.copy_from_slice(&init_pub_vec);
    let init_pub = PublicKey::from(init_pub_bytes);

    let mut secret_bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut secret_bytes);
    let resp_secret = StaticSecret::from(secret_bytes);
    let resp_pub = PublicKey::from(&resp_secret);

    let (my_id, my_name) = store::pc_identity();
    let shared = resp_secret.diffie_hellman(&init_pub);
    let (code, longterm_key) = derive_code_and_key(
        shared.as_bytes(),
        init_pub.as_bytes(),
        resp_pub.as_bytes(),
        &init_id,
        &my_id,
    );

    let challenge = json!({
        "ok": true,
        "step": "challenge",
        "reqId": req_id,
        "pcId": my_id,
        "name": my_name,
        "pubKey": store::hex_encode(resp_pub.as_bytes()),
    });
    if write_json_frame(&mut stream, &challenge).is_err() {
        return;
    }

    let expires_at = now + (PAIR_TIMEOUT_SECS as i64) * 1000;
    let info = PendingIncomingPair {
        req_id: req_id.clone(),
        pc_id: init_id.clone(),
        name: if init_name.is_empty() { "Computador".to_string() } else { init_name.clone() },
        ip: peer_ip.clone(),
        code: code.clone(),
        expires_at,
    };

    {
        let mut guard = incoming_mutex().lock().unwrap();
        *guard = Some(IncomingDecisionSlot {
            info: info.clone(),
            decision: None,
        });
    }

    // Open the Compartilhamento de Mouse window on the destination PC and emit the modal event
    std::thread::spawn(crate::kvm_window::open);
    crate::core::emit("kvm-pair-incoming", &info);
    crate::kvm::emit_state();

    let start = Instant::now();
    let mut user_decision: Option<String> = None;

    while start.elapsed() < Duration::from_secs(PAIR_TIMEOUT_SECS) {
        if !crate::kvm::is_active() {
            break;
        }
        {
            let guard = incoming_mutex().lock().unwrap();
            match guard.as_ref() {
                Some(slot) if slot.info.req_id == req_id => {
                    if let Some(ref d) = slot.decision {
                        user_decision = Some(d.clone());
                        break;
                    }
                }
                _ => break,
            }
        }
        std::thread::sleep(Duration::from_millis(120));
    }

    // Clear incoming slot
    {
        let mut guard = incoming_mutex().lock().unwrap();
        if guard.as_ref().map_or(false, |s| s.info.req_id == req_id) {
            *guard = None;
        }
    }

    match user_decision.as_deref() {
        Some("once") => {
            store::save_temp_pc(&init_id, &info.name, &peer_ip, init_port, &longterm_key);
            let proof = compute_accept_proof(&longterm_key, &req_id, &my_id, "once");
            let _ = write_json_frame(
                &mut stream,
                &json!({ "step": "decision", "accepted": true, "modo": "once", "proof": proof }),
            );
            crate::core::emit(
                "kvm-pair-result",
                json!({
                    "ok": true,
                    "reqId": req_id,
                    "pcId": init_id,
                    "name": info.name,
                    "modo": "once"
                }),
            );
        }
        Some("save") => {
            if let Err(e) = store::save_paired_pc(&init_id, &info.name, &peer_ip, init_port, &longterm_key) {
                let _ = write_json_frame(
                    &mut stream,
                    &json!({ "step": "decision", "accepted": false, "reason": e }),
                );
                crate::core::emit(
                    "kvm-pair-result",
                    json!({ "ok": false, "reqId": req_id, "error": "Erro ao salvar chave DPAPI." }),
                );
            } else {
                let proof = compute_accept_proof(&longterm_key, &req_id, &my_id, "save");
                let _ = write_json_frame(
                    &mut stream,
                    &json!({ "step": "decision", "accepted": true, "modo": "save", "proof": proof }),
                );
                crate::core::emit(
                    "kvm-pair-result",
                    json!({
                        "ok": true,
                        "reqId": req_id,
                        "pcId": init_id,
                        "name": info.name,
                        "modo": "save"
                    }),
                );
            }
        }
        Some(_) => {
            let _ = write_json_frame(
                &mut stream,
                &json!({ "step": "decision", "accepted": false, "reason": "Recusado pelo usuário." }),
            );
            crate::core::emit(
                "kvm-pair-result",
                json!({
                    "ok": false,
                    "reqId": req_id,
                    "pcId": init_id,
                    "name": info.name,
                    "error": "Pareamento recusado."
                }),
            );
        }
        None => {
            let _ = write_json_frame(
                &mut stream,
                &json!({ "step": "decision", "accepted": false, "reason": "Pedido de pareamento expirou." }),
            );
            crate::core::emit(
                "kvm-pair-result",
                json!({
                    "ok": false,
                    "reqId": req_id,
                    "pcId": init_id,
                    "name": info.name,
                    "error": "Pedido de pareamento expirou."
                }),
            );
        }
    }
    crate::kvm::emit_state();
}
