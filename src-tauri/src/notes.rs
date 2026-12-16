//! Notas e A Fazer: up to 8 paper notes (a reminder or a checklist), each its own small always-on-top window
//! stuck to the right edge of a screen, or put away ("Guardar no Hawk"): then it is a tiny paper pinned on the
//! notch's left side (drawn by the panel, ui/renderer/notes-pins.js) and has no window.
//!   ui/notes/new.html   the centred window that creates one (Lembrete / A Fazer)
//!   ui/notes/note.html  a note on the edge: mini (a rolled paper tip with a ←) or open (its content, buttons)
//!   ui/notes/pick.html  more than one pinned: the centred window to bring one (or all) back
//! Each edge note's window is exactly its size, so nothing around it catches the mouse. The notes on one screen
//! are stacked from the top, in their order, never overlapping; dragging one moves it to another screen's right
//! edge or to another place in the stack. A screen with up to 4 notes lets all of them be open; with more (5 to 8)
//! at most 3 are open at once there (opening a 4th rolls up the one open the longest), so the rolled ones still fit. All kept in %APPDATA%\hawk\notes.json (only "Excluir" removes one).
//! Events: "notes" [ all notes ] (every window)

use crate::core::{self, emit};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

pub const MAX: usize = 8;
/// a screen with more notes than this keeps at most OPEN_IF_CROWDED of them open
const ROOMY: usize = 4;
const OPEN_IF_CROWDED: usize = 3;
const COLORS: [&str; 4] = ["#85A4E6", "#D8B006", "#23B089", "#d3b9d4"];
const MINI: (f64, f64) = (24.0, 30.0); // about the size of its ← arrow
const DEFAULT_W: f64 = 290.0;
const MIN_W: f64 = 220.0;
const MAX_W: f64 = 640.0;
/// the first note this far from the screen's top: below the minimise / maximise / close buttons of a maximised
/// window; and never closer than BOTTOM to the taskbar
const TOP: f64 = 40.0;
const BOTTOM: f64 = 12.0;
const GAP: f64 = 8.0;

static NOTES: Mutex<Vec<Value>> = Mutex::new(Vec::new());
/// each edge note's current window size (logical px)
static SIZES: Mutex<Vec<(String, f64, f64)>> = Mutex::new(Vec::new());
static DRAGGING: AtomicBool = AtomicBool::new(false);
/// the open edge notes, the one opened longest ago first
static OPENED: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn file() -> std::path::PathBuf { core::user_file("notes.json") }
fn label(id: &str) -> String { format!("note-{id}") }
fn str_of<'a>(n: &'a Value, k: &str) -> &'a str { n.get(k).and_then(Value::as_str).unwrap_or("") }

pub fn load() {
    let list = std::fs::read_to_string(file()).ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.as_array().cloned()).unwrap_or_default();
    *NOTES.lock().unwrap() = list.into_iter().take(MAX).collect();
}
fn save_and_send() {
    let list = NOTES.lock().unwrap().clone();
    let _ = std::fs::write(file(), Value::Array(list.clone()).to_string());
    emit("notes", Value::Array(list));
}
pub fn state() -> Value {
    let list = NOTES.lock().unwrap().clone();
    json!({ "notes": list, "full": list.len() >= MAX, "max": MAX })
}
pub fn get(id: &str) -> Value {
    NOTES.lock().unwrap().iter().find(|n| str_of(n, "id") == id).cloned().unwrap_or(Value::Null)
}

// ---------------------------------------------------------------- windows

fn monitor_named(name: &str) -> Option<tauri::Monitor> {
    let app = core::app();
    app.available_monitors().ok()?.into_iter().find(|m| m.name().map_or(false, |n| n == name))
        .or_else(|| app.primary_monitor().ok().flatten())
}
fn primary_name() -> String {
    core::app().primary_monitor().ok().flatten().and_then(|m| m.name().cloned()).unwrap_or_default()
}

fn max_width_for_monitor(m: &tauri::Monitor) -> f64 {
    let wa = crate::window::work_area(m);
    ((wa.w / wa.scale) * 0.45).floor().min(MAX_W).max(MIN_W)
}
fn max_width(id: &str) -> f64 {
    let mon = monitor_of(id);
    monitor_named(&mon).map(|m| max_width_for_monitor(&m)).unwrap_or(MAX_W)
}
fn saved_width(id: &str) -> f64 {
    let raw = NOTES.lock().unwrap().iter().find(|n| str_of(n, "id") == id)
        .and_then(|n| n["w"].as_f64()).unwrap_or(DEFAULT_W);
    raw.clamp(MIN_W, max_width(id))
}

fn size_of(id: &str, open: bool) -> (f64, f64) {
    if !open { return MINI; }
    let mw = max_width(id);
    SIZES.lock().unwrap().iter().find(|(i, _, _)| i == id)
        .map(|(_, w, h)| (w.clamp(MIN_W, mw), *h))
        .unwrap_or_else(|| (saved_width(id), 220.0))
}

