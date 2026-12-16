//! WhatsApp in the background (wa_bridge.rs) and Claude's reply suggestions (wa_suggest.rs): the bridge's
//! state, reading chats (last messages, media, the address book), suggestions, rewriting and sending.

use crate::core::{self, emit};
use crate::{wa_bridge as bridge, wa_inbox, wa_suggest, wa_window};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

static BRIDGE_GEN: AtomicU64 = AtomicU64::new(0);
static STARTED: AtomicBool = AtomicBool::new(false);
const AI_NOT_READY_MSG: &str = "Configure a IA em Ajustes → WhatsApp para usar sugestões.";

pub fn bridge_on() -> bool { crate::services::is_on("whatsapp") && core::flag("whatsapp") && core::flag("waBackground") }
/// cheap when already connected; a full check (one round of DevTools calls) otherwise
fn bridge_ready() -> bool { bridge_on() && bridge::ready() }
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub fn on_bridge_state(s: Value) { emit("wa-bridge", s); }
fn bridge_view() -> Value { if bridge_on() { bridge::state() } else { json!({ "state": "off", "missing": [] }) } }

pub fn set_bridge(on: bool) {
    let gen = BRIDGE_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    if !STARTED.load(Ordering::SeqCst) { return; }
    if !on { bridge::close(); emit("wa-bridge", json!({ "state": "off", "missing": [] })); return; }
    // cheap: one local HTTP request (+ tasklist when the port is down) every 15 s
    std::thread::spawn(move || {
        while BRIDGE_GEN.load(Ordering::SeqCst) == gen {
            // connected and WhatsApp minimized / in the background: no check on its page (wa_bridge::window_shown)
            if !(bridge::live() && !bridge::window_shown()) { bridge::refresh(); }
            for _ in 0..15 { if BRIDGE_GEN.load(Ordering::SeqCst) != gen { return; } std::thread::sleep(Duration::from_secs(1)); }
        }
    });
}
pub fn init_bridge() {
    STARTED.store(true, Ordering::SeqCst);
    bridge::cleanup_env();
    set_bridge(bridge_on());
}
pub fn refresh_bridge() { if bridge_on() { bridge::refresh(); } }
/// Windows startup: WhatsApp also started without the background port; restart it once with the port.
/// Only when its window is open (on screen or minimized): with "start with Windows" off, WhatsApp still
/// leaves a hidden background process, and restarting that one would open WhatsApp by itself on every boot.
pub fn restart_with_port_if_needed() {
    if bridge_on() && bridge::window_open() && bridge::refresh().get("state").and_then(Value::as_str) == Some("noport") {
        core::log_launch("whatsapp: restarted with the background port");
        bridge::launch(true);
    }
}

// ---------- suggestions, in memory only ----------
// key -> { key, title, jid, phone, text, style, status: loading | ready | error, error, auto }
// key = the chat's title for a message received, 'c:<id>' for a Hawk contact. An automatic one goes away
// with the chat's pending messages.
static SUGS: Mutex<Vec<Value>> = Mutex::new(Vec::new());
#[cfg_attr(target_os = "linux", allow(dead_code))]
static SEEN: Mutex<Option<HashSet<u64>>> = Mutex::new(None);
#[cfg_attr(target_os = "linux", allow(dead_code))]
static TIMERS: Mutex<Option<HashMap<String, u64>>> = Mutex::new(None);
static TIMER_SEQ: AtomicU64 = AtomicU64::new(0);

fn sugs() -> Vec<Value> { SUGS.lock().unwrap().clone() }
fn send_sugs() { emit("wa-suggestions", sugs()); }
fn sug_get(key: &str) -> Option<Value> { SUGS.lock().unwrap().iter().find(|s| s["key"] == key).cloned() }
fn sug_put(v: Value) {
    let mut g = SUGS.lock().unwrap();
    match g.iter_mut().find(|s| s["key"] == v["key"]) { Some(s) => *s = v, None => g.push(v) }
}
pub fn drop_auto_suggestions() { SUGS.lock().unwrap().retain(|s| s["auto"] != true); send_sugs(); }
pub fn drop_manual_suggestions() { SUGS.lock().unwrap().retain(|s| s["auto"] == true); }
pub fn resend_state() {
    send_sugs();
    if STARTED.load(Ordering::SeqCst) { emit("wa-bridge", bridge_view()); }
}

