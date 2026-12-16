//! Bridge to the WhatsApp Desktop app (Microsoft Store version), through the DevTools port of its WebView2.
//! WhatsApp Desktop is web.whatsapp.com inside WebView2. Started with
//! WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9555, Hawk drives that page in the
//! background: no window comes to the front. The variable lives a few seconds only, while Hawk starts
//! WhatsApp. The port listens on 127.0.0.1 only and closes with WhatsApp.
//! The in-page scripts are the first Hawk's (wa-bridge.js), unchanged. If WhatsApp changed inside (an
//! update) the bridge blocks itself ('broken') for that WhatsApp version, so it never types in the wrong place.

use crate::core;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::os::windows::process::CommandExt;
use std::sync::Mutex;
use std::time::Duration;
use tungstenite::{Message, WebSocket};

pub const PORT: u16 = 9555;
const BRIDGE_REV: i64 = 2; // bump when the scripts below are updated for a new WhatsApp: clears a block
const AUMID: &str = "5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App";
const ENV_NAME: &str = "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS";
const NO_WINDOW: u32 = 0x0800_0000;
fn env_value() -> String { format!("--remote-debugging-port={PORT} --remote-debugging-address=127.0.0.1") }
fn js(s: &str) -> String { serde_json::to_string(s).unwrap() }

// ---------- in-page scripts (run inside WhatsApp; they return plain data) ----------

const CHECK_JS: &str = r#"(() => {
  const R = window.require;
  if (typeof R !== 'function') return { missing: ['window.require'], loggedIn: false, version: '' };
  const get = (n) => { try { return R(n); } catch { return null; } };
  const missing = [];
  const C = get('WAWebCollections');
  if (!C || !C.Chat || !C.Msg || !C.Contact) missing.push('WAWebCollections');
  const F = get('WAWebFindChatAction');
  if (!F || typeof F.findOrCreateLatestChat !== 'function') missing.push('WAWebFindChatAction.findOrCreateLatestChat');
  const W = get('WAWebWidFactory');
  if (!W || typeof W.createWid !== 'function') missing.push('WAWebWidFactory.createWid');
  const Cmd = get('WAWebCmd');
  if (!Cmd || !Cmd.Cmd || typeof Cmd.Cmd.openChatBottom !== 'function') missing.push('WAWebCmd.openChatBottom');
  return { missing, loggedIn: !!document.querySelector('#pane-side'), version: String((window.Debug && window.Debug.VERSION) || '') };
})()"#;

const PAGE_LIB: &str = r#"
  const R = window.require;
  const C = R('WAWebCollections');
  const phoneOf = (chat) => {
    const id = chat.id;
    if (id.server === 'c.us') return id.user;
    try { const ct = C.Contact.get(id._serialized); const pn = ct && ct.phoneNumber; return pn ? String(pn.user || pn).replace(/@.*/, '') : null; } catch { return null; }
  };
  const chatOf = (jid, phone) => {
    let chat = jid ? C.Chat.get(jid) : null;
    const num = phone || (/^\d+@c\.us$/.test(jid || '') ? jid.split('@')[0] : '');
    if (!chat && num) chat = C.Chat.getModelsArray().find((c) => !c.isGroup && phoneOf(c) === num) || null;
    return chat;
  };
  const titleOf = (chat) => String(chat.formattedTitle || chat.name || (chat.contact && (chat.contact.name || chat.contact.pushname)) || '');
  const textOf = (m) => {
    if (m.type === 'chat') return String(m.body || '');
    const label = { image: 'foto', video: 'vídeo', audio: 'áudio', ptt: 'áudio', document: 'documento', sticker: 'figurinha', location: 'localização', vcard: 'contato', ptv: 'vídeo' }[m.type];
    if (!label) return '';
    return '[' + label + ']' + (m.caption ? ' ' + String(m.caption) : '');
  };
"#;

fn find_chat_js(title: &str) -> String {
    format!(r#"(() => {{ {PAGE_LIB}
  const want = {};
  const all = C.Chat.getModelsArray().filter((c) => titleOf(c) === want);
  if (!all.length) return null;
  all.sort((a, b) => (b.unreadCount > 0) - (a.unreadCount > 0) || (b.t || 0) - (a.t || 0));
  const c = all[0];
  return {{ jid: c.id._serialized, title: titleOf(c), isGroup: !!c.isGroup, phone: phoneOf(c) }};
}})()"#, js(title))
}

