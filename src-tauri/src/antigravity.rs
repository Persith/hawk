//! Antigravity has no hooks, so Hawk reads the transcript it writes for each agent conversation:
//!   ~/.gemini/antigravity/brain/<id>/.system_generated/logs/transcript.jsonl   (one JSON step per line)
//! Steps become the same events Claude Code hooks send, so the panel reuses claude-state.js.
//! Experimental: an undocumented format that may change when Antigravity updates.

use crate::core;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::time::Duration;

fn dir() -> PathBuf { core::home().join(".gemini").join("antigravity") }

/// Tool args arrive JSON-encoded ("\"f:\\\\x.txt\""); decoded when possible.
fn unq(v: Option<&Value>) -> Value {
    match v {
        Some(Value::String(s)) => serde_json::from_str::<Value>(s).unwrap_or_else(|_| Value::String(s.clone())),
        Some(v) => v.clone(),
        None => Value::Null,
    }
}

/// Antigravity tool names -> the Claude names claude-state.js maps to Read / Edit / Run phases.
fn tool_name(name: &str) -> String {
    let n = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
    if has(&["command", "terminal"]) { return "Bash".into(); }
    if has(&["write", "replace", "edit", "create", "delete", "move"]) { return "Edit".into(); }
    if has(&["view", "read", "list", "grep", "search", "find", "fetch"]) { return "Read".into(); }
    if name.is_empty() { "tool".into() } else { name.into() }
}

/// ask_question args: { questions: "[{\"question\":\"...\",\"options\":[...]}]" } (JSON inside a string)
fn question_text(args: &Value) -> String {
    let qs = unq(Some(&unq(args.get("questions"))));
    let q = if let Value::Array(a) = &qs { a.first().cloned().unwrap_or(Value::Null) } else { qs };
    for k in ["question", "text", "title", "prompt"] {
        if let Some(s) = q.get(k).and_then(Value::as_str) { if !s.is_empty() { return s.into(); } }
    }
    "O Antigravity fez uma pergunta".into()
}

fn with(base: &Map<String, Value>, extra: Value) -> Value {
    let mut m = base.clone();
    if let Value::Object(e) = extra { m.extend(e); }
    Value::Object(m)
}

/// One transcript step -> hook-style events. `asking`: an open ask_question; its answer arrives as the
/// next GENERIC step, written only once you reply, so until then it is "your turn" (attention).
fn step_to_events(step: &Value, base: &Map<String, Value>, asking: &mut bool) -> Vec<Value> {
    let typ = step.get("type").and_then(Value::as_str).unwrap_or("");
    match typ {
        "USER_INPUT" => {
            *asking = false;
            let content = step.get("content").and_then(Value::as_str).unwrap_or("");
            let prompt = content.find("<USER_REQUEST>").and_then(|a| {
                let rest = &content[a + 14..];
                rest.find("</USER_REQUEST>").map(|b| rest[..b].trim().to_string())
            }).unwrap_or_default();
            vec![with(base, json!({ "hook_event_name": "UserPromptSubmit", "prompt": prompt }))]
        }
        "PLANNER_RESPONSE" => {
            let calls = step.get("tool_calls").and_then(Value::as_array).cloned().unwrap_or_default();
            if calls.is_empty() {
                *asking = false;
                let msg = step.get("content").and_then(Value::as_str).unwrap_or("");
                return vec![with(base, json!({ "hook_event_name": "Stop", "last_assistant_message": msg }))];
            }
            let mut out: Vec<Value> = calls.iter().map(|c| {
                let a = c.get("args").cloned().unwrap_or(json!({}));
                let pick = |keys: &[&str]| keys.iter().map(|k| unq(a.get(*k))).find(|v| !v.is_null()).unwrap_or(Value::Null);
                with(base, json!({
                    "hook_event_name": "PreToolUse",
                    "tool_name": tool_name(c.get("name").and_then(Value::as_str).unwrap_or("")),
                    "tool_input": {
                        "file_path": pick(&["Path", "AbsolutePath", "TargetFile", "File"]),
                        "command": pick(&["CommandLine", "Command"]),
                        "content": pick(&["Content"]),
                        "pattern": pick(&["Query", "Pattern"]),
                    },
                }))
            }).collect();
            if let Some(ask) = calls.iter().find(|c| c.get("name").and_then(Value::as_str) == Some("ask_question")) {
                *asking = true;
                out.push(with(base, json!({ "hook_event_name": "Notification",
                    "message": question_text(&ask.get("args").cloned().unwrap_or(json!({}))) })));
            }
            out
        }
        "GENERIC" if *asking => { *asking = false; vec![with(base, json!({ "hook_event_name": "PostToolUse" }))] }
        _ => vec![],
    }
}

fn title(id: &str) -> String {
    let f = dir().join("annotations").join(format!("{id}.pbtxt"));
    let Ok(t) = std::fs::read_to_string(f) else { return String::new() };
    let Some(a) = t.find("title:\"") else { return String::new() };
    let rest = &t[a + 7..];
    let mut out = String::new();
    let mut esc = false;
    for c in rest.chars() {
        if esc { out.push(c); esc = false; } else if c == '\\' { esc = true; } else if c == '"' { break; } else { out.push(c); }
    }
    out
}

struct Known { size: u64, rest: Vec<u8>, asking: bool }

/// Polls the transcripts once a second and calls on_event for every new step, while keep() says so.
pub fn watch(on_event: impl Fn(Value), keep: impl Fn() -> bool) {
    let mut known: HashMap<String, Known> = HashMap::new();
    let mut first = true; // first scan only records sizes: old conversations are not replayed
    while keep() {
        if let Ok(entries) = std::fs::read_dir(dir().join("brain")) {
            for e in entries.flatten() {
                let id = e.file_name().to_string_lossy().to_string();
                let f = e.path().join(".system_generated").join("logs").join("transcript.jsonl");
                let Ok(meta) = std::fs::metadata(&f) else { continue };
                let size = meta.len();
                if !known.contains_key(&id) {
                    known.insert(id.clone(), Known { size: if first { size } else { 0 }, rest: Vec::new(), asking: false });
                    if first { continue; }
                }
                let cur = known.get_mut(&id).unwrap();
                if size == cur.size { continue; }
                if size < cur.size { cur.size = 0; cur.rest.clear(); } // rewritten from scratch
                let mut buf = Vec::new();
                if let Ok(mut file) = std::fs::File::open(&f) {
                    if file.seek(SeekFrom::Start(cur.size)).is_ok() { let _ = file.take(size - cur.size).read_to_end(&mut buf); }
                }
                cur.size = size;
                let mut data = std::mem::take(&mut cur.rest);
                data.extend_from_slice(&buf);
                let mut lines: Vec<&[u8]> = data.split(|b| *b == b'\n').collect();
                let tail = lines.pop().unwrap_or(&[]).to_vec();
                let t = title(&id);
                let mut base = Map::new();
                base.insert("session_id".into(), format!("ag:{id}").into());
                base.insert("cwd".into(), (if t.is_empty() { "Antigravity".to_string() } else { t }).into());
                for line in lines {
                    let s = String::from_utf8_lossy(line);
                    if s.trim().is_empty() { continue; }
                    let Ok(step) = serde_json::from_str::<Value>(&s) else { continue };
                    for ev in step_to_events(&step, &base, &mut cur.asking) { on_event(ev); }
                }
                cur.rest = tail;
            }
        }
        first = false;
        std::thread::sleep(Duration::from_secs(1));
    }
}
