//! Desktop ChatGPT app watcher: the ChatGPT Desktop app only exists on Windows/macOS.
//! On Linux this watcher is a no-op while GPT Codex (`codex.rs`) works normally.

pub fn set(_on: bool) {}
pub fn open() -> bool { false }
