//! Unavailable on Linux (paired with disabled WhatsApp card).
use serde_json::Value;

#[derive(Debug)]
pub enum AskError {
    Other(String),
}

impl AskError {
    pub fn needs_reconfigure(&self) -> bool {
        false
    }

    pub fn message(&self) -> &str {
        match self {
            AskError::Other(s) => s,
        }
    }
}

impl std::fmt::Display for AskError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

pub const STYLES: &[(&str, &str, &str)] = &[
    ("natural", "Natural", ""),
    ("curta", "Curta", ""),
];

pub fn has_style(id: &str) -> bool {
    STYLES.iter().any(|s| s.0 == id)
}
pub fn test_connection() -> Value {
    serde_json::json!({ "ok": false, "error": "Indisponível no Linux." })
}
pub fn suggest_reply(_title: &str, _messages: &[Value], _style: &str) -> Result<String, AskError> {
    Err(AskError::Other("Indisponível no Linux.".into()))
}
pub fn rewrite(_text: &str, _style: &str, _title: &str, _messages: &[Value]) -> Result<String, AskError> {
    Err(AskError::Other("Indisponível no Linux.".into()))
}
