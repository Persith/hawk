//! Temporizador (Ctrl+Alt+P): its screen is in the panel (ui/renderer/timer-view.js); the countdown shows on the notch.
//! The end time lives here, so it keeps running with the panel closed and survives the panel reloading.
//! Events to the panel:
//!   "timer"       { end: unix ms | null, done: bool }   (done: finished and not seen yet: yellow eyes + message)
//!   "timer-show"  ()                                   (Ctrl+Alt+P: open the panel on the Temporizador)

use crate::core::{self, emit};
use serde_json::json;
use std::sync::Mutex;
use std::time::Duration;

struct State { end: Option<i64>, done: bool, gen: u64 }
static STATE: Mutex<State> = Mutex::new(State { end: None, done: false, gen: 0 });

fn send() {
    let s = STATE.lock().unwrap();
    emit("timer", json!({ "end": s.end, "done": s.done }));
}
pub fn resend() { send(); }

/// Iniciar: replaces a running one
pub fn start(seconds: u64) {
    if seconds == 0 { return; }
    let gen = {
        let mut s = STATE.lock().unwrap();
        s.gen += 1;
        s.end = Some(core::now_ms() + seconds as i64 * 1000);
        s.done = false;
        s.gen
    };
    send();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(seconds));
        {
            let mut s = STATE.lock().unwrap();
            if s.gen != gen { return; } // stopped or replaced meanwhile
            s.end = None;
            s.done = true;
        }
        send();
    });
}

/// Parar (on the Temporizador screen) and "seen" (the panel opened after it finished)
pub fn stop() {
    { let mut s = STATE.lock().unwrap(); s.gen += 1; s.end = None; s.done = false; }
    send();
}
pub fn seen() {
    let was = { let mut s = STATE.lock().unwrap(); std::mem::replace(&mut s.done, false) };
    if was { send(); }
}
