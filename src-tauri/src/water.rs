//! Lembrete de Água: every N minutes (30 min, 1 h or 2 h), Hawk fills with water and asks you
//! to drink (ui/renderer/water.js). Kept in %APPDATA%\hawk\water.json, so it survives closing Hawk or restarting:
//!   every  seconds between reminders (0: off)
//!   next   unix ms of the next reminder
//!   paused "YYYY-MM-DD": "Pausar por hoje" / "Cancelar por hoje"; the next day it starts again, same interval
//!   alive  unix ms Hawk was last seen running (saved every minute)
//! No piling up: the next one counts from "Bebi água", never from when the last one was due.
//! The PC turned on again (or Hawk back after more than `AWAY_MS` closed, or waking from sleep): the count starts over
//! with the full interval, instead of going on from where the PC was turned off.
//! Events to the panel:  "water"  { every, next, paused: bool, due: bool }

use crate::core::{self, emit};
use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::Duration;

struct State { every: u64, next: i64, paused: Option<String>, due: bool, alive: i64 }
static STATE: Mutex<State> = Mutex::new(State { every: 0, next: 0, paused: None, due: false, alive: 0 });

/// away longer than this (PC off, asleep, Hawk closed): the reminder counts from zero again
const AWAY_MS: i64 = 2 * 60 * 1000;
const ALIVE_EVERY_MS: i64 = 60 * 1000;

fn file() -> std::path::PathBuf { core::user_file("water.json") }

/// today, on this PC's clock: "YYYY-MM-DD"
fn today() -> String {
    core::local_ymd()
}

fn save(s: &State) {
    let v = json!({ "every": s.every, "next": s.next, "paused": s.paused, "alive": s.alive });
    let _ = std::fs::write(file(), v.to_string());
}
fn payload(s: &State) -> Value {
    json!({ "every": s.every, "next": s.next, "paused": s.paused.is_some(), "due": s.due })
}
fn send() { let p = payload(&STATE.lock().unwrap()); emit("water", p); }
pub fn resend() { send(); }
pub fn state() -> Value { payload(&STATE.lock().unwrap()) }

static GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// at start: what was saved, then a check every second
pub fn start() {
    let gen = GEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    if let Ok(text) = std::fs::read_to_string(file()) {
        if let Ok(v) = serde_json::from_str::<Value>(&text) {
            let mut s = STATE.lock().unwrap();
            s.every = v.get("every").and_then(Value::as_u64).unwrap_or(0);
            s.next = v.get("next").and_then(Value::as_i64).unwrap_or(0);
            s.paused = v.get("paused").and_then(Value::as_str).map(String::from);
            // the first version's 10-second test, if it was left on: off (30 min is the shortest now)
            if s.every > 0 && s.every < 1800 { s.every = 0; s.paused = None; }
            // Hawk was closed past the time: it reminds as soon as it is back (not several times)
            if s.every > 0 && s.next <= 0 { s.next = core::now_ms() + s.every as i64 * 1000; }
            // the PC was off (or Hawk closed) for a while: a full interval from now, not the rest of the old one
            let alive = v.get("alive").and_then(Value::as_i64).unwrap_or(0);
            let now = core::now_ms();
            if s.every > 0 && now - alive > AWAY_MS {
                s.next = now + s.every as i64 * 1000;
                s.due = false;
            }
            s.alive = now;
            save(&s);
        }
    }
    send();
    std::thread::spawn(move || while GEN.load(std::sync::atomic::Ordering::SeqCst) == gen {
        std::thread::sleep(Duration::from_secs(1));
        if GEN.load(std::sync::atomic::Ordering::SeqCst) != gen { return; }
        let changed = {
            let mut s = STATE.lock().unwrap();
            let now = core::now_ms();
            let mut changed = false;
            // back from sleep: the ticks stopped, so the count starts over like after turning the PC on
            if now - s.alive > AWAY_MS {
                if s.every > 0 && s.paused.is_none() {
                    s.next = now + s.every as i64 * 1000;
                    s.due = false;
                    changed = true;
                }
                s.alive = now;
                save(&s);
            } else if now - s.alive >= ALIVE_EVERY_MS {
                s.alive = now;
                save(&s);
            }
            // paused on an earlier day: a new day, the reminders come back with the same interval
            if s.paused.as_deref().is_some_and(|d| d != today()) {
                s.paused = None;
                s.next = now + s.every as i64 * 1000;
                save(&s);
                changed = true;
            }
            if s.every > 0 && s.paused.is_none() && !s.due && now >= s.next {
                s.due = true;
                changed = true;
            }
            changed
        };
        if changed { send(); }
    });
}

pub fn stop() {
    GEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    {
        let mut s = STATE.lock().unwrap();
        s.due = false;
    }
    send();
}

/// a new interval (seconds): starts counting now, and a pause for today ends
pub fn set(every: u64) {
    let mut s = STATE.lock().unwrap();
    s.every = every;
    s.next = core::now_ms() + every as i64 * 1000;
    s.paused = None;
    s.due = false;
    save(&s);
    drop(s);
    send();
}
/// Desativar lembretes: off until an interval is picked again
pub fn off() {
    let mut s = STATE.lock().unwrap();
    s.every = 0;
    s.paused = None;
    s.due = false;
    save(&s);
    drop(s);
    send();
}
/// Pausar por hoje / Cancelar por hoje: nothing more today; tomorrow, the same interval again
pub fn pause_today() {
    let mut s = STATE.lock().unwrap();
    if s.every == 0 { return; }
    s.paused = Some(today());
    s.due = false;
    save(&s);
    drop(s);
    send();
}
/// Bebi água: the next one counts from now
pub fn drank() {
    let mut s = STATE.lock().unwrap();
    s.due = false;
    if s.every > 0 { s.next = core::now_ms() + s.every as i64 * 1000; }
    save(&s);
    drop(s);
    send();
}
