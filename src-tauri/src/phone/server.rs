use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Query};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio_util::io::ReaderStream;

use super::mod_state;
use super::transfer;

const PORT_START: u16 = 53317;
const PORT_END: u16 = 53337;

pub struct RunningServer {
    pub port: u16,
    pub shutdown_tx: Option<oneshot::Sender<()>>,
}

pub async fn start_http_server() -> Result<RunningServer, String> {
    let mut bound_listener: Option<(u16, TcpListener)> = None;
    for port in PORT_START..=PORT_END {
        let addr = SocketAddr::from(([0, 0, 0, 0], port));
        if let Ok(listener) = TcpListener::bind(addr).await {
            bound_listener = Some((port, listener));
            break;
        }
    }

    let (port, listener) = bound_listener.ok_or_else(|| {
        format!("Nenhuma porta disponível entre {PORT_START} e {PORT_END}")
    })?;

    let app = Router::new()
        .route("/apk", get(route_apk_download))
        .route("/ws", get(route_legacy_ws_gone))
        .route("/thumb", get(route_get_thumb))
        .route("/media", get(route_get_media))
        .route("/app-icon", get(route_get_app_icon))
        .layer(DefaultBodyLimit::disable());

    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();

    tauri::async_runtime::spawn(async move {
        let svc = app.into_make_service_with_connect_info::<SocketAddr>();
        let server = axum::serve(listener, svc).with_graceful_shutdown(async move {
            let _ = shutdown_rx.await;
        });
        if let Err(e) = server.await {
            crate::core::log_launch(&format!("[phone] erro no servidor HTTP: {e}"));
        }
    });

    Ok(RunningServer {
        port,
        shutdown_tx: Some(shutdown_tx),
    })
}

fn extract_token<'a>(
    query: &'a HashMap<String, String>,
    headers: &'a HeaderMap,
) -> Option<&'a str> {
    if let Some(t) = query.get("t") {
        if !t.is_empty() {
            return Some(t.as_str());
        }
    }
    headers
        .get("X-Hawk-Token")
        .or_else(|| headers.get("x-hawk-token"))
        .and_then(|v| v.to_str().ok())
        .filter(|s| !s.is_empty())
}

fn check_active_auth(query: &HashMap<String, String>, headers: &HeaderMap) -> bool {
    let Some(candidate) = extract_token(query, headers) else {
        return false;
    };
    mod_state::validate_token_active(candidate)
}

async fn route_legacy_ws_gone() -> Response {
    (StatusCode::GONE, "Atualize o Hawk Arquivos").into_response()
}

async fn route_apk_download() -> Result<Response, StatusCode> {
    if let Some(apk_path) = locate_apk_file() {
        if let Ok(file) = tokio::fs::File::open(&apk_path).await {
            if let Ok(meta) = file.metadata().await {
                let stream = ReaderStream::with_capacity(file, 64 * 1024);
                return Response::builder()
                    .status(StatusCode::OK)
                    .header(
                        header::CONTENT_TYPE,
                        "application/vnd.android.package-archive",
                    )
                    .header(
                        header::CONTENT_DISPOSITION,
                        "attachment; filename=\"HawkArquivos.apk\"",
                    )
                    .header(header::CONTENT_LENGTH, meta.len().to_string())
                    .body(Body::from_stream(stream))
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR);
            }
        }
    }

    let html = r#"<!DOCTYPE html>
<html lang="pt-BR">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Instalar Hawk Arquivos</title>
<style>
  body { margin:0; background:#141416; color:#f4f4f5; font:15px/1.55 system-ui,sans-serif; display:flex; align-items:center; justify-content:center; min-height:100vh; padding:24px; box-sizing:border-box; }
  .card { max-width:390px; width:100%; background:#1f1f23; border:1px solid #2e2e34; border-radius:18px; padding:24px; }
  h1 { font-size:18px; margin:0 0 10px; color:#3ddc84; }
  p, li { color:#d4d4d8; font-size:14px; }
  ol { padding-left:20px; margin:12px 0; }
  code { background:#141416; padding:2px 6px; border-radius:6px; color:#3ddc84; }
</style>
</head>
<body>
  <div class="card">
    <h1>Instale o Hawk Arquivos</h1>
    <p>O arquivo <code>HawkArquivos.apk</code> não foi encontrado ao lado do executável do Hawk no computador.</p>
    <ol>
      <li>Coloque o arquivo <code>HawkArquivos.apk</code> na mesma pasta do executável do Hawk no PC (ou instale-o via cabo USB / ADB).</li>
      <li>No celular, permita a instalação de aplicativos desta fonte.</li>
      <li>Abra o <b>Hawk Arquivos</b> e digite no Hawk do PC o IP que aparece na tela do app.</li>
    </ol>
  </div>
</body>
</html>"#;

    Ok(Html(html.to_string()).into_response())
}

pub(crate) fn locate_apk_file() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join("HawkArquivos.apk");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        for rel in [
            "HawkArquivos.apk",
            "android/HawkArquivos.apk",
            "../android/HawkArquivos.apk",
        ] {
            let p = cwd.join(rel);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

async fn route_get_thumb(
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Result<Response, StatusCode> {
    if !check_active_auth(&query, &headers) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let Some(path) = query.get("path").cloned() else {
        return Err(StatusCode::BAD_REQUEST);
    };
    let mtime = query.get("mtime").and_then(|s| s.parse::<u64>().ok());
    transfer::serve_thumb(path, mtime).await
}

async fn route_get_media(
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Result<Response, StatusCode> {
    if !check_active_auth(&query, &headers) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let Some(path) = query.get("path").cloned() else {
        return Err(StatusCode::BAD_REQUEST);
    };
    let mtime = query.get("mtime").and_then(|s| s.parse::<u64>().ok());
    transfer::serve_media(path, mtime, headers).await
}

async fn route_get_app_icon(
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Result<Response, StatusCode> {
    if !check_active_auth(&query, &headers) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let Some(pkg) = query.get("pkg").cloned() else {
        return Err(StatusCode::BAD_REQUEST);
    };
    transfer::serve_app_icon(pkg).await
}

pub fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => {
                out.push_str(&format!("%{b:02X}"));
            }
        }
    }
    out
}