fn last_messages_js(jid: &str, phone: &str, n: u32) -> String {
    format!(r#"(() => {{ {PAGE_LIB}
  const chat = chatOf({}, {});
  if (!chat || !chat.msgs) return null;
  const rows = [];
  for (const m of chat.msgs.getModelsArray().slice(-60)) {{
    const text = textOf(m);
    if (!text) continue;
    let who = '';
    if (!m.id.fromMe && chat.isGroup) {{
      try {{ const ct = C.Contact.get(m.author && m.author._serialized); who = (ct && (ct.name || ct.pushname)) || m.notifyName || ''; }} catch {{ who = m.notifyName || ''; }}
    }}
    rows.push({{ me: !!m.id.fromMe, who, text: text.slice(0, 1500), t: m.t || 0 }});
  }}
  return rows.slice(-{n});
}})()"#, js(jid), js(phone))
}

fn last_received_js(jid: &str, phone: &str) -> String {
    format!(r#"(() => {{ {PAGE_LIB}
  const chat = chatOf({}, {});
  if (!chat || !chat.msgs) return {{ found: false, items: [] }};
  const msgs = chat.msgs.getModelsArray();
  const items = [];
  for (let i = msgs.length - 1; i >= 0 && items.length < 10; i--) {{
    const m = msgs[i];
    const media = ['sticker', 'image', 'ptt', 'audio'].includes(m.type) ? m.type : '';
    const text = m.type === 'sticker' ? '' : textOf(m);
    if (!text && !media) continue;
    if (m.id.fromMe) {{ if (items.length) break; continue; }}
    items.push({{ id: m.id._serialized || m.id.toString(), text: text.slice(0, 600), caption: m.type === 'image' ? String(m.caption || '').slice(0, 600) : '',
      t: m.t || 0, media, sticker: media === 'sticker', seconds: Number(m.duration) || 0 }});
  }}
  return {{ found: true, items: items.reverse() }};
}})()"#, js(jid), js(phone))
}

const MEDIA_MAX: u64 = 8 * 1024 * 1024;
/// Unread messages of every chat that would notify (not archived, not muted, no channels / status), the
/// newest 5 per chat, read from WhatsApp's memory (nothing gets marked as read). Lets Hawk see new messages
/// while WhatsApp is open on screen, when Windows gets no notification.
const UNREAD_JS: &str = r#"(() => {
  const R = window.require;
  const C = R('WAWebCollections');
  const titleOf = (chat) => String(chat.formattedTitle || chat.name || (chat.contact && (chat.contact.name || chat.contact.pushname)) || '');
  const label = { image: 'foto', video: 'vídeo', audio: 'áudio', ptt: 'áudio', document: 'documento', sticker: 'figurinha', location: 'localização', vcard: 'contato', ptv: 'vídeo' };
  const textOf = (m) => m.type === 'chat' ? String(m.body || '') : (label[m.type] ? '[' + label[m.type] + ']' + (m.caption ? ' ' + String(m.caption) : '') : '');
  const out = [];
  for (const c of C.Chat.getModelsArray()) {
    const n = c.unreadCount || 0;
    if (n <= 0 || c.archive) continue;
    const server = c.id && c.id.server;
    if (server === 'broadcast' || server === 'newsletter' || server === 'status') continue;
    const mute = c.mute;
    const exp = mute && typeof mute.expiration === 'number' ? mute.expiration : 0; // seconds; -1 = forever
    if (exp === -1 || exp * 1000 > Date.now()) continue;
    const title = titleOf(c);
    if (!title || !c.msgs) continue;
    const msgs = c.msgs.getModelsArray().filter((m) => !m.id.fromMe && textOf(m)).slice(-Math.min(n, 5));
    for (const m of msgs) {
      let body = textOf(m).slice(0, 2000);
      if (c.isGroup) {
        let who = m.notifyName || '';
        try { const ct = C.Contact.get(m.author && m.author._serialized); who = (ct && (ct.name || ct.pushname)) || who; } catch {}
        if (who) body = who + ': ' + body;
      }
      out.push({ mid: m.id._serialized || String(m.id), time: (m.t || 0) * 1000, title, body });
    }
  }
  return out.slice(-50);
})()"#;

