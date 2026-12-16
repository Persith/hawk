pub mod dialog;
pub mod drag;
pub mod server;
pub mod session;
pub mod transfer;
pub mod trusted;

use std::collections::HashMap;
use std::error::Error as StdError;
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;

use server::RunningServer;
use session::SessionToken;

const WS_PING_INTERVAL: Duration = Duration::from_secs(5);
const WS_IDLE_TIMEOUT: Duration = Duration::from_secs(40);
const DEFAULT_PHONE_PORT: u16 = 53318;
const REQUEST_TCP_TIMEOUT: Duration = Duration::from_secs(4);
const REQUEST_TOTAL_TIMEOUT: Duration = Duration::from_secs(65);

struct PhoneState {
    server: Option<RunningServer>,
    ip: Option<String>,
    session: Option<SessionToken>,
    phone_endpoint: Option<(String, u16, String)>, // (phone_ip, phone_port, phone_token)
    ws_client: Option<(u64, mpsc::UnboundedSender<Message>, String)>,
    pending_requests: HashMap<u64, oneshot::Sender<Result<Value, String>>>,
    device_info: Option<Value>,
    device_mode: Option<String>,
    device_status: Option<Value>,
    latency_ms: Option<u64>,
    had_connection: bool,
}

static STATE: OnceLock<Mutex<PhoneState>> = OnceLock::new();
static NEXT_REQ_ID: AtomicU64 = AtomicU64::new(1);
static NEXT_CONN_ID: AtomicU64 = AtomicU64::new(1);
static CONNECT_CANCEL: OnceLock<Mutex<Option<(u64, oneshot::Sender<()>)>>> = OnceLock::new();
static CONNECT_SEQ: AtomicU64 = AtomicU64::new(1);
static HTTP_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();

fn request_http_client() -> &'static reqwest::Client {
    HTTP_CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .connect_timeout(REQUEST_TCP_TIMEOUT)
            .timeout(REQUEST_TOTAL_TIMEOUT)
            .no_proxy()
            .build()
            .expect("reqwest access-request client")
    })
}

fn connect_cancel_lock() -> std::sync::MutexGuard<'static, Option<(u64, oneshot::Sender<()>)>> {
    CONNECT_CANCEL
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

fn cancel_inflight_connect() {
    if let Some((_, tx)) = connect_cancel_lock().take() {
        let _ = tx.send(());
    }
}

fn state_lock() -> std::sync::MutexGuard<'static, PhoneState> {
    STATE
        .get_or_init(|| {
            Mutex::new(PhoneState {
                server: None,
                ip: None,
                session: None,
                phone_endpoint: None,
                ws_client: None,
                pending_requests: HashMap::new(),
                device_info: None,
                device_mode: None,
                device_status: None,
                latency_ms: None,
                had_connection: false,
            })
        })
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

pub fn init() {
    // Connection starts manually when the user enters the phone IP in the UI.
}

pub fn dispatch(channel: &str, args: &[serde_json::Value]) -> serde_json::Value {
    match channel {
        "phone-start" => cmd_phone_start(),
        "phone-connect-ip" => cmd_phone_connect_ip(args),
        "phone-cancel-connect" => {
            cancel_inflight_connect();
            json!({ "ok": true })
        }
        "phone-disconnect" => cmd_phone_disconnect(),
        "phone-stop" => {
            shutdown();
            json!({ "ok": true })
        }
        "phone-request" => cmd_phone_request(args),
        "phone-url" => cmd_phone_url(args),
        "phone-download" => cmd_phone_download(args),
        "phone-download-apk" => cmd_phone_download_apk(args),
        "phone-save-app" => cmd_phone_save_app(),
        "phone-upload-pick" => cmd_phone_upload_pick(args),
        "phone-upload" => cmd_phone_upload(args),
        "phone-cancel" => {
            if let Some(id) = args.first().and_then(|v| v.as_str()) {
                transfer::cancel_transfer(id);
            }
            json!({ "ok": true })
        }
        "phone-reveal" => {
            if let Some(path) = args.first().and_then(|v| v.as_str()) {
                dialog::reveal_in_explorer(path);
            }
            json!({ "ok": true })
        }
        "phone-drag-out" => {
            let paths = parse_string_vec(args.first());
            drag::handle_drag_out(paths)
        }
        "phone-pc-name-get" => {
            let (name, default_name) = trusted::get_pc_name();
            json!({ "name": name, "defaultName": default_name })
        }
        "phone-pc-name-set" => cmd_phone_pc_name_set(args),
        "phone-firewall" => cmd_phone_firewall_status(),
        "phone-firewall-allow" => cmd_phone_firewall_allow(),
        "phone-firewall-open" => cmd_phone_firewall_open(),
        _ => json!({ "ok": false, "error": format!("Canal desconhecido: {channel}") }),
    }
}

