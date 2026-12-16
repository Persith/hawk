//! Reply window: send the next task to a finished Claude Code session (and read Antigravity's last answer).
//! Each finished turn runs hawk-wake.ps1 (asyncRewake Stop hook), which waits on POST /wait (claude.rs hands
//! that request here). Answering with text wakes the session with it; 204 lets the script end quietly.

use crate::core::{self, emit};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};
use tiny_http::{Header, Request, Response};

/// how long after a finished turn a reply can still be sent (longer while the reply window is open)
fn reply_wait_ms() -> u64 {
    std::env::var("HAWK_REPLY_WAIT_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(5 * 60 * 1000)
}

struct Wait { req: Request, gen: u64 }
#[derive(Default)]
struct State {
    waits: HashMap<String, Wait>,
    gen: u64,
    last_turns: HashMap<String, Value>, // session -> { project, cwd, prompt, message, source? }
    prompts: HashMap<String, String>,
    window_session: Option<String>,
}
static STATE: OnceLock<Mutex<State>> = OnceLock::new();
fn st() -> std::sync::MutexGuard<'static, State> { STATE.get_or_init(|| Mutex::new(State::default())).lock().unwrap() }

fn send_state(sid: &str) {
    let (ready, shown) = { let s = st(); (s.waits.contains_key(sid), s.window_session.as_deref() == Some(sid)) };
    emit("reply-ready", json!({ "session_id": sid, "ready": ready }));
    if shown { emit("reply-state", json!({ "ready": ready })); }
}

pub fn end_wait(sid: &str, text: Option<&str>) -> bool {
    let Some(w) = st().waits.remove(sid) else { return false };
    let _ = match text {
        Some(t) => w.req.respond(Response::from_string(t).with_header(Header::from_bytes("Content-Type", "text/plain; charset=utf-8").unwrap())),
        None => w.req.respond(Response::empty(204)),
    };
    send_state(sid);
    true
}

fn arm_timer(sid: String, gen: u64, ms: u64) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(ms));
        let (current, typing) = {
            let s = st();
            (s.waits.get(&sid).map_or(false, |w| w.gen == gen), s.window_session.as_deref() == Some(sid.as_str()) && core::app().get_webview_window("reply").is_some())
        };
        if !current { return; }
        // still typing in the reply window for this session: give it another minute
        if typing { arm_timer(sid, gen, 60_000); return; }
        end_wait(&sid, None);
    });
}

/// POST /wait from the wake script: held until you reply, it times out, or the session moves on
pub fn hold_wait(sid: &str, req: Request) {
    end_wait(sid, None); // an older wait for the same session
    let gen = { let mut s = st(); s.gen += 1; let g = s.gen; s.waits.insert(sid.to_string(), Wait { req, gen: g }); g };
    arm_timer(sid.to_string(), gen, reply_wait_ms());
    send_state(sid);
}

/// every other hook event: the prompt / last answer per session, and waits no longer needed
pub fn note_event(evt: &mut Value) {
    let sid = evt.get("session_id").and_then(Value::as_str).unwrap_or("").to_string();
    let name = evt.get("hook_event_name").and_then(Value::as_str).unwrap_or("").to_string();
    // you went on in the terminal (or closed it): the background wait for this session is no longer needed
    if !sid.is_empty() && (name == "UserPromptSubmit" || name == "SessionEnd") { end_wait(&sid, None); }
    if !sid.is_empty() && name == "SessionEnd" { st().last_turns.remove(&sid); }
    if name == "Stop" {
        let has = evt.get("last_assistant_message").and_then(Value::as_str).map_or(false, |s| !s.is_empty());
        if !has {
            let path = evt.get("transcript_path").and_then(Value::as_str).unwrap_or("").to_string();
            evt["last_assistant_message"] = crate::claude::last_assistant_text(&path).map(Value::String).unwrap_or(Value::Null);
        }
        let cwd = evt.get("cwd").and_then(Value::as_str).unwrap_or("").to_string();
        let project = cwd.split(['\\', '/']).filter(|s| !s.is_empty()).last().unwrap_or("Claude").to_string();
        if !sid.is_empty() {
            let mut s = st();
            let prompt = s.prompts.get(&sid).cloned().unwrap_or_default();
            let message = evt.get("last_assistant_message").and_then(Value::as_str).unwrap_or("").to_string();
            let mut turn = json!({ "project": project, "cwd": cwd, "prompt": prompt, "message": message });
            if evt.get("source").and_then(Value::as_str) == Some("codex") { turn["source"] = "codex".into(); }
            s.last_turns.insert(sid.clone(), turn);
        }
    }
    if !sid.is_empty() && name == "UserPromptSubmit" {
        let p = evt.get("prompt").and_then(Value::as_str).unwrap_or("").to_string();
        st().prompts.insert(sid, p);
    }
}