fn media_js(id: &str) -> String {
    format!(r#"(async () => {{
  const R = window.require;
  const Msg = R('WAWebCollections').Msg;
  const want = {};
  const idOf = (x) => (x.id && (x.id._serialized || x.id.toString())) || '';
  let m = null;
  try {{ m = Msg.get(want); }} catch {{ m = null; }}
  if (!m) m = Msg.getModelsArray().find((x) => idOf(x) === want) || null;
  const KINDS = {{ sticker: 'image/webp', image: 'image/jpeg', ptt: 'audio/ogg', audio: 'audio/mpeg' }};
  if (!m || !KINDS[m.type] || !m.directPath || !m.mediaKey || (m.size && m.size > {MEDIA_MAX})) return null;
  const mime = m.type === 'sticker' ? 'image/webp' : (String(m.mimetype || '').split(';')[0].trim() || KINDS[m.type]);
  const noop = new Proxy(function () {{}}, {{ get: (t, k) => (k === 'then' ? undefined : noop), apply: () => noop }});
  let buf = null;
  try {{
    buf = await R('WAWebDownloadManager').downloadManager.downloadAndMaybeDecrypt({{
      directPath: m.directPath, encFilehash: m.encFilehash, filehash: m.filehash, mediaKey: m.mediaKey,
      mediaKeyTimestamp: m.mediaKeyTimestamp, type: m.type, mimetype: m.mimetype || mime,
      signal: new AbortController().signal, downloadQpl: noop,
    }});
  }} catch {{ return null; }}
  if (!buf || buf.byteLength > {MEDIA_MAX}) return null;
  return await new Promise((ok) => {{
    const r = new FileReader();
    r.onload = () => ok(String(r.result).replace(/^data:[^;]*/, 'data:' + mime));
    r.onerror = () => ok(null);
    r.readAsDataURL(new Blob([buf]));
  }});
}})()"#, js(id))
}

fn directory_js() -> String {
    format!(r#"(() => {{ {PAGE_LIB}
  const people = [];
  const seen = new Set();
  for (const ct of C.Contact.getModelsArray()) {{
    if (!ct.isAddressBookContact || !ct.name) continue;
    const id = ct.id;
    let phone = id.server === 'c.us' ? id.user : null;
    if (!phone && ct.phoneNumber) phone = String(ct.phoneNumber.user || ct.phoneNumber).replace(/@.*/, '');
    if (!phone || !/^\d{{8,15}}$/.test(phone) || seen.has(phone)) continue;
    seen.add(phone);
    people.push({{ jid: phone + '@c.us', name: String(ct.name), phone, isGroup: false, t: 0 }});
  }}
  const recent = C.Chat.getModelsArray()
    .filter((c) => !c.archive && c.id.server !== 'broadcast' && c.id.server !== 'newsletter')
    .sort((a, b) => (b.t || 0) - (a.t || 0))
    .slice(0, 40)
    .map((c) => ({{ jid: c.id._serialized, name: titleOf(c), phone: c.isGroup ? null : phoneOf(c), isGroup: !!c.isGroup, t: c.t || 0 }}))
    .filter((x) => x.name);
  return {{ people, recent }};
}})()"#)
}

fn open_chat_js(jid: &str, phone: &str) -> String {
    let wid = if jid.is_empty() { format!("{phone}@c.us") } else { jid.to_string() };
    format!(r#"(async () => {{
  const R = window.require;
  const W = R('WAWebWidFactory');
  const wid = W.createWid({});
  const res = await R('WAWebFindChatAction').findOrCreateLatestChat(wid);
  const chat = res && (res.chat || res);
  if (!chat || !chat.id) return null;
  const Cmd = R('WAWebCmd').Cmd;
  try {{ await Cmd.openChatBottom({{ chat }}); }} catch {{ await Cmd.openChatBottom(chat); }}
  return chat.id._serialized;
}})()"#, js(&wid))
}