fn current_http_port() -> u16 {
    state_lock().server.as_ref().map(|s| s.port).unwrap_or(53317)
}

fn cmd_phone_firewall_status() -> Value {
    #[cfg(target_os = "linux")]
    {
        crate::linux::firewall::diagnose_tcp(current_http_port(), None)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = current_http_port();
        json!({ "estado": "ok", "tipo": "windows", "detalhe": "" })
    }
}

fn cmd_phone_firewall_allow() -> Value {
    #[cfg(target_os = "linux")]
    {
        crate::linux::firewall::allow_tcp(current_http_port(), None)
    }
    #[cfg(not(target_os = "linux"))]
    {
        json!({ "ok": true, "firewall": cmd_phone_firewall_status() })
    }
}

fn cmd_phone_firewall_open() -> Value {
    #[cfg(target_os = "linux")]
    {
        crate::linux::firewall::open_settings()
    }
    #[cfg(not(target_os = "linux"))]
    {
        json!({ "ok": false })
    }
}

pub fn shutdown() {
    cancel_inflight_connect();
    transfer::cancel_all_transfers("Sessão encerrada");
    let mut st = state_lock();
    if let Some((_, tx, _)) = st.ws_client.take() {
        let _ = tx.send(Message::Close(None));
    }
    for (_, tx) in st.pending_requests.drain() {
        let _ = tx.send(Err("Sessão encerrada".to_string()));
    }
    if let Some(mut srv) = st.server.take() {
        if let Some(stop_tx) = srv.shutdown_tx.take() {
            let _ = stop_tx.send(());
        }
    }
    st.session = None;
    st.phone_endpoint = None;
    st.ip = None;
    st.device_info = None;
    st.device_mode = None;
    st.device_status = None;
    st.latency_ms = None;
    st.had_connection = false;
}

fn cmd_phone_start() -> Value {
    let lan_ip = session::discover_lan_ipv4().map(|ip| ip.to_string());

    let mut st = state_lock();
    if st.server.is_none() {
        match tauri::async_runtime::block_on(server::start_http_server()) {
            Ok(srv) => {
                crate::core::log_launch(&format!(
                    "[phone] servidor local iniciado na porta {}",
                    srv.port
                ));
                st.server = Some(srv);
            }
            Err(e) => {
                return json!({ "ok": false, "error": e });
            }
        }
    }

    if let Some(ip) = lan_ip {
        st.ip = Some(ip);
    }
    if st.session.is_none() {
        st.session = Some(SessionToken::generate());
    }

    let is_connected = st.ws_client.is_some();
    let dev = st.device_info.clone();
    let mode = st.device_mode.clone();
    let status = st.device_status.clone();
    let port = st.server.as_ref().map(|s| s.port).unwrap_or(53317);
    drop(st);

    let last_ip = trusted::get_last_ip();

    if is_connected {
        crate::core::emit(
            "phone-state",
            json!({
                "state": "connected",
                "device": dev,
                "mode": mode,
                "status": status,
            }),
        );
    } else {
        crate::core::emit("phone-state", json!({ "state": "waiting" }));
    }

    json!({
        "ok": true,
        "lastIp": last_ip,
        "port": port,
        "connected": is_connected,
        "firewall": cmd_phone_firewall_status(),
    })
}

