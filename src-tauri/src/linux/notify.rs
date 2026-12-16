//! Linux unavailable stubs for Windows-specific WhatsApp Desktop Store bridge/notifications.
use std::sync::mpsc::Receiver;

#[allow(dead_code)]
pub fn run(_parent: u32, lines: Receiver<Option<String>>, _emit_line: impl Fn(&str)) {
    while lines.recv().is_ok() {}
}
