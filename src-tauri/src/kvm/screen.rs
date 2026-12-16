//! Screen viewing and remote control over the encrypted KVM LAN link.
//! Viewed PC: DXGI/GDI + H.264/JPEG on Windows; X11 XShm or Wayland ScreenCast Portal + PipeWire JPEG on Linux.
//! Viewer PC: H.264 (`/video`) or JPEG (`/frame`) depending on negotiated WebView capabilities.

use crate::kvm::{inject, link, monitors, store, video};
use jpeg_encoder::{ColorType, Encoder};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
#[cfg(windows)]
use std::sync::atomic::AtomicIsize;
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};
#[cfg(windows)]
use windows::core::Interface;
#[cfg(windows)]
use windows::Win32::Foundation::{HMODULE, HWND, RECT};
#[cfg(windows)]
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_10_1,
    D3D_FEATURE_LEVEL_11_0,
};
#[cfg(windows)]
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Resource, ID3D11Texture2D,
    D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE,
    D3D11_MAP_READ, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
#[cfg(windows)]
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_B8G8R8A8_UNORM_SRGB, DXGI_SAMPLE_DESC,
};
#[cfg(windows)]
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter, IDXGIFactory1, IDXGIOutput1, IDXGIOutputDuplication,
    IDXGIResource, DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_NOT_FOUND, DXGI_ERROR_WAIT_TIMEOUT,
    DXGI_OUTDUPL_FRAME_INFO,
};
#[cfg(windows)]
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
    ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS,
    HGDIOBJ, SRCCOPY,
};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{GetCursorInfo, CURSORINFO, CURSOR_SHOWING};

const TARGET_JPEG_INTERVAL: Duration = Duration::from_millis(66); // ~15 fps
#[cfg(windows)]
const TARGET_VIDEO_INTERVAL: Duration = Duration::from_millis(16); // ~60 fps
#[cfg(windows)]
const CURSOR_INTERVAL: Duration = Duration::from_millis(16); // ~60 Hz
#[cfg(windows)]
const KEYFRAME_INTERVAL: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT_SECS: u64 = 30;
const MAX_JPEG_IN_FLIGHT: usize = 2;
#[cfg(windows)]
const MAX_VIDEO_IN_FLIGHT: usize = 3;
#[cfg(windows)]
const MAX_VIDEO_UNACKED_BYTES: usize = 1_572_864; // 1.5 MB
const IN_FLIGHT_STALE_MS: u128 = 2500;
const INITIAL_BITRATE_BPS: u32 = 12_000_000;
const MIN_BITRATE_BPS: u32 = 2_000_000;
const MAX_BITRATE_BPS: u32 = 30_000_000;
const MAX_VIDEO_WIDTH: u32 = 2560;
const MIN_VIDEO_WIDTH: u32 = 1280;
const MAX_RX_VIDEO_FRAMES: usize = 60;
const MAX_RX_VIDEO_BYTES: usize = 8 * 1024 * 1024;
const LONG_POLL_TIMEOUT: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScreenRole {
    Viewer,
    Viewed,
}

#[derive(Debug, Clone)]
struct ActiveScreenSession {
    role: ScreenRole,
    session_id: u64,
    pc_id: String,
    name: String,
    monitor_id: String,
    run_id: u64,
    req_sent: bool,
    wants_h264: bool,
}

#[derive(Debug, Clone)]
struct PendingScreenRequest {
    req_id: u64,
    session_id: u64,
    pc_id: String,
    name: String,
    monitor_id: String,
    wants_h264: bool,
    allowed_profiles: Vec<video::H264Profile>,
}

struct FlowControlState {
    in_flight: VecDeque<(u64, Instant, usize)>,
    in_flight_bytes: usize,
    bitrate_bps: u32,
    last_bitrate_drop: Instant,
    low_rtt_since: Option<Instant>,
    quality: u8,
    max_width: u32,
    last_ack_rtt_ms: u64,
}

impl Default for FlowControlState {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            in_flight: VecDeque::with_capacity(8),
            in_flight_bytes: 0,
            bitrate_bps: INITIAL_BITRATE_BPS,
            last_bitrate_drop: now - Duration::from_secs(5),
            low_rtt_since: None,
            quality: 70,
            max_width: MAX_VIDEO_WIDTH,
            last_ack_rtt_ms: 0,
        }
    }
}

struct VideoRxFrame {
    seq: u32,
    is_keyframe: bool,
    ts: u32,
    data: Vec<u8>,
}

struct VideoRxState {
    frames: VecDeque<VideoRxFrame>,
    total_bytes: usize,
    need_keyframe: bool,
    epoch: u64,
    last_keyframe_req: Instant,
}

impl Default for VideoRxState {
    fn default() -> Self {
        Self {
            frames: VecDeque::with_capacity(16),
            total_bytes: 0,
            need_keyframe: true,
            epoch: 1,
            last_keyframe_req: Instant::now() - Duration::from_secs(5),
        }
    }
}

static SESSION_RUN_GEN: AtomicU64 = AtomicU64::new(1);
static FRAME_SEQ: AtomicU64 = AtomicU64::new(1);
static LINK_RTT_MS: AtomicU64 = AtomicU64::new(0);
static LAST_RX_SEQ: AtomicU64 = AtomicU64::new(0);
static LAST_RX_W: AtomicU64 = AtomicU64::new(0);
static LAST_RX_H: AtomicU64 = AtomicU64::new(0);

static VIEWER_EDGE_SUSPENDED: AtomicBool = AtomicBool::new(false);
static VIEWED_EDGE_SUSPENDED: AtomicBool = AtomicBool::new(false);
static FORCE_KEYFRAME: AtomicBool = AtomicBool::new(false);

static SCREEN_SESSION: OnceLock<Mutex<Option<ActiveScreenSession>>> = OnceLock::new();
static PENDING_REQ: OnceLock<Mutex<Option<PendingScreenRequest>>> = OnceLock::new();
static FLOW_STATE: OnceLock<Mutex<FlowControlState>> = OnceLock::new();
static LAST_RX_FRAME: OnceLock<Mutex<Option<Vec<u8>>>> = OnceLock::new();
static VIDEO_RX_QUEUE: OnceLock<(Mutex<VideoRxState>, Condvar)> = OnceLock::new();
static VIEWER_STATUS: OnceLock<Mutex<Value>> = OnceLock::new();

fn screen_session_mutex() -> &'static Mutex<Option<ActiveScreenSession>> {
    SCREEN_SESSION.get_or_init(|| Mutex::new(None))
}

fn pending_req_mutex() -> &'static Mutex<Option<PendingScreenRequest>> {
    PENDING_REQ.get_or_init(|| Mutex::new(None))
}

fn flow_mutex() -> &'static Mutex<FlowControlState> {
    FLOW_STATE.get_or_init(|| Mutex::new(FlowControlState::default()))
}

fn last_rx_frame_mutex() -> &'static Mutex<Option<Vec<u8>>> {
    LAST_RX_FRAME.get_or_init(|| Mutex::new(None))
}

fn video_rx_queue() -> &'static (Mutex<VideoRxState>, Condvar) {
    VIDEO_RX_QUEUE.get_or_init(|| (Mutex::new(VideoRxState::default()), Condvar::new()))
}

fn clear_video_rx_queue() {
    let (lock, cvar) = video_rx_queue();
    let mut rx = lock.lock().unwrap();
    rx.frames.clear();
    rx.total_bytes = 0;
    rx.need_keyframe = true;
    rx.epoch = rx.epoch.wrapping_add(1);
    cvar.notify_all();
}

fn viewer_status_mutex() -> &'static Mutex<Value> {
    VIEWER_STATUS.get_or_init(|| Mutex::new(Value::Null))
}

fn is_current_link_session(session_id: u64) -> bool {
    if !crate::kvm::is_active() {
        return false;
    }
    link::active_session_with_id().map_or(false, |(id, _)| id == session_id)
}

pub fn update_link_rtt(rtt_ms: u64) {
    LINK_RTT_MS.store(rtt_ms, Ordering::Relaxed);
}

pub fn is_edge_suspended() -> bool {
    VIEWER_EDGE_SUSPENDED.load(Ordering::Relaxed) || VIEWED_EDGE_SUSPENDED.load(Ordering::Relaxed)
}

/// The other PC is viewing this one with Controlar on.
pub fn is_viewed_controlling() -> bool {
    VIEWED_EDGE_SUSPENDED.load(Ordering::Relaxed)
}

#[cfg(windows)]
static VIEWER_HWND: AtomicIsize = AtomicIsize::new(0);
#[cfg(target_os = "linux")]
static VIEWER_FOCUSED: AtomicBool = AtomicBool::new(false);

#[cfg(windows)]
pub fn set_viewer_hwnd(hwnd: isize) {
    VIEWER_HWND.store(hwnd, Ordering::SeqCst);
}

#[cfg(target_os = "linux")]
pub fn set_viewer_focused(focused: bool) {
    VIEWER_FOCUSED.store(focused, Ordering::SeqCst);
}

/// Controlar is on and the "Ver tela" window is the one in front: keys go to the viewed PC.
pub fn viewer_keys_active() -> bool {
    if !VIEWER_EDGE_SUSPENDED.load(Ordering::Relaxed) {
        return false;
    }
    #[cfg(windows)]
    {
        let h = VIEWER_HWND.load(Ordering::Relaxed);
        h != 0 && unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() }.0 as isize == h
    }
    #[cfg(target_os = "linux")]
    {
        VIEWER_FOCUSED.load(Ordering::Relaxed)
    }
}

/// A key caught by the keyboard hook while the "Ver tela" window is in front (vk + scan, like the edge).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn send_viewer_key(vk: u16, scan: u16, down: bool, extended: bool) {
    let is_viewer = {
        let g = screen_session_mutex().lock().unwrap();
        g.as_ref().map_or(false, |s| s.role == ScreenRole::Viewer)
    };
    if is_viewer {
        link::send_high_json(&json!({
            "type": "key",
            "vk": vk,
            "scan": scan,
            "down": down,
            "extended": extended,
        }));
    }
}

/// Ctrl+Alt+Esc in the "Ver tela" window: Controlar off, and the window's switch follows.
pub fn viewer_control_off_by_hotkey() {
    set_viewer_control(false);
    let mut st = current_viewer_status();
    if let Some(o) = st.as_object_mut() {
        o.insert("controlOff".into(), json!(true));
        crate::core::emit("kvm-screen-status", st);
    }
}

pub fn is_viewed_control_allowed() -> bool {
    let guard = screen_session_mutex().lock().unwrap();
    let Some(s) = guard.as_ref() else { return false };
    s.role == ScreenRole::Viewed && is_current_link_session(s.session_id)
}

pub fn current_screen_session() -> Value {
    let guard = screen_session_mutex().lock().unwrap();
    match guard.as_ref() {
        Some(s) => json!({
            "role": match s.role {
                ScreenRole::Viewer => "viewer",
                ScreenRole::Viewed => "viewed",
            },
            "pcId": s.pc_id,
            "name": s.name,
        }),
        None => Value::Null,
    }
}

pub fn current_viewer_status() -> Value {
    viewer_status_mutex().lock().unwrap().clone()
}

pub fn current_incoming_request() -> Value {
    let guard = pending_req_mutex().lock().unwrap();
    match guard.as_ref() {
        Some(r) => json!({
            "pcId": r.pc_id,
            "name": r.name,
        }),
        None => Value::Null,
    }
}

fn set_and_emit_viewer_status(status: Value) {
    *viewer_status_mutex().lock().unwrap() = status.clone();
    crate::core::emit("kvm-screen-status", status);
}

fn parse_after_query(query: Option<&str>) -> u32 {
    let Some(q) = query else { return 0 };
    for part in q.split('&') {
        if let Some(val) = part.strip_prefix("after=") {
            if let Ok(n) = val.parse::<u32>() {
                return n;
            }
        }
    }
    0
}

