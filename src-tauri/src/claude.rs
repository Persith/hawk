//! Claude Code: Hawk's hooks in ~/.claude/settings.json, the hook receiver (HTTP on 127.0.0.1:PORT), its
//! token, and permission requests / questions answered from the panel. Finished turns: reply.rs.
//!
//!  every event        http  POST /event      state for the notch (Claude Code -> Hawk, 2 s timeout)
//!  PermissionRequest  http  POST /event      held open until you click Permitir / Negar / Terminal
//!  AskUserQuestion    http  POST /question   PreToolUse held open until you pick an alternative
//!  Stop               command hawk-wake.ps1  asyncRewake: waits for a reply typed in Hawk's reply window
//! Every http hook carries an X-Hawk-Token header; Hawk ignores anything without it.

use crate::core::{self, emit};
use crate::reply;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tiny_http::{Header, Request, Response, Server};

const APPROVAL_WAIT_MS: u64 = 25_000;
const QUESTION_WAIT_MS: u64 = 45_000;
const EVENTS: &[&str] = &["UserPromptSubmit", "PreToolUse", "PostToolUse", "PermissionRequest", "Notification", "Stop", "SessionEnd"];
const MATCHER_EVENTS: &[&str] = &["PreToolUse", "PostToolUse", "PermissionRequest"];
const QUESTION_TIMEOUT: u64 = 60;
const WAKE_TIMEOUT: u64 = 3600; // a reply can be sent up to 1 h after Claude finished
pub const HEADER: &str = "X-Hawk-Token";

static TOKEN: OnceLock<String> = OnceLock::new();
pub fn token() -> &'static str { TOKEN.get().map(String::as_str).unwrap_or("") }

// ---------- token + the Stop wake script ----------

pub fn load_token() {
    let file = core::user_file("token");
    let mut t = std::fs::read_to_string(&file).unwrap_or_default().trim().to_string();
    if t.len() != 32 || !t.chars().all(|c| c.is_ascii_hexdigit()) {
        let mut b = [0u8; 16];
        let _ = getrandom::getrandom(&mut b);
        t = b.iter().map(|x| format!("{x:02x}")).collect();
        let _ = std::fs::write(&file, &t);
    }
    #[cfg(windows)]
    {
        // the wake script, rewritten so it always has the current port and token (UTF-8 with BOM for PowerShell)
        let script = include_str!("hawk-wake.ps1.tmpl").replace("{{PORT}}", &core::port().to_string()).replace("{{TOKEN}}", &t);
        let _ = std::fs::write(core::user_file("hawk-wake.ps1"), format!("\u{feff}{script}"));
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::PermissionsExt;
        let script = include_str!("hawk-wake.sh.tmpl").replace("{{PORT}}", &core::port().to_string()).replace("{{TOKEN}}", &t);
        let p = core::user_file("hawk-wake.sh");
        let _ = std::fs::write(&p, script);
        let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755));
    }
    let _ = TOKEN.set(t);
}

// ---------- the hooks in Claude Code's settings.json ----------

fn settings_path() -> PathBuf {
    std::env::var("CLAUDE_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(|_| core::home().join(".claude")).join("settings.json")
}
fn wake_script() -> Option<String> {
    let name = if cfg!(target_os = "linux") { "hawk-wake.sh" } else { "hawk-wake.ps1" };
    core::flag("replies").then(|| core::user_file(name).to_string_lossy().to_string())
}
fn is_hawk(h: &Value) -> bool {
    let cmd = h.get("command").and_then(Value::as_str).unwrap_or("");
    if ["hawk-hook.js", "hawk-wake.ps1", "hawk-wake.sh"].iter().any(|n| cmd.contains(n)) { return true; }
    let url = h.get("url").and_then(Value::as_str).unwrap_or("");
    let Some(rest) = url.strip_prefix("http://127.0.0.1:") else { return false };
    let Some((port, path)) = rest.split_once('/') else { return false };
    !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) && (path == "event" || path == "question")
}

