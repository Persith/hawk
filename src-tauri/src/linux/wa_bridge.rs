//! Unavailable on Linux: WhatsApp Desktop WebView2 bridge only exists on Windows.
use serde_json::{json, Value};

#[allow(dead_code)]
pub const PORT: u16 = 9555;

pub fn state() -> Value { json!({ "state": "unavailable", "missing": [] }) }
pub fn refresh() -> Value { state() }
pub fn ready() -> bool { false }
pub fn launch(_restart: bool) -> Value { json!({ "ok": false, "error": "Indisponível no Linux." }) }
pub fn cleanup_env() {}
pub fn close() {}
pub fn find_chat(_title: &str) -> Option<Value> { None }
pub fn last_messages(_jid: &str, _n: u32, _phone: &str) -> Option<Value> { None }
pub fn last_received(_jid: &str, _phone: &str) -> Option<Value> { None }
pub fn window_shown() -> bool { false }
pub fn window_open() -> bool { false }
pub fn live() -> bool { false }
#[allow(dead_code)]
pub fn unread() -> Option<Value> { None }
pub fn media(_id: &str) -> Option<Value> { None }
pub fn directory() -> Option<Value> { None }
pub fn send(_jid: &str, _phone: &str, _text: &str) -> Value {
    json!({ "ok": false, "error": "Indisponível no Linux." })
}