fn drain_video_batch(rx: &mut VideoRxState, after: u32) -> Vec<u8> {
    while let Some(front) = rx.frames.front() {
        if front.seq <= after {
            let dropped = rx.frames.pop_front().unwrap();
            rx.total_bytes = rx.total_bytes.saturating_sub(dropped.data.len());
        } else {
            break;
        }
    }
    if rx.frames.is_empty() {
        return Vec::new();
    }

    let max_batch = rx.frames.len().min(16);
    let est_bytes: usize = rx
        .frames
        .iter()
        .take(max_batch)
        .map(|f| 13 + f.data.len())
        .sum();
    let mut out = Vec::with_capacity(est_bytes);

    for _ in 0..max_batch {
        let Some(f) = rx.frames.pop_front() else { break };
        rx.total_bytes = rx.total_bytes.saturating_sub(f.data.len());
        // Wire packet to viewer JS: [seq u32 BE][flags u8][ts u32 BE][len u32 BE][annex B payload]
        out.extend_from_slice(&f.seq.to_be_bytes());
        out.push(if f.is_keyframe { 0x01 } else { 0x00 });
        out.extend_from_slice(&f.ts.to_be_bytes());
        out.extend_from_slice(&(f.data.len() as u32).to_be_bytes());
        out.extend_from_slice(&f.data);
    }
    out
}

fn build_cors_response(status: u16, content_type: Option<&str>, body: Vec<u8>) -> tauri::http::Response<Vec<u8>> {
    let mut b = tauri::http::Response::builder()
        .status(status)
        .header("Cache-Control", "no-store")
        .header("Access-Control-Allow-Origin", "*");
    if let Some(ct) = content_type {
        b = b.header("Content-Type", ct);
    }
    b.body(body).unwrap()
}

/// Serves `http://kvmscreen.localhost/frame` (JPEG fallback) or long-polls `/video?after=<seq>` (H.264 chunks).
pub fn serve_async(req: tauri::http::Request<Vec<u8>>, responder: tauri::UriSchemeResponder) {
    if req.method() == tauri::http::Method::OPTIONS {
        responder.respond(
            tauri::http::Response::builder()
                .status(204)
                .header("Access-Control-Allow-Origin", "*")
                .header("Access-Control-Allow-Methods", "GET, OPTIONS")
                .body(Vec::new())
                .unwrap(),
        );
        return;
    }

    match req.uri().path() {
        "/frame" => {
            responder.respond(serve_frame(&req));
        }
        "/video" => {
            let after = parse_after_query(req.uri().query());
            let (lock, _) = video_rx_queue();
            let immediate = {
                let mut rx = lock.lock().unwrap();
                drain_video_batch(&mut rx, after)
            };
            if !immediate.is_empty() {
                responder.respond(build_cors_response(200, Some("application/octet-stream"), immediate));
                return;
            }

            std::thread::spawn(move || {
                let (lock, cvar) = video_rx_queue();
                let mut rx = lock.lock().unwrap();
                let start_epoch = rx.epoch;
                let deadline = Instant::now() + LONG_POLL_TIMEOUT;

                let payload = loop {
                    let batch = drain_video_batch(&mut rx, after);
                    if !batch.is_empty() {
                        break Some(batch);
                    }
                    if rx.epoch != start_epoch {
                        break None;
                    }
                    let Some(rem) = deadline.checked_duration_since(Instant::now()) else {
                        break None;
                    };
                    let (guard_after, res) = cvar.wait_timeout(rx, rem).unwrap();
                    rx = guard_after;
                    if res.timed_out() {
                        let final_batch = drain_video_batch(&mut rx, after);
                        break if final_batch.is_empty() { None } else { Some(final_batch) };
                    }
                };
                drop(rx);

                match payload {
                    Some(bytes) => {
                        responder.respond(build_cors_response(200, Some("application/octet-stream"), bytes));
                    }
                    None => {
                        responder.respond(build_cors_response(204, None, Vec::new()));
                    }
                }
            });
        }
        _ => {
            responder.respond(build_cors_response(404, None, Vec::new()));
        }
    }
}

/// Serves the latest received JPEG frame synchronously to `http://kvmscreen.localhost/frame?seq=<n>`.
pub fn serve_frame(req: &tauri::http::Request<Vec<u8>>) -> tauri::http::Response<Vec<u8>> {
    if req.method() == tauri::http::Method::OPTIONS {
        return tauri::http::Response::builder()
            .status(204)
            .header("Access-Control-Allow-Origin", "*")
            .header("Access-Control-Allow-Methods", "GET, OPTIONS")
            .body(Vec::new())
            .unwrap();
    }
    if req.uri().path() != "/frame" {
        return build_cors_response(404, None, Vec::new());
    }
    let jpeg_opt = last_rx_frame_mutex().lock().unwrap().clone();
    match jpeg_opt {
        Some(bytes) if !bytes.is_empty() => build_cors_response(200, Some("image/jpeg"), bytes),
        _ => build_cors_response(404, None, Vec::new()),
    }
}

/// Opens the screen viewer window for `pc_id` (connecting first if needed); `viewer_ready` sends `screen-req`.
pub fn open_viewer(pc_id: &str) -> Value {
    if !crate::kvm::is_active() {
        return json!({ "ok": false, "error": "Compartilhamento de Teclado e Mouse indisponível." });
    }
    let target_id = pc_id.trim();
    if target_id.is_empty() {
        return json!({ "ok": false, "error": "Computador inválido." });
    }

    let need_connect = match link::active_session() {
        Some(sess) => sess.pc_id != target_id,
        None => true,
    };
    if need_connect {
        let res = link::connect_to_peer(target_id);
        if res.get("ok").and_then(Value::as_bool) != Some(true) {
            return res;
        }
    }

    let Some((session_id, sess)) = link::active_session_with_id() else {
        return json!({ "ok": false, "error": "Sessão não conectada." });
    };
    if sess.pc_id != target_id {
        return json!({ "ok": false, "error": "Sessão mudou antes de pedir a tela." });
    }

    stop_active_screen_internal(false, None);

    *last_rx_frame_mutex().lock().unwrap() = None;
    clear_video_rx_queue();
    LAST_RX_SEQ.store(0, Ordering::Relaxed);
    LAST_RX_W.store(0, Ordering::Relaxed);
    LAST_RX_H.store(0, Ordering::Relaxed);

    let run_id = SESSION_RUN_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    {
        let mut g = screen_session_mutex().lock().unwrap();
        *g = Some(ActiveScreenSession {
            role: ScreenRole::Viewer,
            session_id,
            pc_id: sess.pc_id.clone(),
            name: sess.name.clone(),
            monitor_id: String::new(),
            run_id,
            req_sent: false,
            wants_h264: false,
        });
    }

    set_and_emit_viewer_status(json!({
        "state": "waiting",
        "name": sess.name,
        "pcId": sess.pc_id,
    }));
    crate::kvm::emit_state();

    let name_for_win = sess.name.clone();
    std::thread::spawn(move || {
        crate::kvm_window::open_screen(&name_for_win);
    });

    json!({ "ok": true })
}

/// Called by `screen.js` after testing `VideoDecoder.isConfigSupported`, right before requesting the stream.
pub fn viewer_ready(codecs: &[String], profiles: &[String]) -> Value {
    let mut should_send = false;
    {
        let mut g = screen_session_mutex().lock().unwrap();
        if let Some(s) = g.as_mut() {
            if s.role == ScreenRole::Viewer && !s.req_sent && is_current_link_session(s.session_id) {
                s.req_sent = true;
                should_send = true;
            }
        }
    }
    if !should_send {
        return json!({ "ok": false });
    }

    let safe_codecs: Vec<&str> = if codecs.is_empty() {
        vec!["jpeg"]
    } else {
        codecs.iter().map(|s| s.as_str()).collect()
    };
    link::send_high_json(&json!({
        "type": "screen-req",
        "codecs": safe_codecs,
        "profiles": profiles,
    }));
    json!({ "ok": true })
}

pub fn request_keyframe_from_viewer() {
    let (is_viewer, session_id) = {
        let g = screen_session_mutex().lock().unwrap();
        match g.as_ref() {
            Some(s) if s.role == ScreenRole::Viewer => (true, s.session_id),
            _ => (false, 0),
        }
    };
    if is_viewer && is_current_link_session(session_id) {
        let (lock, _) = video_rx_queue();
        let mut rx = lock.lock().unwrap();
        rx.need_keyframe = true;
        if rx.last_keyframe_req.elapsed() >= Duration::from_millis(300) {
            rx.last_keyframe_req = Instant::now();
            link::send_high_json(&json!({ "type": "screen-keyframe" }));
        }
    }
}

pub fn close_viewer() {
    let was_viewer = {
        let g = screen_session_mutex().lock().unwrap();
        g.as_ref().map_or(false, |s| s.role == ScreenRole::Viewer)
    };
    if was_viewer {
        link::send_high_json(&json!({
            "type": "screen-stop",
            "by": "viewer",
        }));
    }
    set_viewer_control(false);
    stop_active_screen_internal(false, None);
    *viewer_status_mutex().lock().unwrap() = Value::Null;
    std::thread::spawn(crate::kvm_window::close_screen);
    crate::kvm::emit_state();
}

pub fn on_screen_window_destroyed() {
    let has_viewer = {
        let g = screen_session_mutex().lock().unwrap();
        g.as_ref().map_or(false, |s| s.role == ScreenRole::Viewer)
    };
    set_viewer_control(false);
    if has_viewer {
        link::send_high_json(&json!({
            "type": "screen-stop",
            "by": "viewer",
        }));
        stop_active_screen_internal(false, None);
        crate::kvm::emit_state();
    }
    *viewer_status_mutex().lock().unwrap() = Value::Null;
}

pub fn select_monitor(monitor_id: &str) -> Value {
    let id = monitor_id.trim();
    if id.is_empty() {
        return json!({ "ok": false });
    }
    let is_viewer = {
        let g = screen_session_mutex().lock().unwrap();
        g.as_ref().map_or(false, |s| s.role == ScreenRole::Viewer)
    };
    if !is_viewer {
        return json!({ "ok": false });
    }
    link::send_high_json(&json!({
        "type": "screen-select",
        "monitorId": id,
    }));
    json!({ "ok": true })
}

pub fn ack_frame(seq: u64) {
    if seq == 0 {
        return;
    }
    let is_viewer = {
        let g = screen_session_mutex().lock().unwrap();
        g.as_ref().map_or(false, |s| s.role == ScreenRole::Viewer)
    };
    if is_viewer {
        link::send_high_json(&json!({
            "type": "screen-ack",
            "seq": seq,
        }));
    }
}

pub fn set_viewer_control(on: bool) {
    let prev = VIEWER_EDGE_SUSPENDED.swap(on, Ordering::SeqCst);
    if on {
        crate::kvm::capture::release_local_control(None);
    }
    if prev != on {
        let is_viewer = {
            let g = screen_session_mutex().lock().unwrap();
            g.as_ref().map_or(false, |s| s.role == ScreenRole::Viewer)
        };
        if is_viewer {
            link::send_high_json(&json!({
                "type": "screen-control",
                "on": on,
            }));
        }
    }
}

pub fn send_viewer_input(obj: &Value) {
    let is_viewer = {
        let g = screen_session_mutex().lock().unwrap();
        g.as_ref().map_or(false, |s| s.role == ScreenRole::Viewer)
    };
    if !is_viewer {
        return;
    }
    let Some(kind) = obj.get("type").and_then(Value::as_str) else { return };
    match kind {
        "abs-move" => {
            let x = obj.get("x").and_then(Value::as_f64).unwrap_or(0.0).clamp(0.0, 1.0);
            let y = obj.get("y").and_then(Value::as_f64).unwrap_or(0.0).clamp(0.0, 1.0);
            link::send_high_json(&json!({
                "type": "abs-move",
                "x": x,
                "y": y,
            }));
        }
        "button" => {
            let button = obj.get("button").and_then(Value::as_str).unwrap_or("left");
            let down = obj.get("down").and_then(Value::as_bool).unwrap_or(false);
            link::send_high_json(&json!({
                "type": "button",
                "button": button,
                "down": down,
            }));
        }
        "wheel" => {
            let delta = obj.get("delta").and_then(Value::as_i64).unwrap_or(0) as i32;
            let horizontal = obj.get("horizontal").and_then(Value::as_bool).unwrap_or(false);
            if delta != 0 {
                link::send_high_json(&json!({
                    "type": "wheel",
                    "delta": delta,
                    "horizontal": horizontal,
                }));
            }
        }
        "key" => {
            let code = obj.get("code").and_then(Value::as_str).unwrap_or("");
            let down = obj.get("down").and_then(Value::as_bool).unwrap_or(false);
            if let Some((scan, extended)) = code_to_scancode(code) {
                link::send_high_json(&json!({
                    "type": "key",
                    "vk": 0,
                    "scan": scan,
                    "down": down,
                    "extended": extended,
                }));
            }
        }
        _ => {}
    }
}