fn norm_name(s: &str) -> String {
    // lower case, accents off, single spaces
    let map = |c: char| match c {
        'á' | 'à' | 'â' | 'ã' | 'ä' => 'a', 'é' | 'è' | 'ê' | 'ë' => 'e', 'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o', 'ú' | 'ù' | 'û' | 'ü' => 'u', 'ç' => 'c', c => c,
    };
    s.to_lowercase().chars().map(map).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}
/// the Hawk contact a chat belongs to: by number when WhatsApp tells it, else by name ("Maria Silva" ~ "Maria")
fn contact_for_chat(title: &str, phone: Option<&str>) -> Option<Value> {
    let list = wa_window::contacts();
    if let Some(p) = phone.filter(|p| !p.is_empty()) {
        let tail = &p[p.len().saturating_sub(10)..];
        if let Some(c) = list.iter().find(|c| c["phone"].as_str().map_or(false, |cp| cp == p || cp.ends_with(tail))) { return Some(c.clone()); }
    }
    let t = norm_name(title);
    list.into_iter().find(|c| {
        let n = norm_name(c["name"].as_str().unwrap_or(""));
        n == t || t.starts_with(&format!("{n} ")) || n.starts_with(&format!("{t} "))
    })
}
/// context for Claude: the chat's last 10 messages read from WhatsApp's memory (nothing marked as read);
/// without the background bridge, the pending notifications of that chat
fn chat_context(title: &str, jid: &str, phone: &str) -> Vec<Value> {
    if (!jid.is_empty() || !phone.is_empty()) && bridge_ready() {
        if let Some(Value::Array(m)) = bridge::last_messages(jid, 10, phone) { if !m.is_empty() { return m; } }
    }
    let mut v: Vec<Value> = wa_inbox::items().into_iter().filter(|m| m["title"] == title).take(10)
        .map(|m| json!({ "me": false, "text": m["body"] })).collect();
    v.reverse();
    v
}

fn make_suggestion(key: String, title: String, jid: Option<String>, phone: Option<String>, style: String, auto: bool) -> Value {
    let prev = sug_get(&key);
    let pv = |k: &str| prev.as_ref().and_then(|p| p.get(k)).and_then(Value::as_str).map(String::from);
    let jid = jid.or_else(|| pv("jid"));
    let phone = phone.or_else(|| pv("phone"));
    let auto = auto || prev.as_ref().map_or(false, |p| p["auto"] == true);
    let stamp = TIMER_SEQ.fetch_add(1, Ordering::SeqCst);
    let entry = json!({ "key": key, "title": title, "jid": jid, "phone": phone, "text": pv("text").unwrap_or_default(),
        "style": style, "status": "loading", "error": "", "auto": auto, "_n": stamp });
    sug_put(entry.clone());
    send_sugs();
    let messages = chat_context(&title, jid.as_deref().unwrap_or(""), phone.as_deref().unwrap_or(""));
    let result = if messages.is_empty() { Err(wa_suggest::AskError::Other("Não há mensagens para responder.".to_string())) }
        else { wa_suggest::suggest_reply(&title, &messages, &style) };
    // replaced or cleared meanwhile
    let current = sug_get(&key).map_or(false, |s| s["_n"] == stamp);
    if !current { return entry; }
    let mut done = entry;
    match result {
        Ok(t) => { done["text"] = t.into(); done["status"] = "ready".into(); }
        Err(e) => {
            if e.needs_reconfigure() { crate::settings::set_wa_ai_ready(false); }
            done["status"] = "error".into();
            done["error"] = e.message().into();
        }
    }
    sug_put(done.clone());
    send_sugs();
    done
}