/// Hawk's hook groups per event (same objects, same key order as the first Hawk, so "status" compares alike)
fn desired() -> Map<String, Value> {
    let base = format!("http://127.0.0.1:{}", core::port());
    let http = |url: String, timeout: u64| json!({ "type": "http", "url": url, "timeout": timeout, "headers": { HEADER: token() } });
    let mut out = Map::new();
    for evt in EVENTS {
        let timeout = if *evt == "PermissionRequest" { 40 } else { 2 };
        let mut group = json!({ "hooks": [http(format!("{base}/event"), timeout)] });
        if MATCHER_EVENTS.contains(evt) { group.as_object_mut().unwrap().insert("matcher".into(), "*".into()); }
        out.insert(evt.to_string(), json!([group]));
    }
    out["PreToolUse"].as_array_mut().unwrap()
        .push(json!({ "matcher": "AskUserQuestion", "hooks": [http(format!("{base}/question"), QUESTION_TIMEOUT)] }));
    if let Some(script) = wake_script() {
        #[cfg(windows)]
        let (command, shell) = (
            format!("powershell.exe -NoProfile -ExecutionPolicy Bypass -File \"{script}\"; exit $LASTEXITCODE"),
            "powershell",
        );
        #[cfg(target_os = "linux")]
        let (command, shell) = (format!("bash \"{script}\""), "bash");
        out["Stop"].as_array_mut().unwrap().push(json!({ "hooks": [{ "type": "command", "command": command,
            "shell": shell, "asyncRewake": true, "timeout": WAKE_TIMEOUT }] }));
    }
    out
}

fn filter_groups(groups: Option<&Value>, keep_hawk: bool) -> Vec<Value> {
    groups.and_then(Value::as_array).cloned().unwrap_or_default().into_iter().filter_map(|mut g| {
        let hooks: Vec<Value> = g.get("hooks").and_then(Value::as_array).cloned().unwrap_or_default()
            .into_iter().filter(|h| is_hawk(h) == keep_hawk).collect();
        if hooks.is_empty() { return None; }
        g.as_object_mut()?.insert("hooks".into(), Value::Array(hooks));
        Some(g)
    }).collect()
}

fn read_settings() -> Result<(Option<String>, Map<String, Value>), String> {
    let p = settings_path();
    if !p.exists() { return Ok((None, Map::new())); }
    let raw = std::fs::read_to_string(&p).map_err(|e| e.to_string())?;
    if raw.trim().is_empty() { return Ok((Some(raw), Map::new())); }
    // invalid JSON: never overwrite it
    match serde_json::from_str::<Value>(&raw) {
        Ok(Value::Object(m)) => Ok((Some(raw), m)),
        _ => Err("o settings.json do Claude Code não é um JSON válido".into()),
    }
}

fn apply(on: bool) -> Result<(), String> {
    let (raw, mut s) = read_settings()?;
    let mut hooks = s.get("hooks").and_then(Value::as_object).cloned().unwrap_or_default();
    let ours = if on { desired() } else { Map::new() };
    for evt in EVENTS {
        let mut groups = filter_groups(hooks.get(*evt), false);
        if let Some(Value::Array(o)) = ours.get(*evt) { groups.extend(o.iter().cloned()); }
        if groups.is_empty() { hooks.remove(*evt); } else { hooks.insert(evt.to_string(), Value::Array(groups)); }
    }
    if hooks.is_empty() { s.remove("hooks"); } else { s.insert("hooks".into(), Value::Object(hooks)); }
    let p = settings_path();
    if let Some(dir) = p.parent() { let _ = std::fs::create_dir_all(dir); }
    let backup = p.with_extension("json.hawk-backup");
    if let Some(r) = raw { if !backup.exists() { let _ = std::fs::write(&backup, r); } } // keep the first original only
    let tmp = p.with_extension("json.hawk-tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(&Value::Object(s)).unwrap()).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &p).map_err(|e| e.to_string()) // atomic: never a half-written settings.json
}

/// 'off' | 'outdated' (written by an older Hawk, other port or token) | 'on'
fn status() -> &'static str {
    let Ok((_, s)) = read_settings() else { return "off" };
    let hooks = s.get("hooks").cloned().unwrap_or(json!({}));
    if !EVENTS.iter().any(|e| !filter_groups(hooks.get(*e), true).is_empty()) { return "off"; }
    let want = desired();
    let same = EVENTS.iter().all(|e| {
        Value::Array(filter_groups(hooks.get(*e), true)).to_string() == want.get(*e).cloned().unwrap_or(json!([])).to_string()
    });
    if same { "on" } else { "outdated" }
}