pub fn answer_request(accept: bool, dont_ask: bool) -> Value {
    let Some(req) = pending_req_mutex().lock().unwrap().take() else {
        return json!({ "ok": false, "error": "Nenhum pedido pendente." });
    };

    if !is_current_link_session(req.session_id) {
        std::thread::spawn(crate::kvm_window::hide_viewing);
        crate::core::emit("kvm-screen-request", Value::Null);
        crate::kvm::emit_state();
        return json!({ "ok": false, "error": "Conexão encerrada." });
    }

    if !accept {
        link::send_high_json(&json!({
            "type": "screen-answer",
            "ok": false,
            "reason": "denied",
        }));
        std::thread::spawn(crate::kvm_window::hide_viewing);
        crate::core::emit("kvm-screen-request", Value::Null);
        crate::kvm::emit_state();
        return json!({ "ok": true });
    }

    if dont_ask {
        store::set_peer_screen_trusted(&req.pc_id, true);
    }

    start_viewed_session(
        req.session_id,
        req.pc_id,
        req.name,
        req.monitor_id,
        req.wants_h264,
        req.allowed_profiles,
    );
    crate::core::emit("kvm-screen-request", Value::Null);
    crate::kvm::emit_state();
    json!({ "ok": true })
}

pub fn stop_viewed() {
    let was_viewed = {
        let g = screen_session_mutex().lock().unwrap();
        g.as_ref().map_or(false, |s| s.role == ScreenRole::Viewed)
    };
    if was_viewed {
        link::send_high_json(&json!({
            "type": "screen-stop",
            "by": "viewed",
        }));
    }
    stop_active_screen_internal(true, None);
    crate::kvm::emit_state();
}

pub fn stop() {
    set_viewer_control(false);
    VIEWED_EDGE_SUSPENDED.store(false, Ordering::SeqCst);
    *pending_req_mutex().lock().unwrap() = None;
    crate::core::emit("kvm-screen-request", Value::Null);
    stop_active_screen_internal(true, Some("stopped"));
    std::thread::spawn(crate::kvm_window::close_screen);
    crate::kvm::emit_state();
}

pub fn on_link_lost() {
    set_viewer_control(false);
    VIEWED_EDGE_SUSPENDED.store(false, Ordering::SeqCst);
    *pending_req_mutex().lock().unwrap() = None;
    crate::core::emit("kvm-screen-request", Value::Null);
    stop_active_screen_internal(true, Some("lost"));
    crate::kvm::emit_state();
}

fn stop_active_screen_internal(hide_pill: bool, viewer_end_state: Option<&str>) {
    SESSION_RUN_GEN.fetch_add(1, Ordering::SeqCst);
    let prev = screen_session_mutex().lock().unwrap().take();
    VIEWED_EDGE_SUSPENDED.store(false, Ordering::SeqCst);
    FORCE_KEYFRAME.store(false, Ordering::SeqCst);
    link::clear_video_queue();
    clear_video_rx_queue();

    if let Some(sess) = prev {
        match sess.role {
            ScreenRole::Viewed => {
                inject::release_screen_inputs();
                if hide_pill {
                    std::thread::spawn(crate::kvm_window::hide_viewing);
                }
            }
            ScreenRole::Viewer => {
                set_viewer_control(false);
                if let Some(st) = viewer_end_state {
                    set_and_emit_viewer_status(json!({
                        "state": st,
                        "name": sess.name,
                    }));
                }
            }
        }
    } else if hide_pill {
        std::thread::spawn(crate::kvm_window::hide_viewing);
    }

    let mut flow = flow_mutex().lock().unwrap();
    *flow = FlowControlState::default();
}

// --- Incoming wire handlers ---

fn parse_requested_codecs(msg: &Value) -> (bool, Vec<video::H264Profile>) {
    let wants_h264 = msg
        .get("codecs")
        .and_then(Value::as_array)
        .map_or(false, |arr| arr.iter().any(|v| v.as_str() == Some("h264")));
    if !wants_h264 {
        return (false, Vec::new());
    }
    let mut profiles = Vec::new();
    if let Some(arr) = msg.get("profiles").and_then(Value::as_array) {
        for v in arr {
            match v.as_str() {
                Some(video::H264_PROFILE_MAIN) if !profiles.contains(&video::H264Profile::Main) => {
                    profiles.push(video::H264Profile::Main);
                }
                Some(video::H264_PROFILE_BASELINE)
                    if !profiles.contains(&video::H264Profile::Baseline) =>
                {
                    profiles.push(video::H264Profile::Baseline);
                }
                _ => {}
            }
        }
    }
    if profiles.is_empty() {
        profiles.push(video::H264Profile::Main);
        profiles.push(video::H264Profile::Baseline);
    }
    (true, profiles)
}

pub fn handle_incoming_req(session_id: u64, msg: &Value) {
    if !is_current_link_session(session_id) {
        return;
    }
    let Some((cur_id, sess)) = link::active_session_with_id() else { return };
    if cur_id != session_id {
        return;
    }

    if !store::is_screen_share_enabled() {
        link::send_high_json(&json!({
            "type": "screen-answer",
            "ok": false,
            "reason": "disabled",
        }));
        return;
    }

    let requested_mon = msg
        .get("monitorId")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let (wants_h264, allowed_profiles) = parse_requested_codecs(msg);

    if store::is_peer_screen_trusted(&sess.pc_id) {
        *pending_req_mutex().lock().unwrap() = None;
        crate::core::emit("kvm-screen-request", Value::Null);
        start_viewed_session(
            session_id,
            sess.pc_id,
            sess.name,
            requested_mon,
            wants_h264,
            allowed_profiles,
        );
        crate::kvm::emit_state();
        return;
    }

    let req_id = SESSION_RUN_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let peer_id = sess.pc_id.clone();
    let peer_name = sess.name.clone();
    {
        let mut p = pending_req_mutex().lock().unwrap();
        *p = Some(PendingScreenRequest {
            req_id,
            session_id,
            pc_id: peer_id.clone(),
            name: peer_name.clone(),
            monitor_id: requested_mon,
            wants_h264,
            allowed_profiles,
        });
    }

    crate::core::emit(
        "kvm-screen-request",
        json!({
            "pcId": peer_id,
            "name": peer_name,
        }),
    );
    crate::kvm::emit_state();

    let name_for_win = peer_name.clone();
    std::thread::spawn(move || {
        crate::kvm_window::show_viewing("request", &name_for_win);
    });

    // Auto-deny after 30 seconds without an answer
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(REQUEST_TIMEOUT_SECS));
        let expired = {
            let mut p = pending_req_mutex().lock().unwrap();
            if p.as_ref().map_or(false, |r| r.req_id == req_id) {
                p.take()
            } else {
                None
            }
        };
        if let Some(req) = expired {
            if is_current_link_session(req.session_id) {
                link::send_high_json(&json!({
                    "type": "screen-answer",
                    "ok": false,
                    "reason": "timeout",
                }));
            }
            std::thread::spawn(crate::kvm_window::hide_viewing);
            crate::core::emit("kvm-screen-request", Value::Null);
            crate::kvm::emit_state();
        }
    });
}

fn start_viewed_session(
    session_id: u64,
    peer_id: String,
    peer_name: String,
    requested_mon: String,
    wants_h264: bool,
    allowed_profiles: Vec<video::H264Profile>,
) {
    stop_active_screen_internal(false, None);

    let mons = monitors::list_monitors();
    let selected_id = resolve_monitor(&mons, &requested_mon).id;
    let run_id = SESSION_RUN_GEN.fetch_add(1, Ordering::SeqCst) + 1;

    {
        let mut flow = flow_mutex().lock().unwrap();
        *flow = FlowControlState::default();
        if !wants_h264 {
            flow.max_width = 1920;
        }
    }
    {
        let mut g = screen_session_mutex().lock().unwrap();
        *g = Some(ActiveScreenSession {
            role: ScreenRole::Viewed,
            session_id,
            pc_id: peer_id,
            name: peer_name.clone(),
            monitor_id: selected_id.clone(),
            run_id,
            req_sent: false,
            wants_h264,
        });
    }

    let pill_name = peer_name.clone();
    std::thread::spawn(move || {
        crate::kvm_window::show_viewing("pill", &pill_name);
    });

    std::thread::spawn(move || {
        capture_and_stream_loop(run_id, session_id, mons, selected_id, wants_h264, allowed_profiles);
    });
}

pub fn handle_incoming_answer(session_id: u64, msg: &Value) {
    if !is_current_link_session(session_id) {
        return;
    }
    let is_waiting_viewer = {
        let g = screen_session_mutex().lock().unwrap();
        g.as_ref()
            .map_or(false, |s| s.role == ScreenRole::Viewer && s.session_id == session_id)
    };
    if !is_waiting_viewer {
        return;
    }

    let ok = msg.get("ok").and_then(Value::as_bool).unwrap_or(false);
    if !ok {
        let reason = msg
            .get("reason")
            .and_then(Value::as_str)
            .unwrap_or("denied")
            .to_string();
        let peer_name = {
            let g = screen_session_mutex().lock().unwrap();
            g.as_ref().map(|s| s.name.clone()).unwrap_or_default()
        };
        stop_active_screen_internal(false, None);
        set_and_emit_viewer_status(json!({
            "state": "denied",
            "reason": reason,
            "name": peer_name,
        }));
        crate::kvm::emit_state();
        return;
    }

    let codec = msg.get("codec").and_then(Value::as_str).unwrap_or("jpeg").to_string();
    let profile = msg.get("profile").and_then(Value::as_str).map(|s| s.to_string());
    let peer_name = {
        let g = screen_session_mutex().lock().unwrap();
        g.as_ref().map(|s| s.name.clone()).unwrap_or_default()
    };
    let prev_mon_fields = viewer_status_mutex().lock().unwrap().clone();
    let mut next_st = json!({
        "state": "live",
        "name": peer_name,
        "codec": codec,
        "profile": profile,
    });
    if let Some(obj) = prev_mon_fields.as_object() {
        if let Some(list) = obj.get("monitors") {
            next_st["monitors"] = list.clone();
        }
        if let Some(cur) = obj.get("current") {
            next_st["current"] = cur.clone();
        }
    }
    set_and_emit_viewer_status(next_st);
    crate::kvm::emit_state();
}

pub fn handle_incoming_monitors(session_id: u64, msg: &Value) {
    if !is_current_link_session(session_id) {
        return;
    }
    let is_viewer = {
        let mut g = screen_session_mutex().lock().unwrap();
        if let Some(s) = g.as_mut() {
            if s.role == ScreenRole::Viewer && s.session_id == session_id {
                if let Some(cur) = msg.get("current").and_then(Value::as_str) {
                    s.monitor_id = cur.to_string();
                }
                true
            } else {
                false
            }
        } else {
            false
        }
    };
    if !is_viewer {
        return;
    }

    let list = msg.get("list").cloned().unwrap_or_else(|| json!([]));
    let current = msg.get("current").cloned().unwrap_or(Value::Null);

    let updated = {
        let mut st = viewer_status_mutex().lock().unwrap();
        if let Some(obj) = st.as_object_mut() {
            obj.insert("monitors".to_string(), list.clone());
            obj.insert("current".to_string(), current.clone());
            st.clone()
        } else {
            json!({
                "state": "live",
                "monitors": list,
                "current": current,
            })
        }
    };
    crate::core::emit("kvm-screen-status", updated);
}