/// New messages: a suggestion for each chat that gets one automatically (all contacts or only the marked
/// ones; never groups). A burst of messages makes one suggestion, 2.5 s after it.
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub fn on_inbox_changed() {
    let items = wa_inbox::items();
    let titles: HashSet<String> = items.iter().filter_map(|m| m["title"].as_str().map(String::from)).collect();
    let before = SUGS.lock().unwrap().len();
    SUGS.lock().unwrap().retain(|s| !(s["auto"] == true && !titles.contains(s["key"].as_str().unwrap_or(""))));
    if SUGS.lock().unwrap().len() != before { send_sugs(); }
    let fresh: Vec<Value> = {
        let mut g = SEEN.lock().unwrap();
        let seen = g.get_or_insert_with(HashSet::new);
        let ids: HashSet<u64> = items.iter().filter_map(|m| m["id"].as_u64()).collect();
        seen.retain(|id| ids.contains(id));
        let fresh: Vec<Value> = items.iter().filter(|m| !seen.contains(&m["id"].as_u64().unwrap_or(0))).cloned().collect();
        for m in &fresh { seen.insert(m["id"].as_u64().unwrap_or(0)); }
        fresh
    };
    if !crate::services::is_on("whatsapp") || !core::flag("whatsapp") || !core::flag("waAiReady") || !core::flag("waSuggest") { return; }
    let chats: HashSet<String> = fresh.iter().filter_map(|m| m["title"].as_str().map(String::from)).filter(|t| !t.is_empty()).collect();
    for title in chats {
        let n = TIMER_SEQ.fetch_add(1, Ordering::SeqCst);
        TIMERS.lock().unwrap().get_or_insert_with(HashMap::new).insert(title.clone(), n);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(2500));
            if TIMERS.lock().unwrap().as_ref().and_then(|t| t.get(&title)).copied() != Some(n) { return; }
            if !wa_inbox::items().iter().any(|m| m["title"] == title.as_str()) { return; }
            let info = if bridge_ready() { bridge::find_chat(&title) } else { None };
            if info.as_ref().map_or(false, |i| i["isGroup"] == true) { return; }
            let phone = info.as_ref().and_then(|i| i["phone"].as_str()).map(String::from);
            let contact = contact_for_chat(&title, phone.as_deref());
            if !core::flag("waSuggestAll") && !contact.map_or(false, |c| c["auto"] == true) { return; }
            let style = sug_get(&title).and_then(|p| p["style"].as_str().map(String::from)).unwrap_or_else(|| "natural".into());
            let jid = info.as_ref().and_then(|i| i["jid"].as_str()).map(String::from);
            make_suggestion(title.clone(), title, jid, phone, style, true);
        });
    }
}

// ---------- calls from the WhatsApp window ----------

pub fn target(title: &str) -> Value {
    if !bridge_ready() { return Value::Null; }
    let Some(mut info) = bridge::find_chat(title) else { return Value::Null };
    let c = contact_for_chat(info["title"].as_str().unwrap_or(""), info["phone"].as_str());
    info["contactId"] = c.map(|c| c["id"].clone()).unwrap_or(Value::Null);
    info
}
fn digits(v: &Value) -> String { v.as_str().map(|s| s.chars().filter(|c| c.is_ascii_digit()).collect()).unwrap_or_default() }
pub fn last(t: &Value) -> Value {
    if !bridge_ready() { return Value::Null; }
    bridge::last_received(t["jid"].as_str().unwrap_or(""), &digits(&t["phone"])).unwrap_or(Value::Null)
}

/// a sticker / photo / audio (data: URL) by message id; the last few kept in memory, never saved to disk
static MEDIA: Mutex<VecDeque<(String, String)>> = Mutex::new(VecDeque::new());
pub fn media(id: &str) -> Value {
    if id.len() > 200 { return Value::Null; }
    if let Some((_, u)) = MEDIA.lock().unwrap().iter().find(|(k, _)| k == id) { return u.clone().into(); }
    if !bridge_ready() { return Value::Null; }
    let Some(Value::String(url)) = bridge::media(id) else { return Value::Null };
    let ok = (url.starts_with("data:image/") || url.starts_with("data:audio/")) && url.contains(";base64,");
    if !ok { return Value::Null; }
    let mut g = MEDIA.lock().unwrap();
    if g.len() >= 12 { g.pop_front(); }
    g.push_back((id.to_string(), url.clone()));
    url.into()
}

/// WhatsApp's address book + recent chats (read live, never saved; kept a minute so reopening is instant)
static DIR: Mutex<Option<(Instant, Value)>> = Mutex::new(None);
pub fn directory(fresh: bool) -> Value {
    if !bridge_ready() { return Value::Null; }
    if !fresh { if let Some((at, d)) = &*DIR.lock().unwrap() { if at.elapsed() < Duration::from_secs(60) { return d.clone(); } } }
    let data = bridge::directory().unwrap_or(Value::Null);
    *DIR.lock().unwrap() = if data.is_null() { None } else { Some((Instant::now(), data.clone())) };
    data
}