/// a window glides to (x, y) in ~0.18 s
fn glide(w: WebviewWindow, x: i32, y: i32) {
    std::thread::spawn(move || {
        let Ok(from) = w.outer_position() else { let _ = w.set_position(PhysicalPosition::new(x, y)); return };
        if (from.x - x).abs() + (from.y - y).abs() < 2 { let _ = w.set_position(PhysicalPosition::new(x, y)); return; }
        for i in 1..=12 {
            let t = i as f64 / 12.0;
            let e = 1.0 - (1.0 - t).powi(3);
            let px = from.x as f64 + (x - from.x) as f64 * e;
            let py = from.y as f64 + (y - from.y) as f64 * e;
            let _ = w.set_position(PhysicalPosition::new(px as i32, py as i32));
            std::thread::sleep(Duration::from_millis(15));
        }
        let _ = w.set_position(PhysicalPosition::new(x, y));
    });
}

/// every edge note in place: per screen, stacked from the top by their order, flush with the right edge
fn layout() { place_all(true) }
/// `animate`: the notes glide to their places (false while a note's edge is being dragged)
fn place_all(animate: bool) {
    if DRAGGING.load(Ordering::SeqCst) { return; }
    fit_columns();
    let list = NOTES.lock().unwrap().clone();
    let mut edge: Vec<&Value> = list.iter().filter(|n| str_of(n, "place") == "edge").collect();
    edge.sort_by(|a, b| a["order"].as_f64().unwrap_or(0.0).partial_cmp(&b["order"].as_f64().unwrap_or(0.0)).unwrap());
    let mut used: Vec<(String, f64)> = Vec::new(); // monitor name -> next free y (physical)
    for n in edge {
        let id = str_of(n, "id");
        let Some(w) = core::app().get_webview_window(&label(id)) else { continue };
        let mon_name = str_of(n, "monitor").to_string();
        let Some(m) = monitor_named(&mon_name) else { continue };
        let wa = crate::window::work_area(&m);
        let is_open = n["open"].as_bool().unwrap_or(false);
        let (mut lw, lh) = size_of(id, is_open);
        if is_open { lw = lw.clamp(MIN_W, max_width_for_monitor(&m)); }
        let (pw, ph) = (lw * wa.scale, lh * wa.scale);
        let key = m.name().cloned().unwrap_or_default();
        let y = match used.iter_mut().find(|(k, _)| *k == key) {
            Some((_, y)) => { let v = *y; *y += ph + GAP * wa.scale; v }
            None => { let v = wa.y + TOP * wa.scale; used.push((key, v + ph + GAP * wa.scale)); v }
        };
        let _ = w.set_size(tauri::PhysicalSize::new(pw.round() as u32, ph.round() as u32));
        #[cfg(target_os = "linux")]
        {
            let w2 = w.clone();
            let is_layer = crate::window::on_main(move || crate::linux::layer_shell::is_layer_window(&w2)).unwrap_or(false);
            if is_layer {
                let margin_top = ((y - wa.y) / wa.scale).max(0.0).round() as i32;
                let w3 = w.clone();
                let _ = w.run_on_main_thread(move || {
                    crate::linux::layer_shell::init_right_note(&w3, margin_top);
                });
                continue;
            }
        }
        let (x, y) = ((wa.x + wa.w - pw).round() as i32, y.round() as i32);
        if animate { glide(w, x, y); } else { let _ = w.set_position(PhysicalPosition::new(x, y)); }
    }
}

/// a note's window on the right edge (made if needed); `from`: where it appears first (it then glides in)
fn show(id: &str, from: Option<(i32, i32)>) {
    let app = core::app();
    if app.get_webview_window(&label(id)).is_some() { layout(); return; }
    let built = WebviewWindowBuilder::new(app, label(id), WebviewUrl::App(format!("notes/note.html?id={id}").into()))
        .title("Hawk · Nota").inner_size(MINI.0, MINI.1).decorations(false).transparent(true).shadow(false)
        .resizable(false).always_on_top(true).skip_taskbar(true).focused(false).visible(false).build();
    match built {
        Ok(w) => {
            crate::window::strip_frame(&w, false);
            #[cfg(target_os = "linux")]
            let is_layer = if crate::linux::env::uses_wayland_gtk() && crate::linux::layer_shell::is_supported() {
                let w2 = w.clone();
                crate::window::on_main(move || {
                    let ok = crate::linux::layer_shell::init_right_note(&w2, TOP as i32);
                    let _ = w2.show();
                    ok
                })
                .unwrap_or(false)
            } else {
                false
            };
            #[cfg(not(target_os = "linux"))]
            let is_layer = false;
            if !is_layer {
                if let Some((x, y)) = from { let _ = w.set_position(PhysicalPosition::new(x, y)); }
                let _ = w.show();
            }
            if crate::window::is_game_hidden() {
                crate::window::apply_game_hidden_to(&w);
            }
            layout();
        }
        Err(e) => core::log_launch(&format!("note window: {e}")),
    }
}
fn close(id: &str) {
    if let Some(w) = core::app().get_webview_window(&label(id)) { let _ = w.close(); }
    SIZES.lock().unwrap().retain(|(i, _, _)| i != id);
}