fn cmd_phone_connect_ip(args: &[Value]) -> Value {
    let raw_ip = args.first().and_then(|v| v.as_str()).unwrap_or("").trim();
    let Ok(ipv4) = raw_ip.parse::<Ipv4Addr>() else {
        return json!({ "ok": false, "error": "Endereço IPv4 inválido" });
    };

    let port_u64 = args
        .get(1)
        .and_then(|v| v.as_u64())
        .unwrap_or(DEFAULT_PHONE_PORT as u64);
    if port_u64 == 0 || port_u64 > 65535 {
        return json!({ "ok": false, "error": "Porta inválida" });
    }
    let port = port_u64 as u16;

    if mod_state::is_phone_connected() {
        return json!({ "ok": false, "error": "Já existe um celular conectado" });
    }

    let seq = CONNECT_SEQ.fetch_add(1, Ordering::Relaxed);
    let (cancel_tx, cancel_rx) = oneshot::channel::<()>();
    {
        let mut slot = connect_cancel_lock();
        if let Some((_, prev_tx)) = slot.take() {
            let _ = prev_tx.send(());
        }
        *slot = Some((seq, cancel_tx));
    }

    let (pc_id, pc_name) = trusted::pc_identity();
    let res = tauri::async_runtime::block_on(perform_access_request_and_ws(
        ipv4,
        port,
        pc_id,
        pc_name,
        cancel_rx,
    ));

    {
        let mut slot = connect_cancel_lock();
        if slot.as_ref().map(|(id, _)| *id) == Some(seq) {
            *slot = None;
        }
    }

    res
}

async fn perform_access_request_and_ws(
    ipv4: Ipv4Addr,
    port: u16,
    pc_id: String,
    pc_name: String,
    mut cancel_rx: oneshot::Receiver<()>,
) -> Value {
    let ip_str = ipv4.to_string();
    let url = format!("http://{ip_str}:{port}/hawk/request");
    let body = json!({
        "pcId": pc_id,
        "pcName": pc_name,
    });

    crate::core::log_launch(&format!(
        "[phone] conectando em {ip_str}:{port} (POST /hawk/request)"
    ));

    let started = Instant::now();
    let req_fut = request_http_client().post(&url).json(&body).send();

    let resp = tokio::select! {
        biased;
        _ = &mut cancel_rx => {
            crate::core::log_launch(&format!("[phone] {ip_str}:{port} -> cancelado pelo usuário"));
            return json!({ "ok": false, "canceled": true });
        }
        r = req_fut => match r {
            Ok(resp) => resp,
            Err(err) => {
                let elapsed = started.elapsed();
                let msg = classify_request_error(&err, &ip_str, elapsed);
                crate::core::log_launch(&format!("[phone] {ip_str}:{port} -> erro: {msg} ({err})"));
                return json!({ "ok": false, "error": msg });
            }
        }
    };

    let status = resp.status();
    if status != reqwest::StatusCode::OK {
        let msg = match status.as_u16() {
            403 => "O acesso foi recusado no celular.".to_string(),
            408 => "O celular não respondeu a tempo.".to_string(),
            409 => "O celular já está conectado a outro PC.".to_string(),
            code => format!("Erro retornado pelo celular (HTTP {code})."),
        };
        crate::core::log_launch(&format!(
            "[phone] {ip_str}:{port} -> HTTP {}: {msg}",
            status.as_u16()
        ));
        return json!({ "ok": false, "error": msg });
    }

    let parsed: Value = match resp.json().await {
        Ok(v) => v,
        Err(e) => {
            let msg = format!("Resposta inválida do celular: {e}");
            crate::core::log_launch(&format!("[phone] {ip_str}:{port} -> {msg}"));
            return json!({ "ok": false, "error": msg });
        }
    };

    if parsed.get("app").and_then(|v| v.as_str()) != Some("hawk-files") {
        let msg = "Dispositivo não é o app Hawk Arquivos.".to_string();
        crate::core::log_launch(&format!("[phone] {ip_str}:{port} -> {msg}"));
        return json!({ "ok": false, "error": msg });
    }

    let token = parsed
        .get("token")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if token.is_empty() {
        let msg = "Token de sessão ausente na resposta do celular.".to_string();
        crate::core::log_launch(&format!("[phone] {ip_str}:{port} -> {msg}"));
        return json!({ "ok": false, "error": msg });
    }

    if cancel_rx.try_recv().is_ok() {
        crate::core::log_launch(&format!("[phone] {ip_str}:{port} -> cancelado após permissão"));
        return json!({ "ok": false, "canceled": true });
    }

    match mod_state::connect_to_phone_ws(ipv4, port, token).await {
        Ok(()) => {
            let saved = if port == DEFAULT_PHONE_PORT {
                ip_str.clone()
            } else {
                format!("{ip_str}:{port}")
            };
            trusted::set_last_ip(&saved);
            crate::core::log_launch(&format!("[phone] {ip_str}:{port} -> conectado"));
            json!({ "ok": true, "lastIp": saved })
        }
        Err(e) => {
            crate::core::log_launch(&format!("[phone] {ip_str}:{port} -> falha no WebSocket: {e}"));
            json!({ "ok": false, "error": e })
        }
    }
}

