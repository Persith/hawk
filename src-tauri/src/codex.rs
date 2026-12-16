//! GPT Codex card: OpenAI Codex (CLI and desktop app) through its hooks, like the Claude Code card.
//! Codex only runs command hooks, so each one is `curl.exe` sending the event (stdin JSON) to Hawk's hook
//! server (claude.rs, POST /codex, same token). The hooks live in %CODEX_HOME%\hooks.json (default
//! %USERPROFILE%\.codex); Codex asks the user to trust new hooks once (Settings > Hooks / "Review hooks").
//!
//!  PreToolUse, PostToolUse     async: the notch state (never slow Codex down)
//!  UserPromptSubmit, Stop      answered at once ({}), not async so a quick `codex exec` doesn't drop them
//!  PermissionRequest           held open until you click Permitir / Negar / Terminal
//! A reply typed in Hawk runs `codex exec resume <session> -` in the session's folder (reply.rs).

use crate::core::{self, emit};
use serde_json::{json, Map, Value};
use std::path::PathBuf;

const EVENTS: &[&str] = &["UserPromptSubmit", "PreToolUse", "PostToolUse", "PermissionRequest", "Stop"];
const MATCHER_EVENTS: &[&str] = &["PreToolUse", "PostToolUse", "PermissionRequest"];
const MARK: &str = "/codex";

fn home() -> PathBuf {
    std::env::var("CODEX_HOME").map(PathBuf::from).unwrap_or_else(|_| core::home().join(".codex"))
}
fn hooks_path() -> PathBuf { home().join("hooks.json") }

/// is this a hook Hawk wrote? (curl to 127.0.0.1:<port>/codex)
fn is_hawk(h: &Value) -> bool {
    let cmd = h.get("command").and_then(Value::as_str).unwrap_or("");
    (cmd.contains("curl.exe") || cmd.contains("curl ")) && cmd.contains("http://127.0.0.1:") && cmd.contains(MARK)
}

fn command(timeout: u64) -> String {
    #[cfg(windows)]
    {
        // run by PowerShell: "@-" = the request body is the hook's stdin; never fail the hook when Hawk is closed
        format!(
            "curl.exe -s -m {timeout} -H \"{}: {}\" -H \"Content-Type: application/json\" --data-binary \"@-\" http://127.0.0.1:{}{MARK}; exit 0",
            crate::claude::HEADER, crate::claude::token(), core::port()
        )
    }
    #[cfg(target_os = "linux")]
    {
        format!(
            "curl -s -m {timeout} -H \"{}: {}\" -H \"Content-Type: application/json\" --data-binary @- http://127.0.0.1:{}{MARK} >/dev/null 2>&1 || true",
            crate::claude::HEADER, crate::claude::token(), core::port()
        )
    }
}