/// at start: every edge note back on its screen's edge
pub fn start() {
    load();
    let list = NOTES.lock().unwrap().clone();
    emit("notes", Value::Array(list));
    let ids: Vec<String> = NOTES.lock().unwrap().iter().filter(|n| str_of(n, "place") == "edge")
        .map(|n| str_of(n, "id").to_string()).collect();
    // after the panel's own page has started, one at a time: a note window made while WebView2 is still
    // starting the panel's came up blank
    std::thread::sleep(Duration::from_millis(2500));
    for id in ids {
        if !crate::services::is_on("notes") { return; }
        // they start rolled up
        if let Some(n) = NOTES.lock().unwrap().iter_mut().find(|n| str_of(n, "id") == id) { n["open"] = json!(false); }
        show(&id, None);
        std::thread::sleep(Duration::from_millis(400));
    }
}

pub fn stop() {
    close_window("notes-new");
    close_window("notes-pick");
    let ids: Vec<String> = NOTES.lock().unwrap().iter().map(|n| str_of(n, "id").to_string()).collect();
    for id in ids { close(&id); }
    OPENED.lock().unwrap().clear();
    emit("notes", Value::Array(Vec::new()));
}

/// a centred always-on-top window of the notes (new / pick)
fn centred(label: &str, page: &str, w: f64, h: f64) {
    let app = core::app();
    if let Some(win) = app.get_webview_window(label) { let _ = win.show(); crate::window::take_focus(&win); return; }
    let built = WebviewWindowBuilder::new(app, label, WebviewUrl::App(page.into()))
        .title("Hawk · Notas").inner_size(w, h).center().decorations(false).transparent(true).shadow(false)
        .resizable(false).always_on_top(true).skip_taskbar(true).build();
    match built {
        Ok(win) => { crate::window::strip_frame(&win, false); crate::window::take_focus(&win); }
        Err(e) => core::log_launch(&format!("notes window: {e}")),
    }
}
pub fn open_new(kind: &str) {
    let clean = match kind {
        "todo" => "todo",
        "lembrete" => "lembrete",
        _ => "",
    };
    let page = if clean.is_empty() {
        "notes/new.html".to_string()
    } else {
        format!("notes/new.html?kind={clean}")
    };
    if let Some(win) = core::app().get_webview_window("notes-new") {
        let target = if clean.is_empty() { "new.html".to_string() } else { format!("new.html?kind={clean}") };
        let _ = win.eval(&format!("location.replace('{target}')"));
        let _ = win.show();
        crate::window::take_focus(&win);
        return;
    }
    centred("notes-new", &page, 400.0, 470.0);
}
pub fn open_pick() { centred("notes-pick", "notes/pick.html", 460.0, 380.0); }
pub fn close_window(label: &str) {
    if let Some(w) = core::app().get_webview_window(label) { let _ = w.close(); }
}

/// Open note windows that normally stay always on top.
pub fn always_on_top_windows() -> Vec<WebviewWindow> {
    core::app()
        .webview_windows()
        .into_iter()
        .filter(|(lbl, w)| {
            (lbl == "notes-new" || lbl == "notes-pick" || lbl.starts_with("note-"))
                && w.is_visible().unwrap_or(false)
        })
        .map(|(_, w)| w)
        .collect()
}

// ---------------------------------------------------------------- actions

/// "Salvar": a new note (the first free colour), rolled up, gliding from the centre to the right edge
pub fn create(kind: &str, text: &str, items: &Value) -> Value {
    let kind = if kind == "todo" { "todo" } else { "lembrete" };
    let text = text.trim().chars().take(4000).collect::<String>();
    let items: Vec<Value> = items.as_array().cloned().unwrap_or_default().into_iter()
        .filter_map(|i| i.as_str().map(|s| s.trim().chars().take(200).collect::<String>()))
        .filter(|s| !s.is_empty()).take(30).map(|t| json!({ "t": t, "done": false })).collect();
    if kind == "lembrete" && text.is_empty() { return json!({ "ok": false, "error": "Escreva o lembrete." }); }
    if kind == "todo" && items.is_empty() { return json!({ "ok": false, "error": "Crie pelo menos 1 item." }); }
    let from = core::app().get_webview_window("notes-new").and_then(|w| {
        let p = w.outer_position().ok()?;
        let s = w.outer_size().ok()?;
        Some((p.x + s.width as i32 / 2 - 21, p.y + s.height as i32 / 2 - 42))
    });
    let monitor = core::app().get_webview_window("notes-new").and_then(|w| w.current_monitor().ok().flatten())
        .and_then(|m| m.name().cloned()).unwrap_or_else(primary_name);
    let id = {
        let mut list = NOTES.lock().unwrap();
        if list.len() >= MAX { return json!({ "ok": false, "full": true }); }
        // the least used colour (the 4 repeat in order past 4 notes), never the one of the note just above it
        let above = list.iter().filter(|n| str_of(n, "place") == "edge" && str_of(n, "monitor") == monitor)
            .max_by(|a, b| a["order"].as_f64().unwrap_or(0.0).partial_cmp(&b["order"].as_f64().unwrap_or(0.0)).unwrap())
            .map(|n| str_of(n, "color").to_ascii_lowercase()).unwrap_or_default();
        let used = |c: &str| list.iter().filter(|n| str_of(n, "color").eq_ignore_ascii_case(c)).count();
        let color = COLORS.iter().filter(|c| c.to_ascii_lowercase() != above).min_by_key(|c| used(c)).copied().unwrap_or(COLORS[0]);
        let order = list.iter().filter_map(|n| n["order"].as_f64()).fold(0.0, f64::max) + 1.0;
        let id = core::now_ms().to_string();
        list.push(json!({ "id": id, "kind": kind, "text": text, "items": items, "color": color,
            "place": "edge", "monitor": monitor, "order": order, "open": false }));
        id
    };
    save_and_send();
    close_window("notes-new");
    show(&id, from);
    crowd(&monitor, None);
    json!({ "ok": true, "id": id })
}

