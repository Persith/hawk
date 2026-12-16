//! WhatsApp messages received, from two places:
//! - the Windows notification center (notify.rs, in this process): what WhatsApp notified and is unread there;
//! - WhatsApp itself, through the background bridge (wa_bridge.rs), every 3 s: its unread messages. WhatsApp
//!   sends no Windows notification while its window is open on screen, so without this Hawk missed them.
//! A chat the bridge sees comes from the bridge only (no doubles). Nothing is saved. A message leaves when
//! it is read in WhatsApp, when you reply from Hawk, or when you delete it in Hawk (also cleared from Windows).
//! inbox = { status: 'off' | 'ok' | 'denied', items: [{ id, time, title (chat), body }] }, newest first.

use crate::core::{self, emit};
use crate::{wa_assistant, wa_bridge};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::Mutex;
use std::time::Duration;

struct Inbox {
    status: String,
    items: Vec<Value>,
    dismissed: HashSet<u64>,
    notified: Vec<Value>, // as the notification center has them
    unread: Vec<Value>,   // as WhatsApp has them (bridge)
}
static INBOX: Mutex<Option<Inbox>> = Mutex::new(None);
static TX: Mutex<Option<Sender<Option<String>>>> = Mutex::new(None);
static POLL_GEN: AtomicU64 = AtomicU64::new(0);
/// unread when Hawk first read WhatsApp: old, not "new messages" (the notification center still shows
/// the ones Windows notified)
static BASELINE: Mutex<Option<HashSet<String>>> = Mutex::new(None);

fn new_inbox() -> Inbox { Inbox { status: "ok".into(), items: vec![], dismissed: HashSet::new(), notified: vec![], unread: vec![] } }

pub fn inbox() -> Value {
    let g = INBOX.lock().unwrap();
    match &*g { Some(i) => json!({ "status": i.status, "items": i.items }), None => json!({ "status": "off", "items": [] }) }
}
pub fn items() -> Vec<Value> { INBOX.lock().unwrap().as_ref().map(|i| i.items.clone()).unwrap_or_default() }
fn send_inbox() { emit("wa-inbox", inbox()); }

/// items = the bridge's + the notified ones of chats the bridge does not have, minus the deleted ones
fn rebuild(ib: &mut Inbox) -> bool {
    let bridged: HashSet<String> = ib.unread.iter().filter_map(|x| x["title"].as_str().map(String::from)).collect();
    let mut all: Vec<Value> = ib.unread.clone();
    all.extend(ib.notified.iter().filter(|x| !bridged.contains(x["title"].as_str().unwrap_or(""))).cloned());
    // only ids still present stay dismissed, so this never grows
    let ids: HashSet<u64> = all.iter().chain(ib.notified.iter()).filter_map(|x| x["id"].as_u64()).collect();
    ib.dismissed.retain(|id| ids.contains(id));
    let mut items: Vec<Value> = all.into_iter().filter(|x| !ib.dismissed.contains(&x["id"].as_u64().unwrap_or(0))).collect();
    items.sort_by_key(|x| -x["time"].as_i64().unwrap_or(0));
    items.truncate(50);
    if items == ib.items { return false; }
    ib.items = items;
    true
}
fn changed() { send_inbox(); wa_assistant::on_inbox_changed(); }

/// WhatsApp's own notices (a file downloaded, "WhatsApp" itself) are not messages from a chat: they made a
/// "conversation" with no contact in Hawk. Told apart by the title only (a message's title is the chat's
/// name; its text can say anything): empty, "WhatsApp", a file name, or about a download.
fn not_a_message(title: &str, _body: &str) -> bool {
    let t = title.trim().to_lowercase();
    const WORDS: [&str; 5] = ["download", "baixad", "baixando", "salvo em", "saved to"];
    const EXT: [&str; 22] = [".pdf", ".jpg", ".jpeg", ".png", ".gif", ".webp", ".mp4", ".mov", ".doc", ".docx", ".xls", ".xlsx",
        ".ppt", ".pptx", ".zip", ".rar", ".7z", ".apk", ".mp3", ".ogg", ".opus", ".txt"];
    t.is_empty() || t == "whatsapp" || WORDS.iter().any(|w| t.contains(w)) || EXT.iter().any(|e| t.ends_with(e))
}

