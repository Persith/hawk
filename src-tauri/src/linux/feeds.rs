//! Linux eye-tracking and Antigravity transcript feed.
//! Note: global cursor position is read on X11 via `cursor_position()`; on Wayland native the
//! eyes follow pointer hover events emitted inside `ui/renderer` and rest otherwise.

use crate::core::{self, emit};
use crate::{antigravity, window};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

static LOOK_GEN: AtomicU64 = AtomicU64::new(0);
static AG_ON: AtomicBool = AtomicBool::new(false);
static AG_GEN: AtomicU64 = AtomicU64::new(0);

pub fn set_follow_mouse(on: bool) {
    let gen = LOOK_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    if !on || crate::linux::env::uses_wayland_gtk() {
        emit("look", Value::Null);
        return;
    }
    std::thread::spawn(move || {
        let mut last = String::new();
        while LOOK_GEN.load(Ordering::SeqCst) == gen {
            std::thread::sleep(Duration::from_millis(50));
            let Some(win) = window::main_window() else { continue };
            let (Ok(c), Ok(p), Ok(s)) = (core::app().cursor_position(), win.outer_position(), win.scale_factor()) else { continue };
            let (x, y) = (((c.x - p.x as f64) / s).round(), ((c.y - p.y as f64) / s).round());
            let key = format!("{x},{y}");
            if key == last { continue; }
            last = key;
            emit("look", json!({ "x": x, "y": y }));
        }
    });
}

pub fn set_antigravity(on: bool) {
    AG_ON.store(on, Ordering::SeqCst);
    let gen = AG_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    if !on { return; }
    std::thread::spawn(move || {
        antigravity::watch(|evt| emit("antigravity", evt), || AG_GEN.load(Ordering::SeqCst) == gen);
    });
}