fn desired() -> Map<String, Value> {
    let mut out = Map::new();
    for evt in EVENTS {
        let held = *evt == "PermissionRequest";
        let mut h = json!({ "type": "command", "command": command(if held { 45 } else { 3 }), "timeout": if held { 50 } else { 5 } });
        // the tool events run in the background (never slow Codex down); Stop must not: `codex exec` ends right
        // after it and would drop a background hook (Hawk answers it at once anyway)
        if !held && *evt != "Stop" && *evt != "UserPromptSubmit" { h["async"] = true.into(); }
        let mut group = json!({ "hooks": [h] });
        if MATCHER_EVENTS.contains(evt) { group["matcher"] = "*".into(); }
        out.insert(evt.to_string(), json!([group]));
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

fn read_file() -> Result<Map<String, Value>, String> {
    let p = hooks_path();
    if !p.exists() { return Ok(Map::new()); }
    let raw = std::fs::read_to_string(&p).map_err(|e| e.to_string())?;
    let raw = raw.trim_start_matches('\u{feff}');
    if raw.trim().is_empty() { return Ok(Map::new()); }
    match serde_json::from_str::<Value>(raw) {
        Ok(Value::Object(m)) => Ok(m),
        _ => Err("o hooks.json do Codex não é um JSON válido".into()), // never overwrite it
    }
}

fn apply(on: bool) -> Result<(), String> {
    let mut s = read_file()?;
    let mut hooks = s.get("hooks").and_then(Value::as_object).cloned().unwrap_or_default();
    let ours = if on { desired() } else { Map::new() };
    for evt in EVENTS {
        let mut groups = filter_groups(hooks.get(*evt), false);
        if let Some(Value::Array(o)) = ours.get(*evt) { groups.extend(o.iter().cloned()); }
        if groups.is_empty() { hooks.remove(*evt); } else { hooks.insert(evt.to_string(), Value::Array(groups)); }
    }
    if hooks.is_empty() { s.remove("hooks"); } else { s.insert("hooks".into(), Value::Object(hooks)); }
    let p = hooks_path();
    if s.is_empty() {
        if p.exists() { std::fs::remove_file(&p).map_err(|e| e.to_string())?; }
        return Ok(());
    }
    if let Some(dir) = p.parent() { let _ = std::fs::create_dir_all(dir); }
    let tmp = p.with_extension("json.hawk-tmp");
    let text = serde_json::to_string_pretty(&Value::Object(s)).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &p).map_err(|e| e.to_string())
}

/// 'off' | 'outdated' (other port or token) | 'on'
fn status() -> &'static str {
    let Ok(s) = read_file() else { return "off" };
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
        core::log_launch(&format!("codex hooks: {e}"));
        emit("hawk-error", format!("Não consegui alterar {}: {e}", hooks_path().display()));
    }
}
/// hooks written with another port / token are rewritten on startup
pub fn migrate_hooks() { if status() == "outdated" { let _ = apply(true); } }

// ---------- the Codex program, for replies ----------

/// codex.exe: on PATH (npm / standalone), or the one inside the desktop app (its config names it)
pub fn codex_exe() -> Option<PathBuf> {
    #[cfg(windows)]
    let npm = std::env::var("APPDATA").map(|a| PathBuf::from(a).join("npm").join("codex.cmd")).ok();
    #[cfg(target_os = "linux")]
    let npm = Some(core::home().join(".npm-global").join("bin").join("codex"));
    if let Some(p) = npm.filter(|p| p.exists()) { return Some(p); }
    if let Ok(path) = std::env::var("PATH") {
        let names: &[&str] = if cfg!(windows) { &["codex.exe", "codex.cmd"] } else { &["codex"] };
        for dir in std::env::split_paths(&path) {
            for n in names { let p = dir.join(n); if p.exists() { return Some(p); } }
        }
    }
    let cfg = std::fs::read_to_string(home().join("config.toml")).unwrap_or_default();
    for line in cfg.lines() {
        let l = line.trim();
        let Some(rest) = l.strip_prefix("CODEX_CLI_PATH") else { continue };
        let v = rest.trim_start().trim_start_matches('=').trim().trim_matches(|c| c == '\'' || c == '"');
        let p = PathBuf::from(v);
        if p.exists() { return Some(p); }
    }
    None
}

// ---------- "Testar conexão" (Ajustes > GPT Codex) ----------

/// the prompt of the test run: the UserPromptSubmit hook sees it, Hawk blocks it (it never reaches the model)
pub const TEST_PROMPT: &str = "[Hawk] teste de conexão dos hooks";
static TEST_SEEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn test_seen() { TEST_SEEN.store(true, std::sync::atomic::Ordering::SeqCst); }

/// the command line the tutorial shows: Codex in the terminal (where /hooks trusts the hooks)
pub fn cli_command() -> Value {
    match codex_exe() {
        Some(p) if p.extension().map_or(false, |e| e.eq_ignore_ascii_case("cmd")) || !p.to_string_lossy().contains("WindowsApps") => "codex".into(),
        Some(p) => format!("& \"{}\" --no-daemon", p.display()).into(),
        None => Value::Null,
    }
}