const COMPOSER: &str = r#"#main footer [contenteditable="true"][role="textbox"]"#;
fn active_is(jid: &str) -> String {
    format!(r#"(() => {{
  const C = window.require('WAWebCollections');
  const a = C.Chat.getModelsArray().find((c) => c.active);
  return !!(a && a.id._serialized === {} && document.querySelector({}));
}})()"#, js(jid), js(COMPOSER))
}
const ACTIVE_JS: &str = r#"(() => {
  const a = window.require('WAWebCollections').Chat.getModelsArray().find((c) => c.active);
  return a ? a.id._serialized : '';
})()"#;
/// Leaves the chat Hawk opened to send: while a chat stays open in WhatsApp, what arrives in it counts as
/// seen and never reaches Hawk as new. back = the chat that was open before (the user was in it): reopened.
fn leave_chat_js(back: &str) -> String {
    format!(r#"(async () => {{
  const R = window.require;
  const C = R('WAWebCollections');
  const Cmd = R('WAWebCmd').Cmd;
  const back = {};
  const prev = back ? C.Chat.get(back) : null;
  if (prev) {{ try {{ await Cmd.openChatBottom({{ chat: prev }}); }} catch {{ try {{ await Cmd.openChatBottom(prev); }} catch {{}} }} return 'back'; }}
  const a = C.Chat.getModelsArray().find((c) => c.active);
  if (!a) return 'none';
  if (typeof Cmd.closeChat === 'function') {{ try {{ await Cmd.closeChat(a); }} catch {{}} }}
  const isOpen = () => C.Chat.getModelsArray().some((c) => c.active);
  for (let i = 0; i < 20 && isOpen(); i++) await new Promise((r) => setTimeout(r, 100)); // it closes a moment later
  return isOpen() ? 'open' : 'closed';
}})()"#, js(back))
}
/// after a send (sent or not): back to how WhatsApp was. Escape (WhatsApp's own "close chat") if the
/// close command did not do it.
fn leave_chat(target: &str, before: &str) {
    let back = if before.is_empty() || before == target { "" } else { before };
    let r = evaluate(&leave_chat_js(back), 10000).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
    if r == "open" || r.is_empty() {
        let _ = key(json!({ "key": "Escape", "code": "Escape", "windowsVirtualKeyCode": 27 }), 0);
    }
}

fn composer_text() -> String { format!("(() => {{ const b = document.querySelector({}); return b ? b.innerText : null; }})()", js(COMPOSER)) }
fn focus_composer() -> String {
    format!("(() => {{ const b = document.querySelector({}); if (!b) return false; b.focus(); return document.activeElement === b || b.contains(document.activeElement); }})()", js(COMPOSER))
}
fn my_msgs_js(jid: &str) -> String {
    format!(r#"(() => {{
  const chat = window.require('WAWebCollections').Chat.get({});
  return chat ? chat.msgs.getModelsArray().filter((m) => m.id.fromMe).slice(-5).map((m) => ({{ id: m.id.id, body: String(m.body || '') }})) : [];
}})()"#, js(jid))
}

fn norm(s: &str) -> String {
    let s = s.replace('\r', "");
    let mut out = String::new();
    let mut prev_space = false;
    let mut prev_nl = false;
    for c in s.chars() {
        if c == ' ' || c == '\t' || c == '\u{a0}' { if !prev_space { out.push(' '); } prev_space = true; prev_nl = false; continue; }
        if c == '\n' { if !prev_nl { out.push('\n'); } prev_nl = true; prev_space = false; continue; }
        prev_space = false; prev_nl = false; out.push(c);
    }
    out.trim().to_string()
}

// ---------- the bridge ----------

struct Bridge { ws: Option<WebSocket<TcpStream>>, next_id: u64, state: Value }
static B: Mutex<Option<Bridge>> = Mutex::new(None);
fn with<R>(f: impl FnOnce(&mut Bridge) -> R) -> R {
    let mut g = B.lock().unwrap();
    let b = g.get_or_insert_with(|| Bridge { ws: None, next_id: 0, state: json!({ "state": "closed", "missing": [], "version": "" }) });
    f(b)
}
pub fn state() -> Value { with(|b| b.state.clone()) }
fn set_state(patch: Value) {
    let changed = with(|b| {
        let mut next = b.state.clone();
        if let (Some(n), Some(p)) = (next.as_object_mut(), patch.as_object()) { for (k, v) in p { n.insert(k.clone(), v.clone()); } }
        if next == b.state { return None; }
        b.state = next.clone();
        Some(next)
    });
    if let Some(s) = changed { crate::wa_assistant::on_bridge_state(s); }
}
fn block_file() -> std::path::PathBuf { core::user_file("wa-bridge.json") }
fn block(reason: &str) {
    core::log_launch(&format!("whatsapp: blocked: {reason}"));
    let version = state().get("version").cloned().unwrap_or(Value::Null);
    let _ = std::fs::write(block_file(), json!({ "rev": BRIDGE_REV, "version": version, "reason": reason, "at": core::now_ms() }).to_string());
    set_state(json!({ "state": "broken", "reason": reason }));
}
fn blocked(version: &str) -> Option<Value> {
    let b: Value = serde_json::from_str(&std::fs::read_to_string(block_file()).ok()?).ok()?;
    (b.get("rev").and_then(Value::as_i64) == Some(BRIDGE_REV) && b.get("version").and_then(Value::as_str) == Some(version)).then_some(b)
}