pub fn handle_incoming_select(session_id: u64, msg: &Value) {
    if !is_current_link_session(session_id) {
        return;
    }
    let Some(req_id) = msg.get("monitorId").and_then(Value::as_str) else { return };
    let mons = monitors::list_monitors();
    let chosen = resolve_monitor(&mons, req_id).id;

    let updated = {
        let mut g = screen_session_mutex().lock().unwrap();
        if let Some(s) = g.as_mut() {
            if s.role == ScreenRole::Viewed && s.session_id == session_id {
                s.monitor_id = chosen.clone();
                true
            } else {
                false
            }
        } else {
            false
        }
    };
    if updated {
        link::send_high_json(&json!({
            "type": "screen-monitors",
            "list": mons,
            "current": chosen,
        }));
    }
}

pub fn handle_incoming_ack(session_id: u64, msg: &Value) {
    if !is_current_link_session(session_id) {
        return;
    }
    let wants_h264 = {
        let g = screen_session_mutex().lock().unwrap();
        match g.as_ref() {
            Some(s) if s.role == ScreenRole::Viewed && s.session_id == session_id => s.wants_h264,
            _ => return,
        }
    };

    let ack_seq = msg.get("seq").and_then(Value::as_u64).unwrap_or(0);
    if ack_seq == 0 {
        return;
    }

    let mut flow = flow_mutex().lock().unwrap();
    let mut matched_rtt: Option<u64> = None;
    while let Some(&(seq, sent_at, bytes)) = flow.in_flight.front() {
        if seq <= ack_seq {
            flow.in_flight.pop_front();
            flow.in_flight_bytes = flow.in_flight_bytes.saturating_sub(bytes);
            if seq == ack_seq {
                matched_rtt = Some(sent_at.elapsed().as_millis() as u64);
                break;
            }
        } else {
            break;
        }
    }

    if let Some(ack_rtt_ms) = matched_rtt {
        flow.last_ack_rtt_ms = ack_rtt_ms;
        let hb_rtt = LINK_RTT_MS.load(Ordering::Relaxed);
        let eff_rtt = if hb_rtt > 0 { ack_rtt_ms.max(hb_rtt) } else { ack_rtt_ms };

        if wants_h264 {
            if eff_rtt > 80 {
                flow.low_rtt_since = None;
                if flow.last_bitrate_drop.elapsed() >= Duration::from_millis(500) {
                    flow.last_bitrate_drop = Instant::now();
                    if flow.bitrate_bps > MIN_BITRATE_BPS {
                        flow.bitrate_bps = ((flow.bitrate_bps as u64 * 80) / 100)
                            .max(MIN_BITRATE_BPS as u64)
                            as u32;
                    } else if flow.max_width > MIN_VIDEO_WIDTH {
                        flow.max_width = flow.max_width.saturating_sub(320).max(MIN_VIDEO_WIDTH);
                    }
                }
            } else if eff_rtt < 25 {
                let since = *flow.low_rtt_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= Duration::from_secs(2) {
                    flow.low_rtt_since = Some(Instant::now());
                    if flow.bitrate_bps < MAX_BITRATE_BPS {
                        flow.bitrate_bps = ((flow.bitrate_bps as u64 * 110) / 100)
                            .min(MAX_BITRATE_BPS as u64)
                            as u32;
                    } else if flow.max_width < MAX_VIDEO_WIDTH {
                        flow.max_width = (flow.max_width + 320).min(MAX_VIDEO_WIDTH);
                    }
                }
            } else {
                flow.low_rtt_since = None;
            }
        } else if eff_rtt > 200 {
            if flow.quality > 40 {
                flow.quality = flow.quality.saturating_sub(10).max(40);
            } else if flow.max_width > 1280 {
                flow.max_width = flow.max_width.saturating_sub(320).max(1280);
            }
        } else if eff_rtt < 80 {
            if flow.max_width < 1920 {
                flow.max_width = (flow.max_width + 160).min(1920);
            } else if flow.quality < 70 {
                flow.quality = (flow.quality + 5).min(70);
            }
        }
    }
}

pub fn handle_incoming_keyframe(session_id: u64) {
    if !is_current_link_session(session_id) {
        return;
    }
    let is_viewed = {
        let g = screen_session_mutex().lock().unwrap();
        g.as_ref()
            .map_or(false, |s| s.role == ScreenRole::Viewed && s.session_id == session_id)
    };
    if is_viewed {
        FORCE_KEYFRAME.store(true, Ordering::SeqCst);
    }
}

pub fn handle_incoming_stop(session_id: u64, msg: &Value) {
    if !is_current_link_session(session_id) {
        return;
    }
    let by = msg.get("by").and_then(Value::as_str).unwrap_or("peer");
    let role = {
        let g = screen_session_mutex().lock().unwrap();
        g.as_ref()
            .filter(|s| s.session_id == session_id)
            .map(|s| s.role)
    };

    match role {
        Some(ScreenRole::Viewed) => {
            stop_active_screen_internal(true, None);
            crate::kvm::emit_state();
        }
        Some(ScreenRole::Viewer) => {
            set_viewer_control(false);
            let peer_name = {
                let g = screen_session_mutex().lock().unwrap();
                g.as_ref().map(|s| s.name.clone()).unwrap_or_default()
            };
            stop_active_screen_internal(false, None);
            set_and_emit_viewer_status(json!({
                "state": "stopped",
                "reason": by,
                "name": peer_name,
            }));
            crate::kvm::emit_state();
        }
        None => {}
    }
}

pub fn handle_incoming_control(session_id: u64, msg: &Value) {
    if !is_current_link_session(session_id) {
        return;
    }
    let is_viewed = {
        let g = screen_session_mutex().lock().unwrap();
        g.as_ref()
            .map_or(false, |s| s.role == ScreenRole::Viewed && s.session_id == session_id)
    };
    if !is_viewed {
        return;
    }
    let on = msg.get("on").and_then(Value::as_bool).unwrap_or(false);
    VIEWED_EDGE_SUSPENDED.store(on, Ordering::SeqCst);
    if on {
        crate::kvm::capture::release_local_control(None);
    } else {
        inject::release_screen_inputs();
    }
}

pub fn handle_incoming_abs_move(session_id: u64, msg: &Value) {
    if !is_current_link_session(session_id) {
        return;
    }
    let mon_id = {
        let g = screen_session_mutex().lock().unwrap();
        let Some(s) = g.as_ref() else {
            return;
        };
        if s.role != ScreenRole::Viewed || s.session_id != session_id {
            return;
        }
        s.monitor_id.clone()
    };

    let x = msg.get("x").and_then(Value::as_f64).unwrap_or(0.5);
    let y = msg.get("y").and_then(Value::as_f64).unwrap_or(0.5);
    let mons = monitors::list_monitors();
    let mon = resolve_monitor(&mons, &mon_id);
    inject::handle_screen_abs_move(&mon, x, y);
}

pub fn handle_incoming_cursor(session_id: u64, msg: &Value) {
    if !is_current_link_session(session_id) {
        return;
    }
    let is_viewer = {
        let g = screen_session_mutex().lock().unwrap();
        g.as_ref()
            .map_or(false, |s| s.role == ScreenRole::Viewer && s.session_id == session_id)
    };
    if !is_viewer {
        return;
    }

    let seq = LAST_RX_SEQ.load(Ordering::Relaxed);
    let cx = msg.get("cx").and_then(Value::as_f64).unwrap_or(0.0);
    let cy = msg.get("cy").and_then(Value::as_f64).unwrap_or(0.0);
    let cursor = msg.get("cursor").and_then(Value::as_bool).unwrap_or(false);
    let rtt = LINK_RTT_MS.load(Ordering::Relaxed);

    crate::core::emit(
        "kvm-screen-frame",
        json!({
            "seq": seq,
            "w": LAST_RX_W.load(Ordering::Relaxed),
            "h": LAST_RX_H.load(Ordering::Relaxed),
            "cx": cx,
            "cy": cy,
            "cursor": cursor,
            "cursorOnly": true,
            "rtt": rtt,
        }),
    );
}

pub fn handle_incoming_meta(session_id: u64, msg: &Value) {
    if !is_current_link_session(session_id) {
        return;
    }
    let is_viewer = {
        let g = screen_session_mutex().lock().unwrap();
        g.as_ref()
            .map_or(false, |s| s.role == ScreenRole::Viewer && s.session_id == session_id)
    };
    if !is_viewer {
        return;
    }

    let w = msg.get("w").and_then(Value::as_u64).unwrap_or(0);
    let h = msg.get("h").and_then(Value::as_u64).unwrap_or(0);
    if w > 0 && h > 0 {
        LAST_RX_W.store(w, Ordering::Relaxed);
        LAST_RX_H.store(h, Ordering::Relaxed);
    }
    let rtt_hdr = msg.get("rtt").and_then(Value::as_u64).unwrap_or(0);
    let link_rtt = LINK_RTT_MS.load(Ordering::Relaxed);
    let rtt = if link_rtt > 0 { link_rtt } else { rtt_hdr };

    crate::core::emit(
        "kvm-screen-frame",
        json!({
            "seq": LAST_RX_SEQ.load(Ordering::Relaxed),
            "w": LAST_RX_W.load(Ordering::Relaxed),
            "h": LAST_RX_H.load(Ordering::Relaxed),
            "metaOnly": true,
            "rtt": rtt,
        }),
    );
}

pub fn handle_incoming_video_gap(session_id: u64) {
    if !is_current_link_session(session_id) {
        return;
    }
    let is_viewer = {
        let g = screen_session_mutex().lock().unwrap();
        g.as_ref()
            .map_or(false, |s| s.role == ScreenRole::Viewer && s.session_id == session_id)
    };
    if !is_viewer {
        return;
    }
    let (lock, _) = video_rx_queue();
    let mut rx = lock.lock().unwrap();
    rx.need_keyframe = true;
    if rx.last_keyframe_req.elapsed() >= Duration::from_millis(300) {
        rx.last_keyframe_req = Instant::now();
        link::send_high_json(&json!({ "type": "screen-keyframe" }));
    }
}

pub fn handle_incoming_video_frame(
    session_id: u64,
    seq: u32,
    is_keyframe: bool,
    ts: u32,
    data: Vec<u8>,
) {
    if !is_current_link_session(session_id) || data.is_empty() {
        return;
    }
    let is_viewer = {
        let g = screen_session_mutex().lock().unwrap();
        g.as_ref()
            .map_or(false, |s| s.role == ScreenRole::Viewer && s.session_id == session_id)
    };
    if !is_viewer {
        return;
    }

    LAST_RX_SEQ.store(seq as u64, Ordering::Relaxed);

    let (lock, cvar) = video_rx_queue();
    let mut rx = lock.lock().unwrap();
    if rx.need_keyframe && !is_keyframe {
        return;
    }
    if rx.frames.len() >= MAX_RX_VIDEO_FRAMES
        || rx.total_bytes.saturating_add(data.len()) > MAX_RX_VIDEO_BYTES
    {
        rx.frames.clear();
        rx.total_bytes = 0;
        if !is_keyframe {
            rx.need_keyframe = true;
            if rx.last_keyframe_req.elapsed() >= Duration::from_millis(300) {
                rx.last_keyframe_req = Instant::now();
                link::send_high_json(&json!({ "type": "screen-keyframe" }));
            }
            return;
        }
    }

    if is_keyframe {
        rx.need_keyframe = false;
    }
    rx.total_bytes += data.len();
    rx.frames.push_back(VideoRxFrame {
        seq,
        is_keyframe,
        ts,
        data,
    });
    cvar.notify_all();
}

pub fn handle_incoming_frame(session_id: u64, hdr: &Value, chunk: &[u8]) {
    if !is_current_link_session(session_id) {
        return;
    }
    let is_viewer = {
        let g = screen_session_mutex().lock().unwrap();
        g.as_ref()
            .map_or(false, |s| s.role == ScreenRole::Viewer && s.session_id == session_id)
    };
    if !is_viewer || chunk.is_empty() {
        return;
    }

    let seq = hdr.get("seq").and_then(Value::as_u64).unwrap_or(0);
    let w = hdr.get("w").and_then(Value::as_u64).unwrap_or(0);
    let h = hdr.get("h").and_then(Value::as_u64).unwrap_or(0);
    let cx = hdr.get("cx").and_then(Value::as_f64).unwrap_or(0.0);
    let cy = hdr.get("cy").and_then(Value::as_f64).unwrap_or(0.0);
    let cursor = hdr.get("cursor").and_then(Value::as_bool).unwrap_or(false);
    let rtt_hdr = hdr.get("rtt").and_then(Value::as_u64).unwrap_or(0);
    let link_rtt = LINK_RTT_MS.load(Ordering::Relaxed);
    let rtt = if link_rtt > 0 { link_rtt } else { rtt_hdr };

    LAST_RX_SEQ.store(seq, Ordering::Relaxed);
    LAST_RX_W.store(w, Ordering::Relaxed);
    LAST_RX_H.store(h, Ordering::Relaxed);
    *last_rx_frame_mutex().lock().unwrap() = Some(chunk.to_vec());

    crate::core::emit(
        "kvm-screen-frame",
        json!({
            "seq": seq,
            "w": w,
            "h": h,
            "cx": cx,
            "cy": cy,
            "cursor": cursor,
            "rtt": rtt,
        }),
    );
}