/// the checklist's boxes (and nothing else: the content is set when created)
pub fn update(id: &str, items: &Value) {
    {
        let mut list = NOTES.lock().unwrap();
        let Some(n) = list.iter_mut().find(|n| str_of(n, "id") == id) else { return };
        if let (Some(new), Some(old)) = (items.as_array(), n["items"].as_array_mut()) {
            for (o, d) in old.iter_mut().zip(new.iter()) { o["done"] = json!(d.as_bool().unwrap_or(false)); }
        }
    }
    save_and_send();
}

/// the default height of an open note: on a screen with up to 4 notes, the 4 all open fit in its work area (between
/// TOP and BOTTOM, with their gaps); with more, the 3 open ones and all the rolled ones fit. Past that it scrolls.
fn max_height(id: &str) -> f64 {
    let mon = monitor_of(id);
    let Some(m) = monitor_named(&mon) else { return 220.0 };
    let wa = crate::window::work_area(&m);
    let k = column(&mon).len();
    let (open, minis, notes) = if k <= ROOMY { (ROOMY, 0, ROOMY) } else { (OPEN_IF_CROWDED, k - OPEN_IF_CROWDED, k) };
    ((wa.h / wa.scale - TOP - BOTTOM - minis as f64 * MINI.1 - GAP * (notes as f64 - 1.0)) / open as f64).floor().max(110.0)
}
fn monitor_of(id: &str) -> String {
    NOTES.lock().unwrap().iter().find(|n| str_of(n, "id") == id).map(|n| str_of(n, "monitor").to_string()).unwrap_or_default()
}
/// the edge notes on a screen: (id, open)
fn column(mon: &str) -> Vec<(String, bool)> {
    NOTES.lock().unwrap().iter().filter(|n| str_of(n, "place") == "edge" && str_of(n, "monitor") == mon)
        .map(|n| (str_of(n, "id").to_string(), n["open"].as_bool().unwrap_or(false))).collect()
}
/// notes rolled up by Hawk (not by their page): "shut" tells the page (note.js), which rolls itself up
fn shut(ids: &[String]) {
    if ids.is_empty() { return; }
    {
        let mut list = NOTES.lock().unwrap();
        for n in list.iter_mut().filter(|n| ids.iter().any(|i| i == str_of(n, "id"))) {
            n["open"] = json!(false);
            n["shut"] = json!(core::now_ms());
        }
    }
    SIZES.lock().unwrap().iter_mut().filter(|s| ids.contains(&s.0)).for_each(|s| { s.1 = MINI.0; s.2 = MINI.1; });
    OPENED.lock().unwrap().retain(|i| !ids.contains(i));
    save_and_send();
}
/// a screen with more than 4 notes: at most 3 open (`keep`, about to open, counts as one); the ones open the
/// longest roll up
fn crowd(mon: &str, keep: Option<&str>) {
    let col = column(mon);
    if col.len() <= ROOMY { return; }
    let order = OPENED.lock().unwrap().clone();
    let mut open: Vec<String> = col.into_iter().filter(|(i, o)| *o && Some(i.as_str()) != keep).map(|(i, _)| i).collect();
    open.sort_by_key(|i| order.iter().position(|o| o == i).map_or(0, |p| p + 1));
    let limit = OPEN_IF_CROWDED - keep.is_some() as usize;
    if open.len() > limit { let extra = open.len() - limit; shut(&open[..extra]); }
}

const MIN_OPEN: f64 = 110.0;