pub fn is_connected() -> bool { status() != "off" }
pub fn set_connected(on: bool) {
    if let Err(e) = apply(on) {
        core::log_launch(&format!("claude hooks: {e}"));
        emit("hawk-error", format!("Não consegui alterar {}: {e}", settings_path().display()));
    }
}
/// "Responder pelo Hawk" switched: add or take out the Stop wake hook (only when connected at all)
pub fn apply_replies(on: bool) {
    if is_connected() { let _ = apply(true); }
    if !on { reply::release_waits(); }
}
/// hooks written by an older Hawk are rewritten on startup
pub fn migrate_hooks() { if status() == "outdated" { let _ = apply(true); } }

// ---------- permission requests and questions held for a click ----------

struct Pending { req: Request, evt: Value, kind: &'static str, channel: &'static str }
static APPROVALS: OnceLock<Mutex<HashMap<u64, Pending>>> = OnceLock::new();
static SEQ: AtomicU64 = AtomicU64::new(0);
fn approvals() -> &'static Mutex<HashMap<u64, Pending>> { APPROVALS.get_or_init(|| Mutex::new(HashMap::new())) }

fn json_response(body: &Value) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_string(body.to_string()).with_header(Header::from_bytes("Content-Type", "application/json").unwrap())
}

/// Permission: decision "allow" | "deny". Question: { "question text": "chosen label" }. None: the terminal asks.
pub fn answer(id: u64, decision: Option<Value>) {
    let Some(p) = approvals().lock().unwrap().remove(&id) else { return };
    let out = match (p.kind, &decision) {
        ("permission", Some(Value::String(d))) if d == "allow" || d == "deny" => {
            let mut dec = json!({ "behavior": d });
            if d == "deny" { dec["message"] = "Negado pelo usuário no Hawk.".into(); }
            Some(json!({ "hookSpecificOutput": { "hookEventName": "PermissionRequest", "decision": dec } }))
        }
        ("question", Some(Value::Object(answers))) => {
            let mut input = p.evt.get("tool_input").cloned().unwrap_or(json!({}));
            if let Some(o) = input.as_object_mut() { o.insert("answers".into(), Value::Object(answers.clone())); }
            Some(json!({ "hookSpecificOutput": { "hookEventName": "PreToolUse", "permissionDecision": "allow", "updatedInput": input } }))
        }
        _ => None,
    };
    let _ = match &out { Some(v) => p.req.respond(json_response(v)), None => p.req.respond(Response::empty(204)) };
    emit("permission-closed", json!({ "id": id, "decision": if out.is_some() { json!("answered") } else { Value::Null } }));
}

fn hold_for_click(req: Request, mut evt: Value, kind: &'static str, channel: &'static str) {
    let id = SEQ.fetch_add(1, Ordering::SeqCst) + 1;
    evt[if kind == "question" { "hawk_question_id" } else { "hawk_request_id" }] = id.into();
    approvals().lock().unwrap().insert(id, Pending { req, evt: evt.clone(), kind, channel });
    let wait = if kind == "question" { QUESTION_WAIT_MS } else { APPROVAL_WAIT_MS };
    std::thread::spawn(move || { std::thread::sleep(Duration::from_millis(wait)); answer(id, None); });
    emit(channel, evt);
}

/// the panel was (re)loaded: show what still waits for a click or a reply
pub fn resend_pending() {
    for p in approvals().lock().unwrap().values() { emit(p.channel, p.evt.clone()); }
    reply::resend_waits();
}
/// "Aprovar pelo Hawk" off / quitting: pending requests fall back to the terminal
pub fn release_approvals() {
    let ids: Vec<u64> = approvals().lock().unwrap().keys().copied().collect();
    for id in ids { answer(id, None); }
}

pub fn permission(id: u64, decision: &str) {
    match decision { "allow" | "deny" => answer(id, Some(decision.into())), "terminal" => answer(id, None), _ => {} }
}
pub fn question_answer(id: u64, answers: &Value) {
    let ok = approvals().lock().unwrap().get(&id).map_or(false, |p| p.kind == "question");
    let Some(obj) = answers.as_object() else { return };
    if !ok { return; }
    let clean: Map<String, Value> = obj.iter().filter(|(_, v)| v.is_string()).map(|(k, v)| (k.clone(), v.clone())).collect();
    answer(id, Some(Value::Object(clean)));
}