// --- Capture & Encoding Pipeline (Viewed PC) ---

fn resolve_monitor(mons: &[monitors::MonitorInfo], target_id: &str) -> monitors::MonitorInfo {
    if !target_id.is_empty() {
        if let Some(m) = mons.iter().find(|m| m.id == target_id) {
            return m.clone();
        }
        if let Some(dev) = target_id.split('_').next() {
            if let Some(m) = mons.iter().find(|m| m.device == dev) {
                return m.clone();
            }
        }
    }
    mons.iter()
        .find(|m| m.primary)
        .or_else(|| mons.first())
        .cloned()
        .unwrap_or_else(|| monitors::MonitorInfo {
            id: "\\\\.\\DISPLAY1_1920x1080".to_string(),
            device: "\\\\.\\DISPLAY1".to_string(),
            name: "Monitor Principal".to_string(),
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            primary: true,
            scale: 1.0,
        })
}

fn current_viewed_monitor_id(run_id: u64, session_id: u64) -> Option<String> {
    if !is_current_link_session(session_id) {
        return None;
    }
    let g = screen_session_mutex().lock().unwrap();
    let s = g.as_ref()?;
    if s.run_id == run_id && s.session_id == session_id && s.role == ScreenRole::Viewed {
        Some(s.monitor_id.clone())
    } else {
        None
    }
}

#[cfg(windows)]
fn current_cursor_for_monitor(mon: &monitors::MonitorInfo) -> (f64, f64, bool) {
    let mut ci = CURSORINFO {
        cbSize: std::mem::size_of::<CURSORINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetCursorInfo(&mut ci) }.is_err() {
        return (0.0, 0.0, false);
    }
    if (ci.flags.0 & CURSOR_SHOWING.0) == 0 {
        return (0.0, 0.0, false);
    }
    let x = ci.ptScreenPos.x;
    let y = ci.ptScreenPos.y;
    if x < mon.x || x >= mon.x + mon.width || y < mon.y || y >= mon.y + mon.height {
        return (0.0, 0.0, false);
    }
    let nx = ((x - mon.x) as f64 / (mon.width.max(1) as f64)).clamp(0.0, 1.0);
    let ny = ((y - mon.y) as f64 / (mon.height.max(1) as f64)).clamp(0.0, 1.0);
    (nx, ny, true)
}

#[cfg(windows)]
mod win_screen_capture {
use super::*;

pub(super) enum DxgiOutcome {
    Frame { width: u32, height: u32 },
    NoChange,
    AccessLost,
    Failed,
}

struct FrameReleaseGuard<'a>(&'a IDXGIOutputDuplication);
impl Drop for FrameReleaseGuard<'_> {
    fn drop(&mut self) {
        unsafe {
            let _ = self.0.ReleaseFrame();
        }
    }
}

struct DxgiCapturer {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    dupl: IDXGIOutputDuplication,
    staging: Option<ID3D11Texture2D>,
    staging_w: u32,
    staging_h: u32,
    monitor_w: u32,
    monitor_h: u32,
}

impl DxgiCapturer {
    fn new(mon: &monitors::MonitorInfo) -> Option<Self> {
        unsafe {
            let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
            let mut a_idx = 0u32;
            loop {
                let adapter = match factory.EnumAdapters1(a_idx) {
                    Ok(a) => a,
                    Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
                    Err(_) => {
                        a_idx += 1;
                        continue;
                    }
                };
                a_idx += 1;

                let mut o_idx = 0u32;
                loop {
                    let output = match adapter.EnumOutputs(o_idx) {
                        Ok(o) => o,
                        Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
                        Err(_) => {
                            o_idx += 1;
                            continue;
                        }
                    };
                    o_idx += 1;

                    let Ok(desc) = output.GetDesc() else { continue };
                    if !desc.AttachedToDesktop.as_bool() {
                        continue;
                    }
                    let dev_len = desc
                        .DeviceName
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(desc.DeviceName.len());
                    let dev_name = String::from_utf16_lossy(&desc.DeviceName[..dev_len]);
                    let rc: RECT = desc.DesktopCoordinates;
                    let matches = dev_name == mon.device
                        || (rc.left == mon.x
                            && rc.top == mon.y
                            && (rc.right - rc.left) == mon.width
                            && (rc.bottom - rc.top) == mon.height);
                    if !matches {
                        continue;
                    }

                    let dxgi_adapter: IDXGIAdapter = adapter.cast().ok()?;
                    let mut dev_opt: Option<ID3D11Device> = None;
                    let mut ctx_opt: Option<ID3D11DeviceContext> = None;
                    let levels = [
                        D3D_FEATURE_LEVEL_11_0,
                        D3D_FEATURE_LEVEL_10_1,
                        D3D_FEATURE_LEVEL_10_0,
                    ];
                    if D3D11CreateDevice(
                        Some(&dxgi_adapter),
                        D3D_DRIVER_TYPE_UNKNOWN,
                        HMODULE::default(),
                        D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                        Some(&levels),
                        D3D11_SDK_VERSION,
                        Some(&mut dev_opt),
                        None,
                        Some(&mut ctx_opt),
                    )
                    .is_err()
                    {
                        return None;
                    }

                    let device = dev_opt?;
                    let context = ctx_opt?;
                    let output1: IDXGIOutput1 = output.cast().ok()?;
                    let dupl = output1.DuplicateOutput(&device).ok()?;

                    return Some(Self {
                        device,
                        context,
                        dupl,
                        staging: None,
                        staging_w: 0,
                        staging_h: 0,
                        monitor_w: mon.width.max(1) as u32,
                        monitor_h: mon.height.max(1) as u32,
                    });
                }
            }
            None
        }
    }