fn get_json(path: &str) -> Option<Value> {
    let addr = format!("127.0.0.1:{PORT}").parse().ok()?;
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_millis(1500)).ok()?;
    let _ = s.set_read_timeout(Some(Duration::from_millis(1500)));
    s.write_all(format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{PORT}\r\nConnection: close\r\n\r\n").as_bytes()).ok()?;
    let mut buf = Vec::new();
    let _ = s.read_to_end(&mut buf);
    let text = String::from_utf8_lossy(&buf);
    let body = text.split_once("\r\n\r\n")?.1;
    serde_json::from_str(body).ok()
}

fn is_running() -> bool {
    std::process::Command::new("tasklist").args(["/FI", "IMAGENAME eq WhatsApp.Root.exe", "/NH"]).creation_flags(NO_WINDOW)
        .output().map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase().contains("whatsapp.root.exe")).unwrap_or(false)
}

fn connect() -> bool {
    if with(|b| b.ws.is_some()) { return true; }
    let Some(Value::Array(list)) = get_json("/json/list") else { return false };
    let Some(url) = list.iter().find(|t| t.get("type").and_then(Value::as_str) == Some("page")
        && t.get("url").and_then(Value::as_str).map_or(false, |u| u.starts_with("https://web.whatsapp.com")))
        .and_then(|t| t.get("webSocketDebuggerUrl").and_then(Value::as_str)).map(String::from) else { return false };
    let Ok(stream) = TcpStream::connect(("127.0.0.1", PORT)) else { return false };
    // Every DevTools call is a small message; without this Windows holds each one back ~200 ms waiting to
    // batch it, and a send (dozens of calls) or opening the window (several reads) gets slow.
    let _ = stream.set_nodelay(true);
    match tungstenite::client(url.as_str(), stream) {
        Ok((ws, _)) => {
            with(|b| b.ws = Some(ws));
            wake();
            true
        }
        Err(_) => false,
    }
}
/// WhatsApp minimized for a while: Chromium may freeze its page, and then opening a chat and sending stall.
/// This unfreezes it (nothing changes on screen; no focus faked, so nothing gets marked as read).
fn wake() {
    let _ = call("Page.setWebLifecycleState", json!({ "state": "active" }), 3000);
}

fn drop_ws() { with(|b| { if let Some(mut ws) = b.ws.take() { let _ = ws.close(None); } }); }