fn on_line(line: &str) {
    let Ok(j) = serde_json::from_str::<Value>(line) else { return };
    let s = |x: &Value, k: &str, n: usize| x.get(k).and_then(Value::as_str).unwrap_or("").chars().take(n).collect::<String>();
    let notified: Vec<Value> = j.get("items").and_then(Value::as_array).cloned().unwrap_or_default().into_iter()
        .filter(|x| x.get("id").and_then(Value::as_u64).is_some())
        .filter(|x| !not_a_message(x.get("title").and_then(Value::as_str).unwrap_or(""), x.get("body").and_then(Value::as_str).unwrap_or("")))
        .map(|x| json!({ "id": x["id"], "time": x.get("time").and_then(Value::as_i64).unwrap_or(0), "title": s(&x, "title", 120), "body": s(&x, "body", 2000) }))
        .collect();
    let status_changed = {
        let mut g = INBOX.lock().unwrap();
        let ib = g.get_or_insert_with(new_inbox);
        let status = if j.get("status").and_then(Value::as_str) == Some("denied") { "denied" } else { "ok" };
        let sc = ib.status != status;
        ib.status = status.into();
        ib.notified = notified;
        rebuild(ib) || sc
    };
    if status_changed { changed(); }
}

/// a WhatsApp message id -> a number of its own (above the notification center's ids, safe in JavaScript)
fn bridge_id(mid: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in mid.bytes() { h ^= b as u64; h = h.wrapping_mul(0x0100_0000_01b3); }
    (h & 0x0FFF_FFFF_FFFF) | (1 << 48)
}

fn poll_unread() {
    // WhatsApp minimized or closed to the background: leave its page alone and keep what was read (its
    // Windows notifications cover this time; see wa_bridge::window_shown)
    if wa_assistant::bridge_on() && wa_bridge::live() && !wa_bridge::window_shown() { return; }
    let list = if wa_assistant::bridge_on() { wa_bridge::unread() } else { None };
    let unread: Vec<Value> = match list {
        Some(Value::Array(a)) => {
            let mut base = BASELINE.lock().unwrap();
            let base = base.get_or_insert_with(|| a.iter().filter_map(|x| x["mid"].as_str().map(String::from)).collect());
            a.into_iter().filter(|x| !base.contains(x["mid"].as_str().unwrap_or("")))
                .map(|x| json!({ "id": bridge_id(x["mid"].as_str().unwrap_or("")), "time": x["time"].as_i64().unwrap_or(0),
                    "title": x["title"].as_str().unwrap_or("").chars().take(120).collect::<String>(),
                    "body": x["body"].as_str().unwrap_or("").chars().take(2000).collect::<String>() }))
                .collect()
        }
        _ => vec![], // bridge off or down: the notification center alone
    };
    let did = {
        let mut g = INBOX.lock().unwrap();
        let Some(ib) = g.as_mut() else { return };
        if ib.unread == unread { false } else { ib.unread = unread; rebuild(ib) }
    };
    if did { changed(); }
}

pub fn set_watcher(on: bool) {
    let gen = POLL_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    if !on {
        TX.lock().unwrap().take(); // the reader thread ends when its channel closes
        *INBOX.lock().unwrap() = None;
        send_inbox();
        return;
    }
    INBOX.lock().unwrap().get_or_insert_with(new_inbox);
    std::thread::spawn(move || {
        while POLL_GEN.load(Ordering::SeqCst) == gen {
            std::thread::sleep(Duration::from_secs(3));
            if POLL_GEN.load(Ordering::SeqCst) == gen { poll_unread(); }
        }
    });
    if TX.lock().unwrap().is_some() { return; }
    let (tx, rx) = channel();
    *TX.lock().unwrap() = Some(tx);
    std::thread::spawn(move || {
        unsafe { let _ = windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED); }
        crate::notify::run(0, rx, on_line);
        core::log_launch("whatsapp: notification reader stopped");
    });
}

/// replied to or deleted in Hawk: out of the list now, and out of the Windows notification center
pub fn dismiss(ids: &[u64]) {
    let gone: Vec<u64> = {
        let mut g = INBOX.lock().unwrap();
        let Some(ib) = g.as_mut() else { return };
        let gone: Vec<u64> = ids.iter().copied().filter(|id| ib.items.iter().any(|m| m["id"].as_u64() == Some(*id))).collect();
        for id in &gone { ib.dismissed.insert(*id); }
        rebuild(ib);
        gone
    };
    if gone.is_empty() { return; }
    if let Some(tx) = TX.lock().unwrap().as_ref() { for id in &gone { if *id < (1 << 48) { let _ = tx.send(Some(format!("remove {id}"))); } } }
    changed();
}