fn classify_request_error(err: &reqwest::Error, ip_str: &str, elapsed: Duration) -> String {
    if has_connection_refused(err) {
        return "O app Hawk Arquivos não está aberto nesse IP.".to_string();
    }
    if err.is_timeout() && elapsed >= Duration::from_secs(55) {
        return "O celular não respondeu a tempo.".to_string();
    }
    format!(
        "Não foi possível chegar ao celular em {ip_str}. Confira o IP e se o app está aberto. O PC e o celular precisam estar em redes que se enxerguem."
    )
}

fn has_connection_refused(err: &(dyn StdError + 'static)) -> bool {
    let mut cur: Option<&(dyn StdError + 'static)> = Some(err);
    while let Some(e) = cur {
        if let Some(io_err) = e.downcast_ref::<std::io::Error>() {
            if io_err.kind() == std::io::ErrorKind::ConnectionRefused {
                return true;
            }
        }
        let msg = e.to_string().to_ascii_lowercase();
        if msg.contains("10061") || msg.contains("actively refused") || msg.contains("connection refused") {
            return true;
        }
        cur = e.source();
    }
    false
}

fn cmd_phone_disconnect() -> Value {
    cancel_inflight_connect();
    transfer::cancel_all_transfers("Desconectado pelo usuário");

    let ws_tx = {
        let mut st = state_lock();
        let tx_opt = st.ws_client.take().map(|(_, tx, _)| tx);
        st.phone_endpoint = None;
        st.device_info = None;
        st.device_mode = None;
        st.device_status = None;
        st.latency_ms = None;
        for (_, tx) in st.pending_requests.drain() {
            let _ = tx.send(Err("Desconectado pelo usuário".to_string()));
        }
        tx_opt
    };

    if let Some(tx) = ws_tx {
        let _ = tx.send(Message::Text(json!({ "event": "bye" }).to_string()));
        let _ = tx.send(Message::Close(None));
    }

    crate::core::emit("phone-state", json!({ "state": "disconnected" }));
    json!({ "ok": true })
}

fn cmd_phone_request(args: &[Value]) -> Value {
    let Some(cmd) = args.first().and_then(|v| v.as_str()) else {
        return json!({ "ok": false, "error": "Comando não informado" });
    };
    let cmd_args = args.get(1).cloned().unwrap_or_else(|| json!({}));

    if let Err(e) = validate_command_paths(cmd, &cmd_args) {
        return json!({ "ok": false, "error": e });
    }

    let timeout = match cmd {
        "duplicates" => Duration::from_secs(300),
        "search" | "largeFiles" | "junk" | "cleanJunk" | "listTree" | "installedApps" | "sendApk" => {
            Duration::from_secs(120)
        }
        _ => Duration::from_secs(20),
    };

    match tauri::async_runtime::block_on(mod_state::send_ws_command(cmd, cmd_args, timeout)) {
        Ok(data) => json!({ "ok": true, "data": data }),
        Err(err) => json!({ "ok": false, "error": err }),
    }
}

fn validate_command_paths(cmd: &str, args: &Value) -> Result<(), String> {
    match cmd {
        "list" | "mkdir" | "rename" | "thumb" | "send" => {
            let p = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
            if !transfer::is_valid_phone_path(p) {
                return Err("Caminho fora de /storage/emulated/0 não permitido".to_string());
            }
        }
        "search" => {
            let root = args
                .get("root")
                .and_then(|v| v.as_str())
                .unwrap_or("/storage/emulated/0");
            if !transfer::is_valid_phone_path(root) {
                return Err("Pasta raiz de busca inválida".to_string());
            }
        }
        "delete" | "cleanJunk" | "listTree" => {
            let Some(arr) = args.get("paths").and_then(|v| v.as_array()) else {
                return Err("Lista de caminhos inválida".to_string());
            };
            for item in arr {
                let p = item.as_str().unwrap_or("");
                if !transfer::is_valid_phone_path(p) {
                    return Err("Caminho inválido na operação".to_string());
                }
            }
        }
        "move" | "copy" => {
            let dest = args.get("dest").and_then(|v| v.as_str()).unwrap_or("");
            if !transfer::is_valid_phone_path(dest) {
                return Err("Pasta de destino inválida".to_string());
            }
            let Some(arr) = args.get("paths").and_then(|v| v.as_array()) else {
                return Err("Lista de caminhos inválida".to_string());
            };
            for item in arr {
                let p = item.as_str().unwrap_or("");
                if !transfer::is_valid_phone_path(p) {
                    return Err("Caminho de origem inválido".to_string());
                }
            }
        }
        "appIcon" | "sendApk" => {
            let pkg = args.get("package").and_then(|v| v.as_str()).unwrap_or("");
            if pkg.is_empty() || pkg.contains('/') || pkg.contains('\\') || pkg.contains("..") {
                return Err("Nome de pacote inválido".to_string());
            }
        }
        _ => {}
    }
    Ok(())
}

fn cmd_phone_url(args: &[Value]) -> Value {
    let raw_path = args.first().and_then(|v| v.as_str()).unwrap_or("/thumb");
    let clean_path = if raw_path.starts_with('/') {
        raw_path.to_string()
    } else {
        format!("/{raw_path}")
    };
    let params = args.get(1);

    let (port, token) = {
        let st = state_lock();
        let port = st.server.as_ref().map(|s| s.port).unwrap_or(53317);
        let token = st
            .session
            .as_ref()
            .map(|s| s.token.clone())
            .unwrap_or_default();
        (port, token)
    };

    let mut qs = format!("t={}", server::url_encode(&token));
    if let Some(Value::Object(map)) = params {
        for (k, v) in map {
            let val_str = match v {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                Value::Bool(b) => b.to_string(),
                _ => continue,
            };
            qs.push('&');
            qs.push_str(&server::url_encode(k));
            qs.push('=');
            qs.push_str(&server::url_encode(&val_str));
        }
    }

    Value::String(format!("http://127.0.0.1:{port}{clean_path}?{qs}"))
}

fn cmd_phone_download(args: &[Value]) -> Value {
    let paths = parse_string_vec(args.first());
    let mode = args.get(1).and_then(|v| v.as_str()).unwrap_or("plain");
    match transfer::queue_downloads(paths, mode) {
        Ok(ids) => json!({ "ids": ids }),
        Err(e) => json!({ "ok": false, "error": e, "ids": [] }),
    }
}

fn cmd_phone_download_apk(args: &[Value]) -> Value {
    let Some(pkg) = args.first().and_then(|v| v.as_str()) else {
        return json!({ "ok": false, "error": "Pacote não informado", "ids": [] });
    };
    let suggested = args
        .get(1)
        .and_then(|v| v.as_str())
        .unwrap_or("aplicativo.apk");
    match transfer::queue_apk_download(pkg.to_string(), suggested.to_string()) {
        Ok(ids) => json!({ "ids": ids }),
        Err(e) => json!({ "ok": false, "error": e, "ids": [] }),
    }
}

/// Public link of the Hawk Arquivos app (GitHub release `app-android`, kept off "latest" so the updater is untouched).
const APP_APK_URL: &str = "https://github.com/Persith/hawk-releases/releases/download/app-android/HawkArquivos.apk";

/// Saves the Hawk Arquivos APK to the Windows Downloads folder: the GitHub copy (newest app),
/// or the one bundled with Hawk when offline.
fn cmd_phone_save_app() -> Value {
    let dest = dialog::downloads_dir().join("HawkArquivos.apk");
    let part = dest.with_extension("apk.part");
    let fetched = tauri::async_runtime::block_on(async {
        let res = reqwest::Client::new().get(APP_APK_URL).send().await.ok()?.error_for_status().ok()?;
        let bytes = res.bytes().await.ok()?;
        (bytes.len() > 100_000).then_some(bytes)
    });
    let saved = match fetched {
        Some(bytes) => std::fs::write(&part, &bytes).and_then(|_| std::fs::rename(&part, &dest)),
        None => match server::locate_apk_file() {
            Some(local) => std::fs::copy(local, &dest).map(|_| ()),
            None => return json!({ "ok": false, "error": "Sem internet para baixar o app agora. Tente de novo." }),
        },
    };
    let _ = std::fs::remove_file(&part);
    match saved {
        Ok(()) => json!({ "ok": true, "path": dest.to_string_lossy() }),
        Err(e) => json!({ "ok": false, "error": format!("Não foi possível salvar em Downloads: {e}") }),
    }
}

fn cmd_phone_upload_pick(args: &[Value]) -> Value {
    let dest_dir = args
        .first()
        .and_then(|v| v.as_str())
        .unwrap_or("/storage/emulated/0/Download");

    if !transfer::is_valid_phone_path(dest_dir) {
        return json!({ "ok": false, "error": "Pasta de destino inválida" });
    }

    match dialog::pick_files_multi() {
        Ok(Some(files)) if !files.is_empty() => match transfer::queue_uploads(files, dest_dir) {
            Ok(ids) => json!({ "ids": ids }),
            Err(e) => json!({ "ok": false, "error": e }),
        },
        Ok(_) => json!({ "cancel": true }),
        Err(e) => json!({ "ok": false, "error": e }),
    }
}

fn cmd_phone_upload(args: &[Value]) -> Value {
    let raw_paths = parse_string_vec(args.first());
    let dest_dir = args
        .get(1)
        .and_then(|v| v.as_str())
        .unwrap_or("/storage/emulated/0/Download");

    let path_bufs: Vec<PathBuf> = raw_paths.into_iter().map(PathBuf::from).collect();
    match transfer::queue_uploads(path_bufs, dest_dir) {
        Ok(ids) => json!({ "ids": ids }),
        Err(e) => json!({ "ok": false, "error": e, "ids": [] }),
    }
}

fn cmd_phone_pc_name_set(args: &[Value]) -> Value {
    let raw = args.first().and_then(|v| v.as_str()).unwrap_or("");
    let name = trusted::set_pc_name(raw);

    let (pc_id, _) = trusted::pc_identity();
    let ws_tx = {
        let st = state_lock();
        st.ws_client.as_ref().map(|(_, tx, _)| tx.clone())
    };
    if let Some(tx) = ws_tx {
        let msg = json!({
            "event": "hello",
            "data": {
                "pcId": pc_id,
                "pcName": name,
            }
        });
        let _ = tx.send(Message::Text(msg.to_string()));
    }

    json!({ "ok": true, "name": name })
}

fn parse_string_vec(val: Option<&Value>) -> Vec<String> {
    let Some(Value::Array(arr)) = val else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|v| v.as_str().map(|s| s.to_string()))
        .collect()
}

pub(crate) mod mod_state {
    use super::*;

    pub fn validate_token_active(candidate: &str) -> bool {
        let st = state_lock();
        let Some(sess) = &st.session else {
            return false;
        };
        sess.matches(candidate)
    }

    pub fn is_phone_connected() -> bool {
        state_lock().ws_client.is_some()
    }

    pub fn active_phone_endpoint() -> Option<(String, u16, String)> {
        state_lock().phone_endpoint.clone()
    }

    pub async fn connect_to_phone_ws(
        ip: Ipv4Addr,
        port: u16,
        phone_token: String,
    ) -> Result<(), String> {
        let ip_str = ip.to_string();
        let ws_url = format!(
            "ws://{ip_str}:{port}/ws?t={}",
            server::url_encode(&phone_token)
        );
        let mut req = ws_url
            .into_client_request()
            .map_err(|e| format!("URL WebSocket inválida: {e}"))?;
        if let Ok(hdr_val) = HeaderValue::from_str(&phone_token) {
            req.headers_mut().insert("X-Hawk-Token", hdr_val);
        }

        let (socket, _) = tokio::time::timeout(
            Duration::from_secs(4),
            tokio_tungstenite::connect_async(req),
        )
        .await
        .map_err(|_| "Timeout ao abrir WebSocket no celular".to_string())?
        .map_err(|e| format!("Falha ao conectar WebSocket no celular: {e}"))?;

        let (mut ws_sink, mut ws_stream) = socket.split();
        let (out_tx, mut out_rx) = mpsc::unbounded_channel::<Message>();

        let conn_id = {
            let mut st = state_lock();
            if st.ws_client.is_some() {
                let _ = out_tx.send(Message::Close(None));
                return Err("Outro celular já conectado".to_string());
            }
            let id = NEXT_CONN_ID.fetch_add(1, Ordering::Relaxed);
            st.ws_client = Some((id, out_tx.clone(), ip_str.clone()));
            st.phone_endpoint = Some((ip_str.clone(), port, phone_token));
            if st.session.is_none() {
                st.session = Some(SessionToken::generate());
            }
            st.had_connection = true;
            id
        };

        let writer_task = tauri::async_runtime::spawn(async move {
            while let Some(msg) = out_rx.recv().await {
                if ws_sink.send(msg).await.is_err() {
                    break;
                }
            }
            let _ = ws_sink.close().await;
        });

        let last_seen_ms = Arc::new(AtomicU64::new(session::now_ms()));
        let last_seen_for_ping = last_seen_ms.clone();
        let ping_sent_at: Arc<Mutex<Option<Instant>>> = Arc::new(Mutex::new(None));
        let ping_sent_for_loop = ping_sent_at.clone();
        let ping_tx = out_tx.clone();

        let ping_task = tauri::async_runtime::spawn(async move {
            let mut interval = tokio::time::interval(WS_PING_INTERVAL);
            interval.tick().await;
            loop {
                interval.tick().await;
                let now = session::now_ms();
                let last = last_seen_for_ping.load(Ordering::Relaxed);
                if now.saturating_sub(last) > WS_IDLE_TIMEOUT.as_millis() as u64 {
                    let _ = ping_tx.send(Message::Close(None));
                    break;
                }
                {
                    let mut guard = ping_sent_for_loop.lock().unwrap_or_else(|e| e.into_inner());
                    *guard = Some(Instant::now());
                }
                if ping_tx.send(Message::Ping(vec![1, 2, 3, 4])).is_err() {
                    break;
                }
                tauri::async_runtime::spawn(poll_and_emit_net_diagnostics());
            }
        });

        tauri::async_runtime::spawn(async move {
            while let Some(msg_res) = ws_stream.next().await {
                let Ok(msg) = msg_res else {
                    break;
                };
                last_seen_ms.store(session::now_ms(), Ordering::Relaxed);

                match msg {
                    Message::Text(text) => {
                        if handle_ws_text_message(&text, &out_tx) {
                            break;
                        }
                    }
                    Message::Ping(payload) => {
                        let _ = out_tx.send(Message::Pong(payload));
                    }
                    Message::Pong(_) => {
                        let sent = {
                            let mut guard = ping_sent_at.lock().unwrap_or_else(|e| e.into_inner());
                            guard.take()
                        };
                        if let Some(t0) = sent {
                            set_latency_ms(t0.elapsed().as_millis() as u64);
                        }
                    }
                    Message::Close(_) => break,
                    Message::Binary(_) | Message::Frame(_) => {}
                }
            }

            ping_task.abort();
            writer_task.abort();
            on_ws_client_disconnected(conn_id);
        });

        Ok(())
    }

    fn handle_ws_text_message(
        text: &str,
        out_tx: &mpsc::UnboundedSender<Message>,
    ) -> bool {
        let Ok(val) = serde_json::from_str::<Value>(text) else {
            return false;
        };

        if let Some(id) = val.get("id").and_then(|v| v.as_u64()) {
            let ok = val.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
            if ok {
                let data = val.get("data").cloned().unwrap_or(Value::Null);
                complete_pending_request(id, Ok(data));
            } else {
                let err = val
                    .get("error")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Erro retornado pelo celular")
                    .to_string();
                complete_pending_request(id, Err(err));
            }
            return false;
        }

        if let Some(ev) = val.get("event").and_then(|v| v.as_str()) {
            let data = val.get("data").cloned().unwrap_or_else(|| json!({}));
            match ev {
                "hello" => {
                    handle_phone_hello(data);
                    let (pc_id, pc_name) = trusted::pc_identity();
                    let reply = json!({
                        "event": "hello",
                        "data": {
                            "pcId": pc_id,
                            "pcName": pc_name,
                        }
                    });
                    let _ = out_tx.send(Message::Text(reply.to_string()));
                    tauri::async_runtime::spawn(poll_and_emit_net_diagnostics());
                }
                "status" => {
                    handle_phone_status(data);
                }
                "progress" => {
                    crate::core::emit("phone-progress", data);
                }
                "bye" => return true,
                _ => {}
            }
        }

        false
    }

    pub fn on_ws_client_disconnected(conn_id: u64) {
        let should_emit = {
            let mut st = state_lock();
            if st.ws_client.as_ref().map(|(id, _, _)| *id) != Some(conn_id) {
                false
            } else {
                st.ws_client = None;
                st.phone_endpoint = None;
                st.latency_ms = None;
                for (_, tx) in st.pending_requests.drain() {
                    let _ = tx.send(Err("Celular desconectado".to_string()));
                }
                true
            }
        };

        if should_emit {
            transfer::cancel_all_transfers("Celular desconectado");
            crate::core::emit("phone-state", json!({ "state": "disconnected" }));
        }
    }

    pub fn set_latency_ms(rtt_ms: u64) {
        let mut st = state_lock();
        st.latency_ms = Some(rtt_ms);
    }

    pub fn handle_phone_hello(data: Value) {
        let mode = data
            .get("mode")
            .and_then(|v| v.as_str())
            .unwrap_or("foreground")
            .to_string();
        let status = {
            let mut st = state_lock();
            st.device_info = Some(data.clone());
            st.device_mode = Some(mode.clone());
            st.device_status.clone()
        };

        crate::core::emit(
            "phone-state",
            json!({
                "state": "connected",
                "device": data,
                "mode": mode,
                "status": status,
            }),
        );
    }

    pub fn handle_phone_status(data: Value) {
        let (device, mode) = {
            let mut st = state_lock();
            if let Some(m) = data.get("mode").and_then(|v| v.as_str()) {
                st.device_mode = Some(m.to_string());
            }
            st.device_status = Some(data.clone());
            (st.device_info.clone(), st.device_mode.clone())
        };

        crate::core::emit(
            "phone-state",
            json!({
                "state": "connected",
                "device": device,
                "mode": mode,
                "status": data,
            }),
        );
    }

    pub fn complete_pending_request(id: u64, res: Result<Value, String>) {
        let tx_opt = {
            let mut st = state_lock();
            st.pending_requests.remove(&id)
        };
        if let Some(tx) = tx_opt {
            let _ = tx.send(res);
        }
    }

    pub async fn send_ws_command(
        cmd: &str,
        args: Value,
        timeout_dur: Duration,
    ) -> Result<Value, String> {
        let req_id = NEXT_REQ_ID.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();

        let ws_tx = {
            let mut st = state_lock();
            let Some((_, client_tx, _)) = &st.ws_client else {
                return Err("Celular desconectado".to_string());
            };
            let cloned = client_tx.clone();
            st.pending_requests.insert(req_id, tx);
            cloned
        };

        let payload = json!({
            "id": req_id,
            "cmd": cmd,
            "args": args,
        });

        if ws_tx.send(Message::Text(payload.to_string())).is_err() {
            let mut st = state_lock();
            st.pending_requests.remove(&req_id);
            return Err("Falha ao enviar comando ao celular".to_string());
        }

        match tokio::time::timeout(timeout_dur, rx).await {
            Ok(Ok(res)) => {
                if cmd == "setMode" {
                    if let Ok(val) = &res {
                        if let Some(m) = val.get("mode").and_then(|v| v.as_str()) {
                            let (dev, status) = {
                                let mut st = state_lock();
                                st.device_mode = Some(m.to_string());
                                (st.device_info.clone(), st.device_status.clone())
                            };
                            crate::core::emit(
                                "phone-state",
                                json!({
                                    "state": "connected",
                                    "device": dev,
                                    "mode": m,
                                    "status": status,
                                }),
                            );
                        }
                    }
                }
                res
            }
            Ok(Err(_)) => Err("Conexão encerrada antes da resposta".to_string()),
            Err(_) => {
                let mut st = state_lock();
                st.pending_requests.remove(&req_id);
                Err("Tempo esgotado aguardando resposta do celular".to_string())
            }
        }
    }

    pub async fn poll_and_emit_net_diagnostics() {
        if !is_phone_connected() {
            return;
        }
        let phone_net_fut = send_ws_command("netInfo", json!({}), Duration::from_secs(4));
        let pc_net_fut = tokio::task::spawn_blocking(session::query_pc_net_info);

        let (phone_res, pc_res) = tokio::join!(phone_net_fut, pc_net_fut);
        if !is_phone_connected() {
            return;
        }

        let phone_net = phone_res.ok().unwrap_or_else(|| json!({}));
        let pc_net = pc_res.ok().unwrap_or(session::PcNetInfo {
            kind: "unknown".to_string(),
            band: String::new(),
            link_mbps: 0,
        });
        let latency_ms = state_lock().latency_ms;
        let speed_bps = transfer::last_speed_bps();

        crate::core::emit(
            "phone-net",
            json!({
                "latencyMs": latency_ms,
                "phone": phone_net,
                "pc": pc_net,
                "speedBps": speed_bps,
            }),
        );
    }
}