/// the work area's usable height for the notes of `id`'s screen (logical px, between TOP and BOTTOM)
fn usable(id: &str) -> f64 {
    let mon = monitor_of(id);
    let Some(m) = monitor_named(&mon) else { return 4.0 * 220.0 };
    let wa = crate::window::work_area(&m);
    wa.h / wa.scale - TOP - BOTTOM
}
/// the other edge notes on `id`'s screen: (id, current height, open)
fn neighbours(id: &str) -> Vec<(String, f64, bool)> {
    let list = NOTES.lock().unwrap().clone();
    let mon = list.iter().find(|n| str_of(n, "id") == id).map(|n| str_of(n, "monitor").to_string()).unwrap_or_default();
    list.iter().filter(|n| str_of(n, "place") == "edge" && str_of(n, "monitor") == mon && str_of(n, "id") != id)
        .map(|n| { let o = n["open"].as_bool().unwrap_or(false); let i = str_of(n, "id").to_string(); let h = size_of(&i, o).1; (i, h, o) })
        .collect()
}
/// the tallest `id` may be now. `shrink`: the open neighbours may give back what they have above the default
/// height (opening a note); otherwise only the space really free in the column counts (dragging its edge).
fn room(id: &str, shrink: bool) -> f64 {
    let def = max_height(id);
    let others = neighbours(id);
    let taken: f64 = others.iter().map(|(_, h, o)| if shrink && *o { h.min(def) } else { *h }).sum();
    (usable(id) - taken - GAP * others.len() as f64).floor()
}
/// a column taller than its screen (a note opened next to taller ones): the tallest open notes give back height,
/// down to the default at most, until all fit
fn fit_columns() {
    let ids: Vec<String> = NOTES.lock().unwrap().iter().filter(|n| str_of(n, "place") == "edge").map(|n| str_of(n, "id").to_string()).collect();
    let mut done: Vec<String> = Vec::new();
    for id in ids {
        if done.contains(&id) { continue; }
        let mut col = neighbours(&id);
        let mine = NOTES.lock().unwrap().iter().find(|n| str_of(n, "id") == id).map(|n| n["open"].as_bool().unwrap_or(false)).unwrap_or(false);
        col.push((id.clone(), size_of(&id, mine).1, mine));
        done.extend(col.iter().map(|c| c.0.clone()));
        let total: f64 = col.iter().map(|c| c.1).sum::<f64>() + GAP * (col.len().saturating_sub(1)) as f64;
        let mut over = total - usable(&id);
        if over <= 0.5 { continue; }
        let def = max_height(&id);
        col.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
        let mut sizes = SIZES.lock().unwrap();
        for (cid, h, open) in col {
            if over <= 0.5 { break; }
            if !open || h <= def { continue; }
            let cut = (h - def).min(over);
            over -= cut;
            if let Some(s) = sizes.iter_mut().find(|s| s.0 == cid) { s.2 = h - cut; }
        }
    }
}

/// the page asks for its size: mini (rolled) or open. Open: its saved width ("w", or 290) and saved height ("h",
/// or default), as far as the screen allows; returns the height it gets (the page fills its window)
pub fn resize(id: &str, _w: f64, _h: f64, open: bool) -> f64 {
    if open { crowd(&monitor_of(id), Some(id)); }
    {
        let mut o = OPENED.lock().unwrap();
        o.retain(|i| i != id);
        if open { o.push(id.to_string()); }
    }
    let w = if open { saved_width(id) } else { MINI.0 };
    let h = if open {
        let saved = NOTES.lock().unwrap().iter().find(|n| str_of(n, "id") == id).and_then(|n| n["h"].as_f64());
        saved.unwrap_or_else(|| max_height(id)).min(room(id, true)).max(MIN_OPEN.min(max_height(id)))
    } else { MINI.1 };
    {
        let mut s = SIZES.lock().unwrap();
        s.retain(|(i, _, _)| i != id);
        s.push((id.to_string(), w, h));
    }
    {
        let mut list = NOTES.lock().unwrap();
        if let Some(n) = list.iter_mut().find(|n| str_of(n, "id") == id) { n["open"] = json!(open); }
    }
    std::thread::spawn(layout);
    h
}

/// the open note's bottom edge dragged (note.js): its height, only into the space free in its column (never
/// over a neighbour nor past the taskbar). phase "move" while dragging, "end" saves it (notes.json "h").
pub fn drag_height(id: &str, h: f64, phase: &str) -> f64 {
    let h = h.clamp(MIN_OPEN.min(max_height(id)), room(id, false).max(MIN_OPEN));
    {
        let mut s = SIZES.lock().unwrap();
        match s.iter_mut().find(|x| x.0 == id) { Some(x) => x.2 = h, None => s.push((id.to_string(), saved_width(id), h)) }
    }
    place_all(false);
    if phase == "end" {
        if let Some(n) = NOTES.lock().unwrap().iter_mut().find(|n| str_of(n, "id") == id) { n["h"] = json!(h.round()); }
        save_and_send();
    }
    h
}

fn apply_width_drag(id: &str, w: f64, h_opt: Option<f64>, phase: &str) -> (f64, f64) {
    let w = w.clamp(MIN_W, max_width(id));
    let h = h_opt.map(|hv| hv.clamp(MIN_OPEN.min(max_height(id)), room(id, false).max(MIN_OPEN)));
    let cur_h = size_of(id, true).1; // (read before SIZES is locked below: size_of locks it too)
    {
        let mut s = SIZES.lock().unwrap();
        match s.iter_mut().find(|x| x.0 == id) {
            Some(x) => {
                x.1 = w;
                if let Some(hv) = h { x.2 = hv; }
            }
            None => s.push((id.to_string(), w, h.unwrap_or(cur_h))),
        }
    }
    place_all(false);
    let final_h = h.unwrap_or_else(|| size_of(id, true).1);
    if phase == "end" {
        if let Some(n) = NOTES.lock().unwrap().iter_mut().find(|n| str_of(n, "id") == id) {
            n["w"] = json!(w.round());
            if let Some(hv) = h { n["h"] = json!(hv.round()); }
        }
        save_and_send();
    }
    (w, final_h)
}