/// one DevTools call; the socket is used by one call at a time (the lock is held until its answer)
fn call(method: &str, params: Value, timeout_ms: u64) -> Result<Value, String> {
    let mut g = B.lock().unwrap();
    let b = g.as_mut().ok_or("sem conexão com o WhatsApp")?;
    b.next_id += 1;
    let id = b.next_id;
    let ws = b.ws.as_mut().ok_or("sem conexão com o WhatsApp")?;
    let _ = ws.get_mut().set_read_timeout(Some(Duration::from_millis(timeout_ms)));
    if ws.send(Message::text(json!({ "id": id, "method": method, "params": params }).to_string())).is_err() {
        b.ws = None;
        return Err("sem conexão com o WhatsApp".into());
    }
    loop {
        match ws.read() {
            Ok(Message::Text(t)) => {
                let Ok(j) = serde_json::from_str::<Value>(t.as_str()) else { continue };
                if j.get("id").and_then(Value::as_u64) != Some(id) { continue; }
                if let Some(e) = j.get("error") { return Err(e.get("message").and_then(Value::as_str).unwrap_or("erro").to_string()); }
                return Ok(j.get("result").cloned().unwrap_or(Value::Null));
            }
            Ok(_) => continue,
            Err(tungstenite::Error::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut => {
                return Err("o WhatsApp não respondeu".into());
            }
            Err(_) => { b.ws = None; return Err("sem conexão com o WhatsApp".into()); }
        }
    }
}
fn evaluate(expr: &str, timeout_ms: u64) -> Result<Value, String> {
    let r = call("Runtime.evaluate", json!({ "expression": expr, "returnByValue": true, "awaitPromise": true }), timeout_ms)?;
    if let Some(ex) = r.get("exceptionDetails") {
        return Err(ex.pointer("/exception/description").and_then(Value::as_str).unwrap_or("erro no WhatsApp").to_string());
    }
    Ok(r.pointer("/result/value").cloned().unwrap_or(Value::Null))
}
fn key(k: Value, modifiers: i64) -> Result<(), String> {
    let mut down = k.clone();
    down["type"] = "keyDown".into();
    if modifiers != 0 { down["modifiers"] = modifiers.into(); }
    call("Input.dispatchKeyEvent", down, 15000)?;
    let mut up = k;
    up["type"] = "keyUp".into();
    if modifiers != 0 { up["modifiers"] = modifiers.into(); }
    call("Input.dispatchKeyEvent", up, 15000).map(|_| ())
}
fn enter() -> Value { json!({ "key": "Enter", "code": "Enter", "windowsVirtualKeyCode": 13 }) }
/// Enter as a real keyboard makes it: with the "\r" text the page also gets keypress (WhatsApp 2.3000.x stopped
/// sending on a bare keydown)
fn enter_send() -> Value { json!({ "key": "Enter", "code": "Enter", "windowsVirtualKeyCode": 13, "text": "\r", "unmodifiedText": "\r" }) }
/// the composer's own send button (shown while there is text), clicked when Enter did not send
fn click_send_js() -> String {
    format!(r#"(() => {{
  const b = document.querySelector('#main footer button[aria-label="Enviar"], #main footer button[aria-label="Send"], #main footer [data-icon="send"], #main footer [data-icon="wds-ic-send-filled"]');
  const btn = b && (b.closest('button, [role="button"]') || b);
  if (!btn || !document.querySelector({})) return false;
  btn.click();
  return true;
}})()"#, js(COMPOSER))
}
fn clear_box() {
    let _ = key(json!({ "key": "a", "code": "KeyA", "windowsVirtualKeyCode": 65 }), 2);
    let _ = key(json!({ "key": "Backspace", "code": "Backspace", "windowsVirtualKeyCode": 8 }), 0);
}

/// Where things stand: closed / noport (opened without Hawk) / loggedout / broken / ok
pub fn refresh() -> Value {
    if get_json("/json/version").is_none() {
        drop_ws();
        set_state(json!({ "state": if is_running() { "noport" } else { "closed" }, "missing": [] }));
        return state();
    }
    if !connect() { set_state(json!({ "state": "loggedout", "missing": [] })); return state(); }
    let c = match evaluate(CHECK_JS, 8000) {
        Ok(c) => c,
        Err(e) => { set_state(json!({ "state": "loggedout", "missing": [], "detail": e })); return state(); }
    };
    let version = c.get("version").and_then(Value::as_str).unwrap_or("").to_string();
    let missing: Vec<String> = c.get("missing").and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
    if !missing.is_empty() { set_state(json!({ "version": version })); block(&format!("WhatsApp mudou: {}", missing.join(", "))); return state(); }
    if let Some(b) = blocked(&version) {
        set_state(json!({ "state": "broken", "version": version, "reason": b.get("reason").cloned().unwrap_or(Value::Null), "missing": [] }));
        return state();
    }
    let logged = c.get("loggedIn").and_then(Value::as_bool).unwrap_or(false);
    set_state(json!({ "state": if logged { "ok" } else { "loggedout" }, "version": version, "missing": [], "reason": "" }));
    state()
}
/// "ok" and still connected: no new check (the 15 s refresh keeps the state current)
pub fn ready() -> bool {
    if state().get("state").and_then(Value::as_str) == Some("ok") && with(|b| b.ws.is_some()) { return true; }
    refresh().get("state").and_then(Value::as_str) == Some("ok")
}