    fn capture_rgb(&mut self, max_width: u32, rgb_out: &mut Vec<u8>) -> DxgiOutcome {
        unsafe {
            let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut resource: Option<IDXGIResource> = None;
            let res = self.dupl.AcquireNextFrame(16, &mut info, &mut resource);
            if let Err(e) = res {
                let code = e.code();
                if code == DXGI_ERROR_WAIT_TIMEOUT {
                    return DxgiOutcome::NoChange;
                }
                if code == DXGI_ERROR_ACCESS_LOST {
                    return DxgiOutcome::AccessLost;
                }
                return DxgiOutcome::Failed;
            }
            let _release_guard = FrameReleaseGuard(&self.dupl);

            if info.LastPresentTime == 0 && info.AccumulatedFrames == 0 {
                return DxgiOutcome::NoChange;
            }

            let Some(res_iface) = resource else {
                return DxgiOutcome::Failed;
            };
            let Ok(src_tex) = res_iface.cast::<ID3D11Texture2D>() else {
                return DxgiOutcome::Failed;
            };

            let mut desc = D3D11_TEXTURE2D_DESC::default();
            src_tex.GetDesc(&mut desc);
            if (desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM
                && desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM_SRGB)
                || desc.Width != self.monitor_w
                || desc.Height != self.monitor_h
            {
                return DxgiOutcome::Failed;
            }

            if self.staging.is_none() || self.staging_w != desc.Width || self.staging_h != desc.Height
            {
                let staging_desc = D3D11_TEXTURE2D_DESC {
                    Width: desc.Width,
                    Height: desc.Height,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: desc.Format,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_STAGING,
                    BindFlags: 0,
                    CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                    MiscFlags: 0,
                };
                let mut tex_opt: Option<ID3D11Texture2D> = None;
                if self
                    .device
                    .CreateTexture2D(&staging_desc, None, Some(&mut tex_opt))
                    .is_err()
                {
                    return DxgiOutcome::Failed;
                }
                self.staging = tex_opt;
                self.staging_w = desc.Width;
                self.staging_h = desc.Height;
            }

            let Some(ref staging) = self.staging else {
                return DxgiOutcome::Failed;
            };
            let Ok(dst_res) = staging.cast::<ID3D11Resource>() else {
                return DxgiOutcome::Failed;
            };
            let Ok(src_res) = src_tex.cast::<ID3D11Resource>() else {
                return DxgiOutcome::Failed;
            };
            self.context.CopyResource(&dst_res, &src_res);

            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            if self
                .context
                .Map(&dst_res, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .is_err()
            {
                return DxgiOutcome::Failed;
            }

            let pitch = mapped.RowPitch as usize;
            let total_bytes = pitch * (desc.Height as usize);
            let src_slice = std::slice::from_raw_parts(mapped.pData as *const u8, total_bytes);
            let (dw, dh) = bgra_to_rgb_scaled(
                src_slice,
                desc.Width,
                desc.Height,
                pitch,
                max_width,
                rgb_out,
            );
            self.context.Unmap(&dst_res, 0);
            DxgiOutcome::Frame {
                width: dw,
                height: dh,
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn capture_nv12(
        &mut self,
        max_width: u32,
        gpu_conv: &mut Option<video::Nv12GpuConverter>,
        h264: &mut Option<video::H264Encoder>,
        allowed_profiles: &[video::H264Profile],
        bitrate_bps: u32,
        cpu_nv12: &mut Vec<u8>,
        pts_hns: i64,
        dur_hns: i64,
        force_idr: bool,
        annexb_out: &mut Vec<u8>,
    ) -> DxgiH264Outcome {
        unsafe {
            let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut resource: Option<IDXGIResource> = None;
            let res = self.dupl.AcquireNextFrame(16, &mut info, &mut resource);
            if let Err(e) = res {
                let code = e.code();
                if code == DXGI_ERROR_WAIT_TIMEOUT {
                    return DxgiH264Outcome::NoChange;
                }
                if code == DXGI_ERROR_ACCESS_LOST {
                    return DxgiH264Outcome::AccessLost;
                }
                return DxgiH264Outcome::Failed;
            }
            let _release_guard = FrameReleaseGuard(&self.dupl);

            if info.LastPresentTime == 0 && info.AccumulatedFrames == 0 {
                return DxgiH264Outcome::NoChange;
            }

            let Some(res_iface) = resource else {
                return DxgiH264Outcome::Failed;
            };
            let Ok(src_tex) = res_iface.cast::<ID3D11Texture2D>() else {
                return DxgiH264Outcome::Failed;
            };

            let mut desc = D3D11_TEXTURE2D_DESC::default();
            src_tex.GetDesc(&mut desc);
            if (desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM
                && desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM_SRGB)
                || desc.Width != self.monitor_w
                || desc.Height != self.monitor_h
            {
                return DxgiH264Outcome::Failed;
            }

            let (dw, dh) = video::even_scaled_dims(desc.Width, desc.Height, max_width);
            let need_recreate = h264.as_ref().map_or(true, |enc| enc.dimensions() != (dw, dh));
            if need_recreate {
                *h264 = video::H264Encoder::new(
                    dw,
                    dh,
                    bitrate_bps,
                    Some(&self.device),
                    allowed_profiles,
                );
                *gpu_conv = None;
            }
            let Some(enc) = h264.as_mut() else {
                return DxgiH264Outcome::NoEncoder;
            };
            enc.set_bitrate(bitrate_bps);

            if gpu_conv
                .as_ref()
                .map_or(true, |c| !c.matches(desc.Width, desc.Height, dw, dh))
            {
                *gpu_conv = video::Nv12GpuConverter::new(
                    &self.device,
                    &self.context,
                    desc.Width,
                    desc.Height,
                    dw,
                    dh,
                );
            }

            let force = force_idr || need_recreate;
            if let Some(conv) = gpu_conv.as_mut() {
                if let Some(nv12_tex) = conv.convert(&src_tex) {
                    // CopyResource + VideoProcessorBlt already consumed src_tex; release DXGI frame early
                    drop(_release_guard);
                    let enc_res = if enc.uses_d3d_surface() {
                        enc.encode_d3d11(nv12_tex, pts_hns, dur_hns, force, annexb_out)
                    } else if conv.copy_nv12_to_cpu(cpu_nv12) {
                        enc.encode_cpu_nv12(cpu_nv12, pts_hns, dur_hns, force, annexb_out)
                    } else {
                        Err(())
                    };
                    return match enc_res {
                        Ok(Some(is_key)) => DxgiH264Outcome::Encoded {
                            width: dw,
                            height: dh,
                            is_keyframe: is_key,
                        },
                        Ok(None) => DxgiH264Outcome::NoChange,
                        Err(()) => {
                            *h264 = None;
                            DxgiH264Outcome::Failed
                        }
                    };
                }
            }

            // Fallback when VideoProcessor isn't available on this GPU: map staging BGRA -> CPU NV12
            if self.staging.is_none() || self.staging_w != desc.Width || self.staging_h != desc.Height
            {
                let staging_desc = D3D11_TEXTURE2D_DESC {
                    Width: desc.Width,
                    Height: desc.Height,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: desc.Format,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_STAGING,
                    BindFlags: 0,
                    CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                    MiscFlags: 0,
                };
                let mut tex_opt: Option<ID3D11Texture2D> = None;
                if self
                    .device
                    .CreateTexture2D(&staging_desc, None, Some(&mut tex_opt))
                    .is_err()
                {
                    return DxgiH264Outcome::Failed;
                }
                self.staging = tex_opt;
                self.staging_w = desc.Width;
                self.staging_h = desc.Height;
            }
            let Some(ref staging) = self.staging else {
                return DxgiH264Outcome::Failed;
            };
            let Ok(dst_res) = staging.cast::<ID3D11Resource>() else {
                return DxgiH264Outcome::Failed;
            };
            let Ok(src_res) = src_tex.cast::<ID3D11Resource>() else {
                return DxgiH264Outcome::Failed;
            };
            self.context.CopyResource(&dst_res, &src_res);
            drop(_release_guard);

            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            if self
                .context
                .Map(&dst_res, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .is_err()
            {
                return DxgiH264Outcome::Failed;
            }
            let pitch = mapped.RowPitch as usize;
            let total_bytes = pitch * (desc.Height as usize);
            let src_slice = std::slice::from_raw_parts(mapped.pData as *const u8, total_bytes);
            video::bgra_to_nv12_cpu(src_slice, desc.Width, desc.Height, pitch, dw, dh, cpu_nv12);
            self.context.Unmap(&dst_res, 0);

            match enc.encode_cpu_nv12(cpu_nv12, pts_hns, dur_hns, force, annexb_out) {
                Ok(Some(is_key)) => DxgiH264Outcome::Encoded {
                    width: dw,
                    height: dh,
                    is_keyframe: is_key,
                },
                Ok(None) => DxgiH264Outcome::NoChange,
                Err(()) => {
                    *h264 = None;
                    DxgiH264Outcome::Failed
                }
            }
        }
    }
}

enum DxgiH264Outcome {
    Encoded {
        width: u32,
        height: u32,
        is_keyframe: bool,
    },
    NoChange,
    AccessLost,
    Failed,
    NoEncoder,
}

fn capture_gdi_bgra(mon: &monitors::MonitorInfo, out: &mut Vec<u8>) -> Option<(u32, u32)> {
    let w = mon.width.max(1);
    let h = mon.height.max(1);
    unsafe {
        let screen_dc = GetDC(HWND::default());
        if screen_dc.is_invalid() {
            return None;
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
        if mem_dc.is_invalid() {
            ReleaseDC(HWND::default(), screen_dc);
            return None;
        }
        let hbm = CreateCompatibleBitmap(screen_dc, w, h);
        if hbm.is_invalid() {
            let _ = DeleteDC(mem_dc);
            ReleaseDC(HWND::default(), screen_dc);
            return None;
        }

        let old = SelectObject(mem_dc, HGDIOBJ(hbm.0));
        let ok_blt = BitBlt(mem_dc, 0, 0, w, h, screen_dc, mon.x, mon.y, SRCCOPY | CAPTUREBLT).is_ok();
        SelectObject(mem_dc, old);

        let mut result = None;
        if ok_blt {
            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = w;
            bmi.bmiHeader.biHeight = -h; // top-down DIB
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB.0;

            let need = (w as usize) * (h as usize) * 4;
            if out.len() != need {
                out.resize(need, 0);
            }
            let lines = GetDIBits(
                mem_dc,
                hbm,
                0,
                h as u32,
                Some(out.as_mut_ptr() as *mut _),
                &mut bmi,
                DIB_RGB_COLORS,
            );
            if lines > 0 {
                result = Some((w as u32, h as u32));
            }
        }

        let _ = DeleteObject(HGDIOBJ(hbm.0));
        let _ = DeleteDC(mem_dc);
        ReleaseDC(HWND::default(), screen_dc);
        result
    }
}

pub(super) fn capture_and_stream_loop(
    run_id: u64,
    session_id: u64,
    initial_mons: Vec<monitors::MonitorInfo>,
    initial_mon_id: String,
    wants_h264: bool,
    allowed_profiles: Vec<video::H264Profile>,
) {
    let init_mon = resolve_monitor(&initial_mons, &initial_mon_id);
    let mut active_mon_id = init_mon.id.clone();
    let mut dxgi: Option<DxgiCapturer> = DxgiCapturer::new(&init_mon);
    let mut next_dxgi_retry = Instant::now() + Duration::from_secs(2);

    let (init_w, init_h) = video::even_scaled_dims(
        init_mon.width.max(2) as u32,
        init_mon.height.max(2) as u32,
        MAX_VIDEO_WIDTH,
    );
    let mut h264: Option<video::H264Encoder> = if wants_h264 {
        video::H264Encoder::new(
            init_w,
            init_h,
            INITIAL_BITRATE_BPS,
            dxgi.as_ref().map(|d| &d.device),
            &allowed_profiles,
        )
    } else {
        None
    };
    let mut use_h264 = wants_h264 && h264.is_some();
    if let Some(ref enc) = h264 {
        link::send_high_json(&json!({
            "type": "screen-answer",
            "ok": true,
            "codec": "h264",
            "profile": enc.profile().codec_string(),
        }));
    } else {
        {
            let mut flow = flow_mutex().lock().unwrap();
            flow.max_width = 1920;
        }
        link::send_high_json(&json!({
            "type": "screen-answer",
            "ok": true,
            "codec": "jpeg",
        }));
    }
    link::send_high_json(&json!({
        "type": "screen-monitors",
        "list": initial_mons,
        "current": init_mon.id,
    }));

    let mut gpu_conv: Option<video::Nv12GpuConverter> = None;
    let stream_start = Instant::now();
    let mut sent_first_frame = false;
    let mut last_gdi_hash: u64 = 0;
    let mut last_keyframe_at = Instant::now() - KEYFRAME_INTERVAL;
    let mut last_meta_dims: (u32, u32) = (0, 0);
    let mut last_meta_at = Instant::now() - Duration::from_secs(1);

    let mut last_cursor_sent: Option<(i32, i32, bool)> = None;
    let mut last_cursor_at = Instant::now() - Duration::from_secs(1);

    let mut gdi_bgra: Vec<u8> = Vec::new();
    let mut cpu_nv12: Vec<u8> = Vec::new();
    let mut annexb_buf: Vec<u8> = Vec::with_capacity(256 * 1024);
    let mut rgb_buf: Vec<u8> = Vec::new();
    let mut jpeg_buf: Vec<u8> = Vec::new();

    while let Some(mon_id) = current_viewed_monitor_id(run_id, session_id) {
        let tick_start = Instant::now();
        let target_interval = if use_h264 {
            TARGET_VIDEO_INTERVAL
        } else {
            TARGET_JPEG_INTERVAL
        };

        let mons = monitors::list_monitors();
        let mon = resolve_monitor(&mons, &mon_id);
        if mon.id != active_mon_id {
            active_mon_id = mon.id.clone();
            dxgi = DxgiCapturer::new(&mon);
            next_dxgi_retry = Instant::now() + Duration::from_secs(2);
            gpu_conv = None;
            h264 = None;
            sent_first_frame = false;
            last_gdi_hash = 0;
            last_keyframe_at = Instant::now() - KEYFRAME_INTERVAL;
            link::clear_video_queue();
        } else if dxgi.is_none() && Instant::now() >= next_dxgi_retry {
            dxgi = DxgiCapturer::new(&mon);
            next_dxgi_retry = Instant::now() + Duration::from_secs(2);
            gpu_conv = None;
        }

        let (can_send, bitrate_bps, quality, max_width, rtt_ms) = {
            let mut flow = flow_mutex().lock().unwrap();
            while let Some(&(_, ts, bytes)) = flow.in_flight.front() {
                if ts.elapsed().as_millis() > IN_FLIGHT_STALE_MS {
                    flow.in_flight.pop_front();
                    flow.in_flight_bytes = flow.in_flight_bytes.saturating_sub(bytes);
                } else {
                    break;
                }
            }
            let ok = if use_h264 {
                flow.in_flight.len() <= MAX_VIDEO_IN_FLIGHT
                    && flow.in_flight_bytes <= MAX_VIDEO_UNACKED_BYTES
            } else {
                flow.in_flight.len() < MAX_JPEG_IN_FLIGHT
            };
            (
                ok,
                flow.bitrate_bps,
                flow.quality,
                flow.max_width,
                flow.last_ack_rtt_ms,
            )
        };

        let (cx, cy, cursor_vis) = current_cursor_for_monitor(&mon);
        let cursor_quant = ((cx * 1000.0).round() as i32, (cy * 1000.0).round() as i32, cursor_vis);

        if !can_send {
            std::thread::sleep(Duration::from_millis(if use_h264 { 5 } else { 10 }));
            continue;
        }

        if use_h264 {
            let force_idr = !sent_first_frame
                || FORCE_KEYFRAME.swap(false, Ordering::SeqCst)
                || last_keyframe_at.elapsed() >= KEYFRAME_INTERVAL;
            let elapsed_ts = stream_start.elapsed();
            let pts_hns = (elapsed_ts.as_nanos() / 100) as i64;
            let dur_hns = (TARGET_VIDEO_INTERVAL.as_nanos() / 100) as i64;
            let ts_ms = elapsed_ts.as_millis() as u32;

            let mut encoded: Option<(u32, u32, bool)> = None;
            let mut try_gdi = false;

            if let Some(ref mut cap) = dxgi {
                match cap.capture_nv12(
                    max_width,
                    &mut gpu_conv,
                    &mut h264,
                    &allowed_profiles,
                    bitrate_bps,
                    &mut cpu_nv12,
                    pts_hns,
                    dur_hns,
                    force_idr,
                    &mut annexb_buf,
                ) {
                    DxgiH264Outcome::Encoded {
                        width,
                        height,
                        is_keyframe,
                    } => {
                        encoded = Some((width, height, is_keyframe));
                    }
                    DxgiH264Outcome::NoChange => {
                        if !sent_first_frame {
                            try_gdi = true;
                        }
                    }
                    DxgiH264Outcome::AccessLost | DxgiH264Outcome::Failed => {
                        dxgi = None;
                        gpu_conv = None;
                        next_dxgi_retry = Instant::now() + Duration::from_secs(2);
                        try_gdi = true;
                    }
                    DxgiH264Outcome::NoEncoder => {
                        use_h264 = false;
                        flow_mutex().lock().unwrap().max_width = 1920;
                        link::send_high_json(&json!({
                            "type": "screen-answer",
                            "ok": true,
                            "codec": "jpeg",
                        }));
                        try_gdi = true;
                    }
                }
            } else {
                try_gdi = true;
            }

            if use_h264 && try_gdi {
                if let Some((gw, gh)) = capture_gdi_bgra(&mon, &mut gdi_bgra) {
                    let h = fast_sample_hash(&gdi_bgra);
                    if !sent_first_frame || h != last_gdi_hash || force_idr {
                        last_gdi_hash = h;
                        let (dw, dh) = video::even_scaled_dims(gw, gh, max_width);
                        let need_recreate = h264.as_ref().map_or(true, |e| e.dimensions() != (dw, dh));
                        if need_recreate {
                            h264 = video::H264Encoder::new(
                                dw,
                                dh,
                                bitrate_bps,
                                None,
                                &allowed_profiles,
                            );
                        }
                        if let Some(ref mut enc) = h264 {
                            enc.set_bitrate(bitrate_bps);
                            video::bgra_to_nv12_cpu(
                                &gdi_bgra,
                                gw,
                                gh,
                                (gw as usize) * 4,
                                dw,
                                dh,
                                &mut cpu_nv12,
                            );
                            if let Ok(Some(is_key)) = enc.encode_cpu_nv12(
                                &cpu_nv12,
                                pts_hns,
                                dur_hns,
                                force_idr || need_recreate,
                                &mut annexb_buf,
                            ) {
                                encoded = Some((dw, dh, is_key));
                            }
                        } else {
                            use_h264 = false;
                            flow_mutex().lock().unwrap().max_width = 1920;
                            link::send_high_json(&json!({
                                "type": "screen-answer",
                                "ok": true,
                                "codec": "jpeg",
                            }));
                        }
                    }
                }
            }

            if let Some((dw, dh, is_key)) = encoded {
                let seq = FRAME_SEQ.fetch_add(1, Ordering::Relaxed) as u32;
                let payload_len = annexb_buf.len();
                if link::send_video_frame(seq, is_key, ts_ms, &annexb_buf) {
                    sent_first_frame = true;
                    if is_key {
                        last_keyframe_at = Instant::now();
                    }
                    {
                        let mut flow = flow_mutex().lock().unwrap();
                        flow.in_flight.push_back((seq as u64, Instant::now(), payload_len));
                        flow.in_flight_bytes += payload_len;
                    }
                    let link_rtt = LINK_RTT_MS.load(Ordering::Relaxed);
                    let eff_rtt = if link_rtt > 0 { link_rtt } else { rtt_ms };
                    if last_meta_dims != (dw, dh) || last_meta_at.elapsed() >= Duration::from_millis(500) {
                        last_meta_dims = (dw, dh);
                        last_meta_at = Instant::now();
                        link::send_high_json(&json!({
                            "type": "screen-meta",
                            "w": dw,
                            "h": dh,
                            "rtt": eff_rtt,
                        }));
                    }
                }
            }

            if sent_first_frame
                && last_cursor_sent != Some(cursor_quant)
                && last_cursor_at.elapsed() >= CURSOR_INTERVAL
            {
                last_cursor_sent = Some(cursor_quant);
                last_cursor_at = Instant::now();
                link::send_high_json(&json!({
                    "type": "screen-cursor",
                    "cx": cx,
                    "cy": cy,
                    "cursor": cursor_vis,
                }));
            }

            let elapsed = tick_start.elapsed();
            if elapsed < target_interval {
                std::thread::sleep(target_interval - elapsed);
            }
            continue;
        }

        // JPEG fallback path
        let mut captured_dims: Option<(u32, u32)> = None;
        let mut try_gdi = false;

        if let Some(ref mut cap) = dxgi {
            match cap.capture_rgb(max_width, &mut rgb_buf) {
                DxgiOutcome::Frame { width, height } => {
                    captured_dims = Some((width, height));
                }
                DxgiOutcome::NoChange => {
                    if !sent_first_frame {
                        try_gdi = true;
                    } else if last_cursor_sent != Some(cursor_quant)
                        && last_cursor_at.elapsed() >= Duration::from_millis(33)
                    {
                        last_cursor_sent = Some(cursor_quant);
                        last_cursor_at = Instant::now();
                        link::send_high_json(&json!({
                            "type": "screen-cursor",
                            "cx": cx,
                            "cy": cy,
                            "cursor": cursor_vis,
                        }));
                    }
                }
                DxgiOutcome::AccessLost | DxgiOutcome::Failed => {
                    dxgi = None;
                    next_dxgi_retry = Instant::now() + Duration::from_secs(2);
                    try_gdi = true;
                }
            }
        } else {
            try_gdi = true;
        }

        if try_gdi {
            if let Some((gw, gh)) = capture_gdi_bgra(&mon, &mut gdi_bgra) {
                let h = fast_sample_hash(&gdi_bgra);
                if sent_first_frame && h == last_gdi_hash {
                    if last_cursor_sent != Some(cursor_quant)
                        && last_cursor_at.elapsed() >= Duration::from_millis(33)
                    {
                        last_cursor_sent = Some(cursor_quant);
                        last_cursor_at = Instant::now();
                        link::send_high_json(&json!({
                            "type": "screen-cursor",
                            "cx": cx,
                            "cy": cy,
                            "cursor": cursor_vis,
                        }));
                    }
                } else {
                    last_gdi_hash = h;
                    let (dw, dh) = bgra_to_rgb_scaled(
                        &gdi_bgra,
                        gw,
                        gh,
                        (gw as usize) * 4,
                        max_width,
                        &mut rgb_buf,
                    );
                    captured_dims = Some((dw, dh));
                }
            }
        }

        if let Some((dw, dh)) = captured_dims {
            jpeg_buf.clear();
            let encoder = Encoder::new(&mut jpeg_buf, quality);
            if encoder
                .encode(&rgb_buf, dw as u16, dh as u16, ColorType::Rgb)
                .is_ok()
            {
                let seq = FRAME_SEQ.fetch_add(1, Ordering::Relaxed);
                let hdr = json!({
                    "type": "screen-frame",
                    "seq": seq,
                    "w": dw,
                    "h": dh,
                    "cx": cx,
                    "cy": cy,
                    "cursor": cursor_vis,
                    "rtt": rtt_ms,
                });
                let payload_len = jpeg_buf.len();
                if link::send_screen_frame(&hdr, &jpeg_buf) {
                    sent_first_frame = true;
                    last_cursor_sent = Some(cursor_quant);
                    last_cursor_at = Instant::now();
                    let mut flow = flow_mutex().lock().unwrap();
                    flow.in_flight.push_back((seq, Instant::now(), payload_len));
                    flow.in_flight_bytes += payload_len;
                }
            }
        }

        let elapsed = tick_start.elapsed();
        if elapsed < target_interval {
            std::thread::sleep(target_interval - elapsed);
        }
    }
}
} // mod win_screen_capture

#[cfg(windows)]
use win_screen_capture::capture_and_stream_loop;

#[cfg(target_os = "linux")]
mod linux_screen_capture {
    use super::*;
    use std::ffi::c_void;
    use std::os::unix::io::IntoRawFd;
    use std::sync::Arc;

    extern "C" {
        fn hawk_pw_start(
            pw_fd: libc::c_int,
            node_id: u32,
            cb: extern "C" fn(*const u8, u32, u32, u32, u32, libc::c_int, *mut c_void),
            userdata: *mut c_void,
        ) -> *mut c_void;
        fn hawk_pw_stop(handle: *mut c_void);
    }

    struct PwFrameSlot {
        data: Mutex<Option<(u32, u32, u32, bool, Vec<u8>)>>,
        cvar: Condvar,
        gen: AtomicU64,
    }

    extern "C" fn on_pw_frame(
        data: *const u8,
        size: u32,
        width: u32,
        height: u32,
        stride: u32,
        is_rgb_order: libc::c_int,
        userdata: *mut c_void,
    ) {
        if data.is_null() || size == 0 || width == 0 || height == 0 || userdata.is_null() {
            return;
        }
        let slot = unsafe { &*(userdata as *const PwFrameSlot) };
        let slice = unsafe { std::slice::from_raw_parts(data, size as usize) };
        let copy = slice.to_vec();
        {
            let mut g = slot.data.lock().unwrap();
            *g = Some((width, height, stride, is_rgb_order != 0, copy));
        }
        slot.gen.fetch_add(1, Ordering::Release);
        slot.cvar.notify_all();
    }

    fn rgba_to_bgrx_in_place(buf: &mut [u8]) {
        for px in buf.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
    }

    fn current_linux_cursor(mon: &monitors::MonitorInfo) -> (f64, f64, bool) {
        if let Some((x, y, _)) = crate::kvm::linux_input::x11_query_pointer() {
            if x >= mon.x && x < mon.x + mon.width && y >= mon.y && y < mon.y + mon.height {
                let nx = ((x - mon.x) as f64 / (mon.width.max(1) as f64)).clamp(0.0, 1.0);
                let ny = ((y - mon.y) as f64 / (mon.height.max(1) as f64)).clamp(0.0, 1.0);
                return (nx, ny, true);
            }
        }
        (0.5, 0.5, false)
    }

    pub(super) fn capture_and_stream_loop(
        run_id: u64,
        session_id: u64,
        initial_mons: Vec<monitors::MonitorInfo>,
        initial_mon_id: String,
        _wants_h264: bool,
        _allowed_profiles: Vec<video::H264Profile>,
    ) {
        let init_mon = resolve_monitor(&initial_mons, &initial_mon_id);
        {
            let mut flow = flow_mutex().lock().unwrap();
            flow.max_width = 1920;
        }
        link::send_high_json(&json!({
            "type": "screen-answer",
            "ok": true,
            "codec": "jpeg",
        }));
        link::send_high_json(&json!({
            "type": "screen-monitors",
            "list": initial_mons,
            "current": init_mon.id,
        }));

        if crate::linux::env::is_wayland_session() {
            run_wayland_screencast_loop(run_id, session_id, init_mon);
        } else {
            run_x11_screencast_loop(run_id, session_id);
        }
    }

    fn send_jpeg_from_bgra(
        bgra: &[u8],
        src_w: u32,
        src_h: u32,
        src_pitch: usize,
        mon: &monitors::MonitorInfo,
        max_width: u32,
        quality: u8,
        rtt_ms: u64,
        rgb_buf: &mut Vec<u8>,
        jpeg_buf: &mut Vec<u8>,
    ) -> bool {
        let (dw, dh) = super::bgra_to_rgb_scaled(bgra, src_w, src_h, src_pitch, max_width, rgb_buf);
        jpeg_buf.clear();
        let encoder = Encoder::new(&mut *jpeg_buf, quality);
        if encoder.encode(rgb_buf, dw as u16, dh as u16, ColorType::Rgb).is_err() {
            return false;
        }
        let (cx, cy, cursor_vis) = current_linux_cursor(mon);
        let seq = FRAME_SEQ.fetch_add(1, Ordering::Relaxed);
        let hdr = json!({
            "type": "screen-frame",
            "seq": seq,
            "w": dw,
            "h": dh,
            "cx": cx,
            "cy": cy,
            "cursor": cursor_vis,
            "rtt": rtt_ms,
        });
        let payload_len = jpeg_buf.len();
        if link::send_screen_frame(&hdr, jpeg_buf) {
            let mut flow = flow_mutex().lock().unwrap();
            flow.in_flight.push_back((seq, Instant::now(), payload_len));
            flow.in_flight_bytes += payload_len;
            true
        } else {
            false
        }
    }

    fn run_x11_screencast_loop(run_id: u64, session_id: u64) {
        let mut bgra_buf = Vec::new();
        let mut rgb_buf = Vec::new();
        let mut jpeg_buf = Vec::new();
        let mut last_hash: u64 = 0;
        let mut sent_first = false;
        let mut last_cursor_sent: Option<(i32, i32, bool)> = None;
        let mut last_cursor_at = Instant::now() - Duration::from_secs(1);

        while let Some(mon_id) = current_viewed_monitor_id(run_id, session_id) {
            let tick_start = Instant::now();
            let (can_send, quality, max_width, rtt_ms) = {
                let mut flow = flow_mutex().lock().unwrap();
                while let Some(&(_, ts, bytes)) = flow.in_flight.front() {
                    if ts.elapsed().as_millis() > IN_FLIGHT_STALE_MS {
                        flow.in_flight.pop_front();
                        flow.in_flight_bytes = flow.in_flight_bytes.saturating_sub(bytes);
                    } else {
                        break;
                    }
                }
                (
                    flow.in_flight.len() < MAX_JPEG_IN_FLIGHT,
                    flow.quality,
                    flow.max_width,
                    flow.last_ack_rtt_ms,
                )
            };

            if !can_send {
                std::thread::sleep(Duration::from_millis(10));
                continue;
            }

            let mons = monitors::list_monitors();
            let mon = resolve_monitor(&mons, &mon_id);
            let (cx, cy, cursor_vis) = current_linux_cursor(&mon);
            let cursor_quant = ((cx * 1000.0).round() as i32, (cy * 1000.0).round() as i32, cursor_vis);

            if crate::linux::capture::capture_x11_rect_bgrx(
                mon.x as i16,
                mon.y as i16,
                mon.width.max(1) as u16,
                mon.height.max(1) as u16,
                &mut bgra_buf,
            ) {
                let h = super::fast_sample_hash(&bgra_buf);
                if sent_first && h == last_hash {
                    if last_cursor_sent != Some(cursor_quant)
                        && last_cursor_at.elapsed() >= Duration::from_millis(33)
                    {
                        last_cursor_sent = Some(cursor_quant);
                        last_cursor_at = Instant::now();
                        link::send_high_json(&json!({
                            "type": "screen-cursor",
                            "cx": cx,
                            "cy": cy,
                            "cursor": cursor_vis,
                        }));
                    }
                } else {
                    let mw = mon.width.max(1) as u32;
                    let mh = mon.height.max(1) as u32;
                    if send_jpeg_from_bgra(
                        &bgra_buf,
                        mw,
                        mh,
                        (mw as usize) * 4,
                        &mon,
                        max_width,
                        quality,
                        rtt_ms,
                        &mut rgb_buf,
                        &mut jpeg_buf,
                    ) {
                        last_hash = h;
                        sent_first = true;
                        last_cursor_sent = Some(cursor_quant);
                        last_cursor_at = Instant::now();
                    }
                }
            }

            let elapsed = tick_start.elapsed();
            if elapsed < TARGET_JPEG_INTERVAL {
                std::thread::sleep(TARGET_JPEG_INTERVAL - elapsed);
            }
        }
    }

    fn run_wayland_screencast_loop(run_id: u64, session_id: u64, init_mon: monitors::MonitorInfo) {
        use ashpd::desktop::screencast::{CursorMode, Screencast, SourceType};
        use ashpd::desktop::PersistMode;
        use ashpd::WindowIdentifier;

        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<Result<(libc::c_int, u32), String>>(1);
        let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();

        // Keep the ScreenCast D-Bus session alive on this helper thread until streaming ends,
        // then close it cleanly instead of leaking the portal handle.
        let portal_thread = std::thread::Builder::new()
            .name("hawk-pw-portal".into())
            .spawn(move || {
                let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else {
                    let _ = ready_tx.send(Err("tokio runtime failed".to_string()));
                    return;
                };
                rt.block_on(async move {
                    let init: Result<(_, libc::c_int, u32), String> = async {
                        let proxy = Screencast::new().await.map_err(|e| format!("ScreenCast portal: {e}"))?;
                        let session = proxy.create_session().await.map_err(|e| format!("create_session: {e}"))?;
                        let restore = store::wayland_screencast_token();
                        proxy
                            .select_sources(
                                &session,
                                CursorMode::Embedded,
                                SourceType::Monitor.into(),
                                false,
                                restore.as_deref(),
                                PersistMode::ExplicitlyRevoked,
                            )
                            .await
                            .map_err(|e| format!("select_sources: {e}"))?;
                        let resp = proxy
                            .start(&session, &WindowIdentifier::default())
                            .await
                            .map_err(|e| format!("start: {e}"))?
                            .response()
                            .map_err(|e| format!("start response: {e}"))?;
                        if let Some(tok) = resp.restore_token() {
                            store::set_wayland_screencast_token(Some(tok));
                        }
                        let node_id = resp
                            .streams()
                            .first()
                            .map(|s| s.pipe_wire_node_id())
                            .ok_or_else(|| "Nenhum stream PipeWire retornado pelo portal ScreenCast.".to_string())?;
                        let fd = proxy
                            .open_pipe_wire_remote(&session)
                            .await
                            .map_err(|e| format!("open_pipe_wire_remote: {e}"))?;
                        Ok((session, fd.into_raw_fd(), node_id))
                    }
                    .await;

                    match init {
                        Ok((session, pw_fd, node_id)) => {
                            let _ = ready_tx.send(Ok((pw_fd, node_id)));
                            let _ = stop_rx.await;
                            let _ = session.close().await;
                        }
                        Err(e) => {
                            let _ = ready_tx.send(Err(e));
                        }
                    }
                });
            });

        let portal_res = match portal_thread {
            Ok(handle) => match ready_rx.recv() {
                Ok(res) => Ok((res, handle)),
                Err(_) => Err("portal thread exited early".to_string()),
            },
            Err(e) => Err(format!("spawn portal thread: {e}")),
        };

        let ((pw_fd, node_id), portal_handle) = match portal_res {
            Ok((Ok(pair), handle)) => (pair, Some(handle)),
            Ok((Err(e), handle)) => {
                let _ = handle.join();
                crate::kvm::diag_log(&format!("wayland screencast fallback: {e}"));
                run_x11_screencast_loop(run_id, session_id);
                return;
            }
            Err(e) => {
                crate::kvm::diag_log(&format!("wayland screencast fallback: {e}"));
                run_x11_screencast_loop(run_id, session_id);
                return;
            }
        };

        let slot = Arc::new(PwFrameSlot {
            data: Mutex::new(None),
            cvar: Condvar::new(),
            gen: AtomicU64::new(0),
        });
        let raw_ptr = Arc::into_raw(slot.clone()) as *mut c_void;
        let pw_handle = unsafe { hawk_pw_start(pw_fd, node_id, on_pw_frame, raw_ptr) };
        if pw_handle.is_null() {
            unsafe { drop(Arc::from_raw(raw_ptr as *const PwFrameSlot)); }
            crate::kvm::diag_log("hawk_pw_start failed");
            return;
        }

        let mut last_gen = 0u64;
        let mut rgb_buf = Vec::new();
        let mut jpeg_buf = Vec::new();
        while current_viewed_monitor_id(run_id, session_id).is_some() {
            let (quality, max_width, rtt_ms, can_send) = {
                let mut flow = flow_mutex().lock().unwrap();
                while let Some(&(_, ts, bytes)) = flow.in_flight.front() {
                    if ts.elapsed().as_millis() > IN_FLIGHT_STALE_MS {
                        flow.in_flight.pop_front();
                        flow.in_flight_bytes = flow.in_flight_bytes.saturating_sub(bytes);
                    } else {
                        break;
                    }
                }
                (
                    flow.quality,
                    flow.max_width,
                    flow.last_ack_rtt_ms,
                    flow.in_flight.len() < MAX_JPEG_IN_FLIGHT,
                )
            };

            let cur_gen = slot.gen.load(Ordering::Acquire);
            if cur_gen == last_gen || !can_send {
                let g = slot.data.lock().unwrap();
                let _ = slot.cvar.wait_timeout(g, Duration::from_millis(25));
                continue;
            }

            let frame_opt = {
                let mut g = slot.data.lock().unwrap();
                last_gen = slot.gen.load(Ordering::Acquire);
                g.take()
            };
            if let Some((w, h, stride, is_rgb, mut bytes)) = frame_opt {
                if is_rgb {
                    rgba_to_bgrx_in_place(&mut bytes);
                }
                let need = (stride as usize).saturating_mul(h as usize);
                if bytes.len() >= need {
                    send_jpeg_from_bgra(
                        &bytes,
                        w,
                        h,
                        stride as usize,
                        &init_mon,
                        max_width,
                        quality,
                        rtt_ms,
                        &mut rgb_buf,
                        &mut jpeg_buf,
                    );
                }
            }
            std::thread::sleep(Duration::from_millis(16));
        }

        unsafe {
            hawk_pw_stop(pw_handle);
            drop(Arc::from_raw(raw_ptr as *const PwFrameSlot));
        }
        let _ = stop_tx.send(());
        if let Some(h) = portal_handle {
            let _ = h.join();
        }
    }
}

#[cfg(target_os = "linux")]
use linux_screen_capture::capture_and_stream_loop;

fn bgra_to_rgb_scaled(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    src_pitch: usize,
    max_width: u32,
    rgb_out: &mut Vec<u8>,
) -> (u32, u32) {
    let dst_w = src_w.min(max_width).max(1);
    let dst_h = ((src_h as u64 * dst_w as u64) / (src_w.max(1) as u64)).max(1) as u32;
    let out_len = (dst_w as usize) * (dst_h as usize) * 3;
    rgb_out.resize(out_len, 0);

    if dst_w == src_w && dst_h == src_h {
        let row_bytes = (src_w as usize) * 4;
        for y in 0..(src_h as usize) {
            let s_row = &src[y * src_pitch..y * src_pitch + row_bytes];
            let d_row = &mut rgb_out[y * (dst_w as usize) * 3..(y + 1) * (dst_w as usize) * 3];
            for (bgra, rgb) in s_row.chunks_exact(4).zip(d_row.chunks_exact_mut(3)) {
                rgb[0] = bgra[2];
                rgb[1] = bgra[1];
                rgb[2] = bgra[0];
            }
        }
        return (dst_w, dst_h);
    }

    // Fast bilinear downscale in 8-bit fixed-point weights
    let mut x_lut: Vec<(usize, usize, u32)> = Vec::with_capacity(dst_w as usize);
    for dx in 0..dst_w {
        let fx = ((dx as u64) * ((src_w - 1) as u64) * 256) / ((dst_w - 1).max(1) as u64);
        let x0 = (fx >> 8) as usize;
        let x1 = (x0 + 1).min((src_w - 1) as usize);
        let wx = (fx & 0xFF) as u32;
        x_lut.push((x0 * 4, x1 * 4, wx));
    }

    for dy in 0..dst_h {
        let fy = ((dy as u64) * ((src_h - 1) as u64) * 256) / ((dst_h - 1).max(1) as u64);
        let y0 = (fy >> 8) as usize;
        let y1 = (y0 + 1).min((src_h - 1) as usize);
        let wy = (fy & 0xFF) as u32;
        let inv_wy = 256 - wy;

        let row0 = &src[y0 * src_pitch..];
        let row1 = &src[y1 * src_pitch..];
        let d_row = &mut rgb_out[(dy as usize) * (dst_w as usize) * 3..];

        for (dx, &(x0_off, x1_off, wx)) in x_lut.iter().enumerate() {
            let inv_wx = 256 - wx;
            let w00 = inv_wx * inv_wy;
            let w10 = wx * inv_wy;
            let w01 = inv_wx * wy;
            let w11 = wx * wy;

            let r = (row0[x0_off + 2] as u32 * w00
                + row0[x1_off + 2] as u32 * w10
                + row1[x0_off + 2] as u32 * w01
                + row1[x1_off + 2] as u32 * w11)
                >> 16;
            let g = (row0[x0_off + 1] as u32 * w00
                + row0[x1_off + 1] as u32 * w10
                + row1[x0_off + 1] as u32 * w01
                + row1[x1_off + 1] as u32 * w11)
                >> 16;
            let b = (row0[x0_off] as u32 * w00
                + row0[x1_off] as u32 * w10
                + row1[x0_off] as u32 * w01
                + row1[x1_off] as u32 * w11)
                >> 16;

            let out_i = dx * 3;
            d_row[out_i] = r as u8;
            d_row[out_i + 1] = g as u8;
            d_row[out_i + 2] = b as u8;
        }
    }

    (dst_w, dst_h)
}

fn fast_sample_hash(buf: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let step = (buf.len() / 512).max(16);
    let mut i = 0usize;
    while i + 4 <= buf.len() {
        let v = u32::from_le_bytes([buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]) as u64;
        h ^= v;
        h = h.wrapping_mul(0x100_0000_01b3);
        i += step;
    }
    h
}


/// Converts a browser `KeyboardEvent.code` string into a Windows PS/2 Set 1 `(scancode, extended)` pair.
fn code_to_scancode(code: &str) -> Option<(u16, bool)> {
    crate::kvm::keycodes::browser_code_to_scancode(code)
}