/// the last text Claude wrote, from the end of the session transcript (when the Stop hook didn't carry it)
pub fn last_assistant_text(path: &str) -> Option<String> {
    use std::io::{Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let size = f.metadata().ok()?.len();
    let take = size.min(256 * 1024);
    f.seek(SeekFrom::Start(size - take)).ok()?;
    let mut buf = Vec::new();
    f.take(take).read_to_end(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf);
    for line in text.trim().lines().rev() {
        let Ok(e) = serde_json::from_str::<Value>(line) else { continue };
        if e.get("type").and_then(Value::as_str) != Some("assistant") { continue; }
        let Some(content) = e.pointer("/message/content").and_then(Value::as_array) else { continue };
        let t: Vec<&str> = content.iter().filter(|c| c.get("type").and_then(Value::as_str) == Some("text"))
            .filter_map(|c| c.get("text").and_then(Value::as_str)).collect();
        let joined = t.join(" ").trim().to_string();
        if !joined.is_empty() { return Some(joined); }
    }
    None
}

/// a Codex hook (codex.rs): a permission request held for a click, everything else goes to the GPT Codex card
fn codex_event(req: Request, mut evt: Value) {
    // "Testar conexão" (codex.rs): the hook works; block the prompt so it never reaches the model
    if evt.get("hook_event_name").and_then(Value::as_str) == Some("UserPromptSubmit")
        && evt.get("prompt").and_then(Value::as_str).map(str::trim) == Some(crate::codex::TEST_PROMPT) {
        crate::codex::test_seen();
        let _ = req.respond(json_response(&json!({ "decision": "block", "reason": "Teste do Hawk: hooks funcionando." })));
        return;
    }
    if !crate::services::is_on("chatgpt") { let _ = req.respond(json_response(&json!({}))); return; }
    evt["source"] = "codex".into();
    let name = evt.get("hook_event_name").and_then(Value::as_str).unwrap_or("").to_string();
    let live = core::flag("codexApprovals") && crate::window::main_window().is_some();
    if name == "PermissionRequest" && live { hold_for_click(req, evt, "permission", "chatgpt"); return; }
    let _ = req.respond(json_response(&json!({})));
    reply::note_event(&mut evt);
    emit("chatgpt", evt);
}

// ---------- the HTTP receiver ----------

pub fn start_hook_server() {
    let addr = format!("127.0.0.1:{}", core::port());
    let server = match Server::http(&addr) {
        Ok(s) => s,
        Err(e) => {
            core::log_launch(&format!("hook server: {e}"));
            emit("hawk-error", format!("A porta {} já está em uso (outro Hawk aberto?). O card do Claude não vai receber eventos.", core::port()));
            return;
        }
    };
    std::thread::spawn(move || {
        for mut req in server.incoming_requests() {
            let url = req.url().to_string();
            let header = |name: &'static str| req.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.as_str().to_string());
            let (origin, sent_token) = (header("Origin"), header(HEADER));
            // Browsers always send Origin; Claude Code never does. The token keeps out other local programs.
            if *req.method() != tiny_http::Method::Post || !["/event", "/question", "/wait", "/codex"].contains(&url.as_str()) || origin.is_some() {
                let _ = req.respond(Response::empty(404));
                continue;
            }
            if sent_token.as_deref() != Some(token()) { let _ = req.respond(Response::empty(401)); continue; }
            let mut body = String::new();
            if req.as_reader().take(2_000_000).read_to_string(&mut body).is_err() { let _ = req.respond(Response::empty(400)); continue; }
            let Ok(mut evt) = serde_json::from_str::<Value>(&body) else { let _ = req.respond(Response::empty(400)); continue };
            let sid = evt.get("session_id").and_then(Value::as_str).unwrap_or("").to_string();

            if url == "/codex" { codex_event(req, evt); continue; }
            if url == "/wait" {
                if !crate::services::is_on("claude") || sid.is_empty() { let _ = req.respond(Response::empty(204)); continue; }
                reply::hold_wait(&sid, req);
                continue;
            }
            if !crate::services::is_on("claude") {
                let _ = req.respond(Response::empty(204));
                continue;
            }
            let live = core::flag("approvals") && crate::window::main_window().is_some();
            let name = evt.get("hook_event_name").and_then(Value::as_str).unwrap_or("").to_string();
            if url == "/question" {
                if live && evt.get("tool_name").and_then(Value::as_str) == Some("AskUserQuestion") { hold_for_click(req, evt, "question", "claude-event"); }
                else { let _ = req.respond(Response::empty(204)); }
                continue;
            }
            if name == "PermissionRequest" && live { hold_for_click(req, evt, "permission", "claude-event"); continue; }
            let _ = req.respond(Response::empty(204));
            reply::note_event(&mut evt);
            emit("claude-event", evt);
        }
    });
}
