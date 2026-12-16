//! Unavailable on Linux: Windows notification listener for WhatsApp.
use serde_json::{json, Value};

pub fn inbox() -> Value { json!([]) }
pub fn items() -> Vec<Value> { Vec::new() }
pub fn set_watcher(_on: bool) {}
pub fn dismiss(_ids: &[u64]) {}