/// Starts WhatsApp with the DevTools port (the variable lives a few seconds, only for this launch).
/// restart: closes a WhatsApp that was opened without the port first.
pub fn launch(restart: bool) -> Value {
    let pre = if restart { "Get-Process WhatsApp.Root -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep -Milliseconds 1500" } else { "" };
    let script = format!("{pre}\n[Environment]::SetEnvironmentVariable('{ENV_NAME}', '{}', 'User')\nStart-Sleep -Milliseconds 1500\n\
        try {{ Start-Process 'shell:AppsFolder\\{AUMID}'; Start-Sleep -Seconds 6 }}\nfinally {{ [Environment]::SetEnvironmentVariable('{ENV_NAME}', $null, 'User') }}", env_value());
    set_state(json!({ "state": "starting" }));
    let _ = std::process::Command::new("powershell.exe").args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &script])
        .creation_flags(NO_WINDOW).status();
    // WhatsApp takes a while to load the chats
    for _ in 0..40 {
        let s = refresh();
        let st = s.get("state").and_then(Value::as_str).unwrap_or("");
        if st == "ok" || st == "broken" { break; }
        std::thread::sleep(Duration::from_secs(1));
    }
    state()
}
/// a variable left behind by a launch that was cut short (Hawk closed mid-way)
pub fn cleanup_env() {
    let script = format!("if ([Environment]::GetEnvironmentVariable('{ENV_NAME}', 'User') -eq '{0}') {{ [Environment]::SetEnvironmentVariable('{ENV_NAME}', $null, 'User') }}", env_value());
    let _ = std::process::Command::new("powershell.exe").args(["-NoProfile", "-Command", &script]).creation_flags(NO_WINDOW).spawn();
}
pub fn close() { drop_ws(); }

pub fn find_chat(title: &str) -> Option<Value> { if !ready() { return None; } evaluate(&find_chat_js(title), 15000).ok().filter(|v| !v.is_null()) }
pub fn last_messages(jid: &str, n: u32, phone: &str) -> Option<Value> { if !ready() { return None; } evaluate(&last_messages_js(jid, phone, n), 15000).ok() }
pub fn last_received(jid: &str, phone: &str) -> Option<Value> { if !ready() { return None; } evaluate(&last_received_js(jid, phone), 15000).ok() }
/// Whether WhatsApp's window is on screen (not minimized, not closed to the background), read from Windows
/// without touching the page. While it is not, Hawk leaves the page alone (no periodic reads): WhatsApp
/// suspends its page then, and reads poking it were the suspected cause of WhatsApp coming back blank after
/// being minimized. Nothing is lost: while hidden, WhatsApp shows Windows notifications, which Hawk reads.
pub fn window_shown() -> bool { whatsapp_window(false) }
/// Whether WhatsApp has a window open at all, on screen or minimized. A WhatsApp that only runs hidden in the
/// background (it does that even with "start with Windows" off) has none: Hawk must not restart it then,
/// because restarting opens its window.
pub fn window_open() -> bool { whatsapp_window(true) }

fn whatsapp_window(include_minimized: bool) -> bool {
    use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM};
    use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetClassNameW, GetWindowThreadProcessId, IsIconic, IsWindowVisible};
    struct Search { found: bool, include_minimized: bool }
    unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> BOOL {
        let search = &mut *(lp.0 as *mut Search);
        let found = &mut search.found;
        let mut cls = [0u16; 64];
        let n = GetClassNameW(h, &mut cls) as usize;
        if String::from_utf16_lossy(&cls[..n]) != "WinUIDesktopWin32WindowClass" || !IsWindowVisible(h).as_bool()
            || (!search.include_minimized && IsIconic(h).as_bool()) {
            return BOOL(1);
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            let mut buf = [0u16; 520];
            let mut len = buf.len() as u32;
            if QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut len).is_ok()
                && String::from_utf16_lossy(&buf[..len as usize]).to_lowercase().ends_with("whatsapp.root.exe") {
                *found = true;
            }
            let _ = CloseHandle(p);
        }
        BOOL(if *found { 0 } else { 1 })
    }
    let mut search = Search { found: false, include_minimized };
    unsafe { let _ = EnumWindows(Some(each), LPARAM(&mut search as *mut Search as isize)); }
    search.found
}

/// connected and working right now (no check is made: the 15 s refresh keeps this current)
pub fn live() -> bool { state().get("state").and_then(Value::as_str) == Some("ok") && with(|b| b.ws.is_some()) }
pub fn unread() -> Option<Value> { if !live() { return None; } evaluate(UNREAD_JS, 8000).ok().filter(Value::is_array) }
pub fn media(id: &str) -> Option<Value> { if !ready() { return None; } evaluate(&media_js(id), 30000).ok() }
pub fn directory() -> Option<Value> { if !ready() { return None; } evaluate(&directory_js(), 20000).ok() }