pub fn suggestions() -> Value { Value::Array(sugs()) }
pub fn suggest(t: &Value) -> Value {
    let Some(key) = t["key"].as_str().filter(|k| !k.is_empty()) else { return Value::Null };
    if !core::flag("waAiReady") {
        let entry = json!({
            "key": key,
            "title": t["title"].as_str().unwrap_or(""),
            "jid": t["jid"].as_str(),
            "phone": Some(digits(&t["phone"])).filter(|p| !p.is_empty()),
            "text": "",
            "style": t["style"].as_str().filter(|s| wa_suggest::has_style(s)).unwrap_or("natural"),
            "status": "error",
            "error": AI_NOT_READY_MSG,
            "auto": false,
        });
        sug_put(entry.clone());
        send_sugs();
        return entry;
    }
    let prev = sug_get(key);
    let jid = t["jid"].as_str().map(String::from).or_else(|| prev.as_ref().and_then(|p| p["jid"].as_str()).map(String::from));
    let phone = Some(digits(&t["phone"])).filter(|p| !p.is_empty());
    let style = t["style"].as_str().filter(|s| wa_suggest::has_style(s)).unwrap_or("natural").to_string();
    let auto = prev.map_or(false, |p| p["auto"] == true);
    make_suggestion(key.to_string(), t["title"].as_str().unwrap_or("").to_string(), jid, phone, style, auto)
}
pub fn styles() -> Value { Value::Array(wa_suggest::STYLES.iter().map(|(id, label, _)| json!({ "id": id, "label": label })).collect()) }
pub fn rewrite(t: &Value) -> Value {
    if !core::flag("waAiReady") { return json!({ "ok": false, "error": AI_NOT_READY_MSG }); }
    let text = t["text"].as_str().unwrap_or("");
    if text.trim().is_empty() { return json!({ "ok": false }); }
    let title = t["title"].as_str().unwrap_or("");
    let jid = t["jid"].as_str().unwrap_or("");
    let phone = digits(&t["phone"]);
    let messages = if !jid.is_empty() || !title.is_empty() || !phone.is_empty() { chat_context(title, jid, &phone) } else { vec![] };
    let style = t["style"].as_str().filter(|s| wa_suggest::has_style(s)).unwrap_or("natural");
    match wa_suggest::rewrite(text, style, title, &messages) {
        Ok(t) => json!({ "ok": true, "text": t }),
        Err(e) => {
            if e.needs_reconfigure() { crate::settings::set_wa_ai_ready(false); }
            json!({ "ok": false, "error": e.message() })
        }
    }
}

/// Send: in the background when the bridge is up; otherwise (contacts only) the old way, opening WhatsApp
/// with the text typed in for you to press Enter. target = { jid?, phone?, contactId? }
pub fn send(target: &Value, text: &str) -> Value {
    let msg = text.trim();
    if msg.is_empty() { return json!({ "ok": false }); }
    let mut list = wa_window::contacts();
    let cid = target["contactId"].as_str().unwrap_or("").to_string();
    let idx = list.iter().position(|x| !cid.is_empty() && x["id"].as_str() == Some(&cid));
    let phone = target["phone"].as_str().map(String::from).filter(|p| !p.is_empty())
        .or_else(|| idx.and_then(|i| list[i]["phone"].as_str().map(String::from)));
    // WhatsApp closed: Hawk opens it itself, with the background port, and sends once it has loaded
    if bridge_on() && bridge::refresh().get("state").and_then(Value::as_str) == Some("closed") { bridge::launch(false); }
    let mut r = if bridge_ready() {
        let mut r = bridge::send(target["jid"].as_str().unwrap_or(""), phone.as_deref().unwrap_or(""), msg);
        if r["ok"] == true { r["via"] = "background".into(); }
        r
    } else if let Some(p) = &phone {
        let enc: String = msg.bytes().map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        }).collect();
        wa_window::shell_open(&format!("whatsapp://send?phone={p}&text={enc}"));
        json!({ "ok": true, "via": "app" })
    } else {
        json!({ "ok": false, "error": "Sem o envio em segundo plano, o Hawk só consegue abrir conversas de contatos com número." })
    };
    if r["ok"] == true {
        if let Some(i) = idx { list[i]["used"] = core::now_ms().into(); wa_window::store(&list); }
    }
    if r.is_null() { r = json!({ "ok": false }); }
    r
}
pub fn bridge_state() -> Value { bridge_view() }
pub fn bridge_launch(restart: bool) -> Value { if !bridge_on() { return Value::Null; } bridge::launch(restart) }