/// a press on the open note's bottom edge (note.js): from here Rust follows the cursor until the left button is
/// let go (read from Windows itself: the page did not get the moves inside its own window while the button was
/// held), the height going with it, and then saves it
static EDGE: AtomicBool = AtomicBool::new(false);

fn left_button_poller() -> Box<dyn FnMut() -> bool> {
    #[cfg(windows)]
    {
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
        Box::new(|| unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } as u16 & 0x8000 != 0)
    }
    #[cfg(target_os = "linux")]
    {
        if crate::linux::env::uses_wayland_gtk() {
            return Box::new(|| false);
        }
        use x11rb::connection::Connection;
        use x11rb::protocol::xproto::{ConnectionExt, KeyButMask};
        if let Ok((conn, scr)) = x11rb::connect(None) {
            let root = conn.setup().roots[scr].root;
            Box::new(move || {
                conn.query_pointer(root)
                    .ok()
                    .and_then(|c| c.reply().ok())
                    .map_or(false, |r| r.mask.contains(KeyButMask::BUTTON1))
            })
        } else {
            Box::new(|| false)
        }
    }
}

pub fn edge_drag(id: &str) {
    if EDGE.swap(true, Ordering::SeqCst) { return; }
    let id = id.to_string();
    std::thread::spawn(move || {
        let app = core::app();
        let mut down = left_button_poller();
        let mut last = f64::NAN;
        let mut h = size_of(&id, true).1;
        while down() {
            let (Some(w), Ok(c)) = (app.get_webview_window(&label(&id)), app.cursor_position()) else { break };
            let (Ok(p), Ok(scale)) = (w.outer_position(), w.scale_factor()) else { break };
            let want = ((c.y - p.y as f64) / scale).round();
            if want != last { last = want; h = drag_height(&id, want, "move"); }
            std::thread::sleep(Duration::from_millis(16));
        }
        drag_height(&id, h, "end");
        EDGE.store(false, Ordering::SeqCst);
    });
}

/// a press on the open note's left edge (`both = false`) or bottom-left corner (`both = true`): follows the cursor
/// until the left button is released, keeping the right edge pinned to the monitor's work area, and saves `w` (and `h`).
/// Page-driven resize step for Wayland (`mode`: "h" | "w" | "both", `phase`: "move" | "end").
#[cfg(target_os = "linux")]
pub fn edge_step(id: &str, mode: &str, want_w: f64, want_h: f64, phase: &str) {
    let animate = phase == "end";
    if animate {
        DRAGGING.store(false, Ordering::SeqCst);
    }
    match mode {
        "h" => {
            drag_height(id, want_h, phase);
        }
        "w" => {
            apply_width_drag(id, want_w, None, phase);
        }
        "both" => {
            apply_width_drag(id, want_w, Some(want_h), phase);
        }
        _ => {}
    }
}

pub fn width_drag(id: &str, both: bool) {
    if EDGE.swap(true, Ordering::SeqCst) { return; }
    let id = id.to_string();
    std::thread::spawn(move || {
        let app = core::app();
        let mut down = left_button_poller();
        let mut last_w = f64::NAN;
        let mut last_h = f64::NAN;
        let (mut cur_w, mut cur_h) = size_of(&id, true);
        while down() {
            let (Some(win), Ok(c)) = (app.get_webview_window(&label(&id)), app.cursor_position()) else { break };
            let (Ok(p), Ok(scale)) = (win.outer_position(), win.scale_factor()) else { break };
            let Some(m) = monitor_named(&monitor_of(&id)) else { break };
            let wa = crate::window::work_area(&m);
            let right_px = wa.x + wa.w;
            let want_w = ((right_px - c.x) / scale).round();
            let want_h = if both { Some(((c.y - p.y as f64) / scale).round()) } else { None };
            let changed = want_w != last_w || want_h.map_or(false, |vh| vh != last_h);
            if changed {
                last_w = want_w;
                if let Some(vh) = want_h { last_h = vh; }
                let (nw, nh) = apply_width_drag(&id, want_w, want_h, "move");
                cur_w = nw;
                cur_h = nh;
            }
            std::thread::sleep(Duration::from_millis(16));
        }
        apply_width_drag(&id, cur_w, if both { Some(cur_h) } else { None }, "end");
        EDGE.store(false, Ordering::SeqCst);
    });
}