pub fn open(sid: &str) {
    if !st().last_turns.contains_key(sid) { return; }
    st().window_session = Some(sid.to_string());
    let app = core::app();
    if let Some(w) = app.get_webview_window("reply") {
        let _ = w.show();
        crate::window::take_focus(&w);
        emit("reply-load", ()); // already loaded: re-read the data for this session
        return;
    }
    let built = WebviewWindowBuilder::new(app, "reply", WebviewUrl::App("reply/reply.html".into()))
        .title("Hawk · Responder")
        .inner_size(560.0, 480.0)
        .min_inner_size(380.0, 300.0)
        .center()
        .decorations(false)
        .shadow(false) // see wa_window.rs: no white frame left, right and below
        .always_on_top(true)
        .build();
    match built {
        Ok(w) => { crate::window::strip_frame(&w, true); crate::window::take_focus(&w); }
        Err(e) => core::log_launch(&format!("reply window: {e}")),
    }
}

pub fn get() -> Value {
    let s = st();
    let Some(sid) = s.window_session.clone() else { return Value::Null };
    match s.last_turns.get(&sid) {
        Some(t) => {
            let mut t = t.clone();
            // Codex: a reply is always possible (codex exec resume), no wait to hold
            let codex = t.get("source").and_then(Value::as_str) == Some("codex");
            t["ready"] = (codex || s.waits.contains_key(&sid)).into();
            t
        }
        None => Value::Null,
    }
}

pub fn send_text(text: &str) -> bool {
    let msg = text.trim();
    let Some(sid) = st().window_session.clone() else { return false };
    if msg.is_empty() { return false; }
    let codex_cwd = st().last_turns.get(&sid)
        .filter(|t| t.get("source").and_then(Value::as_str) == Some("codex"))
        .map(|t| t.get("cwd").and_then(Value::as_str).unwrap_or("").to_string());
    if let Some(cwd) = codex_cwd {
        if !crate::codex::resume(&sid, &cwd, msg) { return false; }
        emit("chatgpt", json!({ "session_id": sid, "cwd": cwd, "hook_event_name": "UserPromptSubmit", "prompt": msg, "source": "codex" }));
        return true;
    }
    if !end_wait(&sid, Some(msg)) { return false; }
    // the notch shows the new job right away (the woken session sends no UserPromptSubmit of its own)
    let cwd = st().last_turns.get(&sid).and_then(|t| t.get("cwd").cloned()).unwrap_or(Value::Null);
    emit("claude-event", json!({ "session_id": sid, "cwd": cwd, "hook_event_name": "UserPromptSubmit", "prompt": msg }));
    true
}

pub fn close() { if let Some(w) = core::app().get_webview_window("reply") { let _ = w.close(); } }

/// Antigravity: no hook to wake, so the window only shows the answer (never "ready")
pub fn open_view(t: &Value) {
    let Some(message) = t.get("message").and_then(Value::as_str) else { return };
    let id = t.get("id").map(|v| v.as_str().map(String::from).unwrap_or_else(|| v.to_string())).unwrap_or_default();
    let sid = if id.starts_with("ag:") { id } else { format!("ag:{id}") }; // never a Claude session id
    let s = |k: &str, d: &str| t.get(k).and_then(Value::as_str).unwrap_or(d).to_string();
    st().last_turns.insert(sid.clone(), json!({ "project": s("project", "Antigravity"), "prompt": s("prompt", ""), "message": message, "source": "antigravity" }));
    open(&sid);
}

pub fn resend_waits() {
    let sids: Vec<String> = st().waits.keys().cloned().collect();
    for sid in sids { emit("reply-ready", json!({ "session_id": sid, "ready": true })); }
}
pub fn release_waits() {
    let sids: Vec<String> = st().waits.keys().cloned().collect();
    for sid in sids { end_wait(&sid, None); }
}