/// runs `codex exec` with TEST_PROMPT in a temp folder and waits for its UserPromptSubmit hook to reach Hawk
pub fn test() -> Value {
    use std::process::Stdio;
    use std::sync::atomic::Ordering;
    if !crate::services::is_on("chatgpt") { return json!({ "ok": false, "error": "Ative o GPT Codex primeiro." }); }
    if !is_connected() { return json!({ "ok": false, "error": "Ligue \"Conectar ao Codex\" primeiro." }); }
    let Some(exe) = codex_exe() else { return json!({ "ok": false, "error": "Não achei o Codex neste PC." }) };
    let dir = std::env::temp_dir().join("hawk-codex-teste");
    let _ = std::fs::create_dir_all(&dir);
    TEST_SEEN.store(false, Ordering::SeqCst);
    let mut child = match codex_cmd(&exe).args(["exec", "--skip-git-repo-check", TEST_PROMPT]).current_dir(&dir)
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        Ok(c) => c,
        Err(e) => return json!({ "ok": false, "error": format!("Não consegui rodar o Codex: {e}") }),
    };
    let start = std::time::Instant::now();
    let mut exited = false;
    while start.elapsed() < std::time::Duration::from_secs(40) {
        if TEST_SEEN.load(Ordering::SeqCst) { break; }
        if let Ok(Some(_)) = child.try_wait() { exited = true; break; }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    // the hook may still be on its way when Codex exits
    if exited && !TEST_SEEN.load(Ordering::SeqCst) { std::thread::sleep(std::time::Duration::from_millis(800)); }
    if !exited { let _ = child.kill(); }
    let _ = child.wait();
    if TEST_SEEN.load(Ordering::SeqCst) { json!({ "ok": true }) }
    else { json!({ "ok": false, "error": "O Codex não chamou o Hawk: os hooks ainda não estão confiáveis. Siga os passos acima." }) }
}

pub fn codex_cmd(exe: &std::path::Path) -> std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = if exe.extension().map_or(false, |e| e.eq_ignore_ascii_case("cmd")) {
            let mut c = std::process::Command::new("cmd.exe"); c.arg("/C").arg(exe); c
        } else { std::process::Command::new(exe) };
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        cmd
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new(exe)
    }
}

/// send the next task to a finished session, hidden. A terminal session: `codex exec resume <id> -` (the text
/// on stdin). A conversation open in the Codex app is held by the app ("already has an active writer"): then
/// the text goes to the app's queue (`codex queue`), which the app picks up and runs. Its hooks show the new
/// turn in the notch either way.
pub fn resume(sid: &str, cwd: &str, text: &str) -> bool {
    use std::io::{Read, Write};
    use std::process::Stdio;
    if sid.is_empty() || !sid.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') { return false; }
    let Some(exe) = codex_exe() else {
        emit("hawk-error", "Não achei o Codex neste PC para mandar a resposta.".to_string());
        return false;
    };
    let mut cmd = codex_cmd(&exe);
    cmd.args(["exec", "resume", "--skip-git-repo-check", sid, "-"]);
    if !cwd.is_empty() && std::path::Path::new(cwd).is_dir() { cmd.current_dir(cwd); }
    cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            core::log_launch(&format!("codex resume: {e}"));
            emit("hawk-error", "Não consegui rodar o Codex para mandar a resposta.".to_string());
            return false;
        }
    };
    if let Some(mut si) = child.stdin.take() { let _ = si.write_all(text.as_bytes()); }
    let (sid, cwd, text) = (sid.to_string(), cwd.to_string(), text.to_string());
    std::thread::spawn(move || {
        let mut err = String::new();
        if let Some(mut se) = child.stderr.take() { let _ = se.read_to_string(&mut err); }
        let ok = child.wait().map_or(false, |s| s.success());
        if ok { return; }
        if err.contains("active writer") {
            // the conversation is open in the Codex app: hand the text to its queue
            let queued = codex_cmd(&exe).args(["queue", "--thread", &sid, "--message", &text])
                .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
                .status().map_or(false, |s| s.success());
            if queued { return; }
        }
        core::log_launch(&format!("codex resume failed: {}", err.lines().last().unwrap_or("")));
        emit("hawk-error", "O Codex não aceitou a resposta. Continue pela janela do Codex.".to_string());
        // the notch showed the new task as started: end it so the card does not stay "working"
        emit("chatgpt", json!({ "session_id": sid, "cwd": cwd, "hook_event_name": "Stop", "source": "codex", "last_assistant_message": Value::Null }));
    });
    true
}