/// "Editar": a new text (a reminder) or items (a checklist: { t, done }); the same rules as creating one
pub fn edit(id: &str, text: &str, items: &Value) -> Value {
    {
        let mut list = NOTES.lock().unwrap();
        let Some(n) = list.iter_mut().find(|n| str_of(n, "id") == id) else { return json!({ "ok": false }) };
        if str_of(n, "kind") == "todo" {
            let items: Vec<Value> = items.as_array().cloned().unwrap_or_default().into_iter().filter_map(|i| {
                let t = i.get("t").and_then(Value::as_str)?.trim().chars().take(200).collect::<String>();
                (!t.is_empty()).then(|| json!({ "t": t, "done": i.get("done").and_then(Value::as_bool).unwrap_or(false) }))
            }).take(30).collect();
            if items.is_empty() { return json!({ "ok": false, "error": "Deixe pelo menos 1 item." }); }
            n["items"] = json!(items);
        } else {
            let text = text.trim().chars().take(4000).collect::<String>();
            if text.is_empty() { return json!({ "ok": false, "error": "Escreva o lembrete." }); }
            n["text"] = json!(text);
        }
    }
    save_and_send();
    json!({ "ok": true, "note": get(id) })
}

/// "Guardar no Hawk": no window any more; a tiny paper pinned on the notch's left side
pub fn pin(id: &str) {
    {
        let mut list = NOTES.lock().unwrap();
        let Some(n) = list.iter_mut().find(|n| str_of(n, "id") == id) else { return };
        n["place"] = json!("pinned");
        n["open"] = json!(false);
    }
    close(id);
    OPENED.lock().unwrap().retain(|i| i != id);
    save_and_send();
    layout();
}

/// pinned notes back on the right edge, rolled up (from the notch's side, gliding)
pub fn unpin(ids: &Value) {
    let ids: Vec<String> = ids.as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
    let from = crate::window::main_window().and_then(|w| {
        let p = w.outer_position().ok()?;
        let s = w.outer_size().ok()?;
        Some((p.x + s.width as i32 / 2 - 140, p.y + 10))
    });
    let monitor = crate::window::main_window().and_then(|w| w.current_monitor().ok().flatten()).and_then(|m| m.name().cloned()).unwrap_or_else(primary_name);
    {
        let mut list = NOTES.lock().unwrap();
        let mut order = list.iter().filter_map(|n| n["order"].as_f64()).fold(0.0, f64::max);
        for n in list.iter_mut().filter(|n| ids.iter().any(|i| i == str_of(n, "id")) && str_of(n, "place") == "pinned") {
            order += 1.0;
            n["place"] = json!("edge");
            n["monitor"] = json!(monitor);
            n["order"] = json!(order);
            n["open"] = json!(false);
        }
    }
    save_and_send();
    for id in &ids { show(id, from); }
    crowd(&monitor, None);
    close_window("notes-pick");
}

/// "Excluir" (confirmed, after the note fell apart in pieces, note.js): gone for good
pub fn delete(id: &str) {
    let had = {
        let mut list = NOTES.lock().unwrap();
        let n = list.len();
        list.retain(|n| str_of(n, "id") != id);
        list.len() != n
    };
    if !had { return; }
    OPENED.lock().unwrap().retain(|i| i != id);
    close(id);
    save_and_send();
    layout();
}

#[cfg(target_os = "linux")]
static WAYLAND_NOTE_DRAG: Mutex<Option<(String, String, f64)>> = Mutex::new(None); // (id, monitor, margin_top_logical)

/// Wayland page-driven note drag (`phase`: "start" | "move" | "end").
#[cfg(target_os = "linux")]
pub fn drag_wayland(id: &str, phase: &str, dy: f64) {
    let app = core::app();
    let Some(w) = app.get_webview_window(&label(id)) else { return };
    if phase == "start" {
        let mon = monitor_of(id);
        let list = NOTES.lock().unwrap().clone();
        let mut edge: Vec<&Value> = list.iter().filter(|n| str_of(n, "place") == "edge" && str_of(n, "monitor") == mon).collect();
        edge.sort_by(|a, b| a["order"].as_f64().unwrap_or(0.0).partial_cmp(&b["order"].as_f64().unwrap_or(0.0)).unwrap());
        let mut cur_y = TOP;
        for n in edge {
            if str_of(n, "id") == id {
                break;
            }
            let (_, lh) = size_of(str_of(n, "id"), n["open"].as_bool().unwrap_or(false));
            cur_y += lh + GAP;
        }
        DRAGGING.store(true, Ordering::SeqCst);
        *WAYLAND_NOTE_DRAG.lock().unwrap() = Some((id.to_string(), mon, cur_y));
        return;
    }
    if phase == "move" {
        let margin = {
            let mut g = WAYLAND_NOTE_DRAG.lock().unwrap();
            let Some((_, _, ref mut y)) = g.as_mut().filter(|st| st.0 == id) else { return };
            *y = (*y + dy).max(0.0);
            y.round() as i32
        };
        let w2 = w.clone();
        let _ = w.run_on_main_thread(move || {
            crate::linux::layer_shell::init_right_note(&w2, margin);
        });
        return;
    }
    DRAGGING.store(false, Ordering::SeqCst);
    let Some((_, mon, drop_y)) = WAYLAND_NOTE_DRAG.lock().unwrap().take() else { layout(); return };
    {
        let mut list = NOTES.lock().unwrap();
        let mut others: Vec<(String, f64, f64)> = Vec::new();
        let mut cur_y = TOP;
        let mut edge: Vec<Value> = list.iter().filter(|n| str_of(n, "place") == "edge" && str_of(n, "monitor") == mon).cloned().collect();
        edge.sort_by(|a, b| a["order"].as_f64().unwrap_or(0.0).partial_cmp(&b["order"].as_f64().unwrap_or(0.0)).unwrap());
        for n in &edge {
            let oid = str_of(n, "id");
            let (_, lh) = size_of(oid, n["open"].as_bool().unwrap_or(false));
            if oid != id {
                others.push((oid.to_string(), n["order"].as_f64().unwrap_or(0.0), cur_y + lh / 2.0));
            }
            cur_y += lh + GAP;
        }
        let at = others.iter().position(|(_, _, mid)| *mid > drop_y).unwrap_or(others.len());
        let mut ordered: Vec<String> = others.into_iter().map(|(i, _, _)| i).collect();
        ordered.insert(at, id.to_string());
        for (k, oid) in ordered.iter().enumerate() {
            if let Some(n) = list.iter_mut().find(|n| str_of(n, "id") == oid) { n["order"] = json!(k as f64 + 1.0); }
        }
    }
    save_and_send();
    crowd(&mon, None);
    layout();
}