/// Sends text to a chat (jid) or a phone number, in the background: { ok, error }
pub fn send(jid: &str, phone: &str, text: &str) -> Value {
    let msg = norm(text);
    if msg.is_empty() { return json!({ "ok": false, "error": "Mensagem vazia." }); }
    if !ready() { return json!({ "ok": false, "error": "O envio em segundo plano não está disponível agora." }); }
    wake();
    let before = evaluate(ACTIVE_JS, 10000).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
    let target = match evaluate(&open_chat_js(jid, phone), 20000) { Ok(Value::String(t)) => t, _ => return json!({ "ok": false, "error": "Não encontrei essa conversa no WhatsApp." }) };
    let r = send_open(&target, &msg);
    leave_chat(&target, &before);
    r
}

/// the chat is being opened in WhatsApp: type the text, press Enter, confirm it went
fn send_open(target: &str, msg: &str) -> Value {
    // minimized, WhatsApp draws the chat more slowly: wait up to 12 s
    let mut open = false;
    let t0 = std::time::Instant::now();
    while t0.elapsed() < Duration::from_secs(12) {
        open = evaluate(&active_is(&target), 15000).ok().and_then(|v| v.as_bool()).unwrap_or(false);
        if open { break; }
        std::thread::sleep(Duration::from_millis(150));
    }
    if !open { return json!({ "ok": false, "error": "O WhatsApp não abriu a conversa a tempo. Nada foi enviado." }); }
    if !evaluate(&focus_composer(), 15000).ok().and_then(|v| v.as_bool()).unwrap_or(false) {
        block("não achei o campo de mensagem");
        return json!({ "ok": false, "error": "Não achei o campo de mensagem do WhatsApp." });
    }
    clear_box(); // whatever draft was there goes away first
    for (i, line) in msg.split('\n').enumerate() {
        if i > 0 { let _ = key(enter(), 8); } // Shift+Enter: new line, not send
        if !line.is_empty() { let _ = call("Input.insertText", json!({ "text": line }), 15000); }
    }
    std::thread::sleep(Duration::from_millis(250));
    let in_box = |_: ()| norm(evaluate(&composer_text(), 15000).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default().as_str());
    if in_box(()) != msg {
        block("o texto não entrou no campo de mensagem como esperado");
        clear_box();
        return json!({ "ok": false, "error": "O texto não entrou no WhatsApp como esperado. Nada foi enviado." });
    }
    // tests: everything up to here, then the draft is cleared instead of sent
    if std::env::var("HAWK_WA_DRYRUN").as_deref() == Ok("1") { clear_box(); return json!({ "ok": true, "jid": target, "dryRun": true }); }
    let ids = |v: Value| -> Vec<(String, String)> { v.as_array().cloned().unwrap_or_default().iter()
        .map(|m| (m.get("id").and_then(Value::as_str).unwrap_or("").to_string(), m.get("body").and_then(Value::as_str).unwrap_or("").to_string())).collect() };
    let before: Vec<String> = ids(evaluate(&my_msgs_js(&target), 15000).unwrap_or(Value::Null)).into_iter().map(|x| x.0).collect();
    let _ = key(enter_send(), 0);
    let sent = |_: ()| ids(evaluate(&my_msgs_js(&target), 15000).unwrap_or(Value::Null)).iter().any(|(id, body)| !before.contains(id) && norm(body) == msg);
    let t0 = std::time::Instant::now();
    let mut clicked = false;
    while t0.elapsed() < Duration::from_secs(15) {
        std::thread::sleep(Duration::from_millis(150));
        if sent(()) { return json!({ "ok": true, "jid": target }); }
        // 2 s and the text is still in the box (so Enter did nothing): the send button, once
        if !clicked && t0.elapsed() > Duration::from_secs(2) && in_box(()) == msg {
            clicked = true;
            let _ = evaluate(&click_send_js(), 10000);
        }
    }
    // still in the box = Enter no longer sends: stop here
    if in_box(()) == msg {
        block("Enter não enviou a mensagem");
        return json!({ "ok": false, "error": "O WhatsApp não enviou a mensagem (o texto ficou no campo). Confira por lá." });
    }
    json!({ "ok": false, "error": "Não consegui confirmar o envio. Confira no WhatsApp antes de mandar de novo." })
}