/// dragging a note (by its paper): the window follows the cursor; let go, it goes to the right edge of the screen
/// under the cursor, at the place in that screen's stack nearest the cursor
pub fn drag(id: &str, phase: &str) {
    #[cfg(target_os = "linux")]
    if crate::linux::env::uses_wayland_gtk() {
        drag_wayland(id, phase, 0.0);
        return;
    }
    let app = core::app();
    let Some(w) = app.get_webview_window(&label(id)) else { return };
    if phase == "start" {
        let (Ok(c), Ok(p)) = (app.cursor_position(), w.outer_position()) else { return };
        let (ox, oy) = (c.x - p.x as f64, c.y - p.y as f64);
        if DRAGGING.swap(true, Ordering::SeqCst) { return; }
        std::thread::spawn(move || {
            while DRAGGING.load(Ordering::SeqCst) {
                if let Ok(c) = core::app().cursor_position() { let _ = w.set_position(PhysicalPosition::new((c.x - ox) as i32, (c.y - oy) as i32)); }
                std::thread::sleep(Duration::from_millis(15));
            }
        });
        return;
    }
    DRAGGING.store(false, Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(20));
    let Ok(c) = app.cursor_position() else { layout(); return };
    let mon = crate::window::monitor_at(c.x, c.y).and_then(|m| m.name().cloned()).unwrap_or_else(primary_name);
    let mw = monitor_named(&mon).map(|m| max_width_for_monitor(&m)).unwrap_or(MAX_W);
    {
        let mut list = NOTES.lock().unwrap();
        // the others on that screen, top to bottom, with their windows' middle; this one goes before the first
        // whose middle is below the cursor
        let mut others: Vec<(String, f64, f64)> = list.iter()
            .filter(|n| str_of(n, "id") != id && str_of(n, "place") == "edge" && str_of(n, "monitor") == mon)
            .filter_map(|n| {
                let ww = app.get_webview_window(&label(str_of(n, "id")))?;
                let p = ww.outer_position().ok()?;
                let s = ww.outer_size().ok()?;
                Some((str_of(n, "id").to_string(), n["order"].as_f64().unwrap_or(0.0), p.y as f64 + s.height as f64 / 2.0))
            }).collect();
        others.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap());
        let at = others.iter().position(|(_, _, mid)| *mid > c.y).unwrap_or(others.len());
        let mut ordered: Vec<String> = others.into_iter().map(|(i, _, _)| i).collect();
        ordered.insert(at, id.to_string());
        for (k, oid) in ordered.iter().enumerate() {
            if let Some(n) = list.iter_mut().find(|n| str_of(n, "id") == oid) { n["order"] = json!(k as f64 + 1.0); }
        }
        if let Some(n) = list.iter_mut().find(|n| str_of(n, "id") == id) {
            n["monitor"] = json!(mon);
            if let Some(saved_w) = n["w"].as_f64() {
                if saved_w > mw { n["w"] = json!(mw.round()); }
            }
        }
    }
    {
        let mut sizes = SIZES.lock().unwrap();
        if let Some(s) = sizes.iter_mut().find(|x| x.0 == id) {
            if s.1 > mw { s.1 = mw; }
        }
    }
    save_and_send();
    // let go, open, on a screen that now has more than 4 notes and already 3 open: it rolls up itself
    let col = column(&mon);
    let open_here = col.iter().any(|(i, o)| i == id && *o);
    if open_here && col.len() > ROOMY && col.iter().filter(|(i, o)| *o && i != id).count() >= OPEN_IF_CROWDED {
        shut(&[id.to_string()]);
    }
    crowd(&mon, None);
    layout();
}
