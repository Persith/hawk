//! Linux notch and window manager integration (X11/XWayland, Wayland gtk-layer-shell, GNOME Shell extension).
//! Exposes the same public functions as `src-tauri/src/window.rs` plus `on_main`, `verify_on_top`, `is_composited`, and `drag_move`.

use crate::core::{self, emit, settings, WIN_H, WIN_W};
use gtk::glib::translate::ToGlibPtr;
use gtk::prelude::{Cast, GtkWindowExt, WidgetExt};
use serde_json::{json, Value};
use std::ffi::c_void;
use std::os::raw::c_char;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tauri::{Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

pub const PANEL_H: f64 = 262.0;
static WIN_H_NOW: Mutex<f64> = Mutex::new(WIN_H);
static DOCK: Mutex<Option<(f64, f64)>> = Mutex::new(None);
static ISLAND: Mutex<Vec<(f64, f64, f64, f64)>> = Mutex::new(Vec::new());
static WANTS: AtomicBool = AtomicBool::new(false);
static DRAGGING: AtomicBool = AtomicBool::new(false);
static GAME_HIDDEN: AtomicBool = AtomicBool::new(false);
static MAIN_XID: OnceLock<u32> = OnceLock::new();

struct WaylandDragState {
    cx: f64,
    cy: f64,
    ox: f64,
    oy: f64,
    wa: Area,
}
static WAYLAND_DRAG: Mutex<Option<WaylandDragState>> = Mutex::new(None);

/// Runs `f` on GTK's main thread and waits up to 1s for its return value.
/// Never blocks if the caller is already on the main GTK thread.
pub(crate) fn on_main<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    if gtk::is_initialized_main_thread() {
        return Some(f());
    }
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    if core::app().run_on_main_thread(move || { let _ = tx.send(f()); }).is_err() {
        return None;
    }
    rx.recv_timeout(Duration::from_secs(1)).ok()
}

pub fn main_window() -> Option<WebviewWindow> {
    core::app().get_webview_window("main")
}

pub fn load_dock() {
    let p = std::fs::read_to_string(core::user_file("dock.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| Some((v.get("x")?.as_f64()?, v.get("y")?.as_f64()?)));
    *DOCK.lock().unwrap() = p;
}

pub(crate) struct Area {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub scale: f64,
}

pub(crate) fn monitor_at(x: f64, y: f64) -> Option<tauri::Monitor> {
    let app = core::app();
    app.monitor_from_point(x, y)
        .ok()
        .flatten()
        .or_else(|| app.primary_monitor().ok().flatten())
}

pub(crate) fn work_area(m: &tauri::Monitor) -> Area {
    let wa = m.work_area();
    Area {
        x: wa.position.x as f64,
        y: wa.position.y as f64,
        w: wa.size.width as f64,
        h: wa.size.height as f64,
        scale: m.scale_factor(),
    }
}

fn dock_bounds(pt: (f64, f64), wa: &Area, w: f64, h: f64) -> (&'static str, f64, f64) {
    let edge = if pt.1 - wa.y <= wa.y + wa.h - pt.1 { "top" } else { "bottom" };
    let clamp = |v: f64, lo: f64, hi: f64| v.max(lo).min(hi.max(lo)).round();
    let x = clamp(pt.0 - w / 2.0, wa.x, wa.x + wa.w - w);
    let y = if edge == "top" { wa.y } else { wa.y + wa.h - h };
    (edge, x, y)
}

fn is_layer_win(win: &WebviewWindow) -> bool {
    if !crate::linux::env::uses_wayland_gtk() {
        return false;
    }
    let w = win.clone();
    on_main(move || crate::linux::layer_shell::is_layer_window(&w)).unwrap_or(false)
}

/// Checks whether the active GDK screen supports RGBA compositing (always true on Wayland).
pub fn is_composited() -> bool {
    if crate::linux::env::uses_wayland_gtk() {
        return true;
    }
    let Some(win) = main_window() else { return true };
    on_main(move || {
        if let Ok(app_win) = win.gtk_window() {
            let gtk_win: &gtk::Window = app_win.upcast_ref();
            if let Some(screen) = WidgetExt::screen(gtk_win) {
                return screen.is_composited();
            }
        }
        true
    })
    .unwrap_or(true)
}

/// Resolves and caches the X11 Window XID from GTK/GDK on the main thread.
fn resolve_x11_xid(win: &WebviewWindow) -> Option<u32> {
    if !crate::linux::env::uses_x11_gtk() {
        return None;
    }
    let is_main = win.label() == "main";
    if is_main {
        if let Some(&xid) = MAIN_XID.get() {
            return Some(xid);
        }
    }
    let w = win.clone();
    let xid = on_main(move || {
        let app_win = w.gtk_window().ok()?;
        let gtk_win: &gtk::Window = app_win.upcast_ref();
        let gdk_win = gtk_win.window()?;
        let ptr: *mut gdk::ffi::GdkWindow = gdk_win.to_glib_none().0;
        if ptr.is_null() {
            return None;
        }
        unsafe {
            type FnGetXid = unsafe extern "C" fn(*mut c_void) -> libc::c_ulong;
            let sym = libc::dlsym(libc::RTLD_DEFAULT, b"gdk_x11_window_get_xid\0".as_ptr() as *const c_char);
            if sym.is_null() {
                return None;
            }
            let f: FnGetXid = std::mem::transmute(sym);
            let raw = f(ptr as *mut c_void);
            if raw == 0 { None } else { Some(raw as u32) }
        }
    })
    .flatten()?;
    if is_main {
        let _ = MAIN_XID.set(xid);
    }
    Some(xid)
}

fn send_x11_above_state(xid: u32, is_notch: bool, add: bool) {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{
        AtomEnum, ClientMessageData, ClientMessageEvent, ConnectionExt, EventMask, PropMode,
        CLIENT_MESSAGE_EVENT,
    };
    let Ok((conn, screen_num)) = x11rb::connect(None) else { return };
    let root = conn.setup().roots[screen_num].root;
    let atom = |name: &[u8]| -> Option<u32> {
        conn.intern_atom(false, name).ok()?.reply().ok().map(|r| r.atom)
    };
    let (Some(wm_state), Some(above), Some(sticky), Some(skip_tb)) = (
        atom(b"_NET_WM_STATE"),
        atom(b"_NET_WM_STATE_ABOVE"),
        atom(b"_NET_WM_STATE_STICKY"),
        atom(b"_NET_WM_STATE_SKIP_TASKBAR"),
    ) else {
        return;
    };
    if add && is_notch {
        if let (Some(wtype), Some(dock)) = (atom(b"_NET_WM_WINDOW_TYPE"), atom(b"_NET_WM_WINDOW_TYPE_DOCK")) {
            let _ = x11rb::wrapper::ConnectionExt::change_property32(
                &conn,
                PropMode::REPLACE,
                xid,
                wtype,
                AtomEnum::ATOM,
                &[dock],
            );
        }
    }
    let state_props: Vec<u32> = match (add, is_notch) {
        (true, true) => vec![above, sticky, skip_tb],
        (true, false) => vec![above],
        (false, true) => vec![sticky, skip_tb],
        (false, false) => Vec::new(),
    };
    let _ = x11rb::wrapper::ConnectionExt::change_property32(
        &conn,
        PropMode::REPLACE,
        xid,
        wm_state,
        AtomEnum::ATOM,
        &state_props,
    );
    let action = if add { 1u32 } else { 0u32 };
    let send_state = |a1: u32, a2: u32| {
        let ev = ClientMessageEvent {
            response_type: CLIENT_MESSAGE_EVENT,
            format: 32,
            sequence: 0,
            window: xid,
            type_: wm_state,
            data: ClientMessageData::from([action, a1, a2, 1, 0]),
        };
        let _ = conn.send_event(false, root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, ev);
    };
    send_state(above, if add && is_notch { sticky } else { 0 });
    if add && is_notch {
        send_state(skip_tb, 0);
    }
    let _ = conn.flush();
}

fn apply_x11_dock_and_above(win: &WebviewWindow, is_notch: bool) {
    let Some(xid) = resolve_x11_xid(win) else { return };
    send_x11_above_state(xid, is_notch, true);
}

fn remove_x11_above(win: &WebviewWindow) {
    let is_notch = win.label() == "main";
    let Some(xid) = resolve_x11_xid(win) else { return };
    let w = win.clone();
    let _ = on_main(move || {
        let _ = w.set_always_on_top(false);
        if let Ok(app_win) = w.gtk_window() {
            let gtk_win: &gtk::Window = app_win.upcast_ref();
            gtk_win.set_keep_above(false);
        }
    });
    send_x11_above_state(xid, is_notch, false);
}

/// Checks if the WM actually recorded `_NET_WM_STATE_ABOVE` on our X11 window.
fn x11_has_above(win: &WebviewWindow) -> bool {
    let Some(xid) = resolve_x11_xid(win) else { return false };
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt};
    let Ok((conn, _)) = x11rb::connect(None) else { return false };
    let Ok(wm_state_cookie) = conn.intern_atom(false, b"_NET_WM_STATE") else { return false };
    let Ok(above_cookie) = conn.intern_atom(false, b"_NET_WM_STATE_ABOVE") else { return false };
    let Ok(wm_state) = wm_state_cookie.reply().map(|r| r.atom) else { return false };
    let Ok(above) = above_cookie.reply().map(|r| r.atom) else { return false };
    let Ok(prop) = conn.get_property(false, xid, wm_state, AtomEnum::ATOM, 0, 64) else { return false };
    let Ok(reply) = prop.reply() else { return false };
    reply
        .value32()
        .map_or(false, |mut iter| iter.any(|a| a == above))
}

pub fn strip_frame(win: &WebviewWindow, resizable: bool) {
    let w = win.clone();
    let is_notch = win.label() == "main";
    let _ = on_main(move || {
        if let Ok(app_win) = w.gtk_window() {
            let gtk_win: &gtk::Window = app_win.upcast_ref();
            gtk_win.set_decorated(false);
            gtk_win.set_resizable(resizable);
            if is_notch {
                gtk_win.set_skip_taskbar_hint(true);
                gtk_win.set_skip_pager_hint(true);
                gtk_win.stick();
                gtk_win.set_keep_above(true);
            }
            if let Some(screen) = WidgetExt::screen(gtk_win) {
                if let Some(visual) = screen.rgba_visual() {
                    if screen.is_composited() {
                        gtk_win.set_visual(Some(&visual));
                    }
                }
            }
        }
        apply_x11_dock_and_above(&w, is_notch);
    });
}

pub fn take_focus(win: &WebviewWindow) {
    let w = win.clone();
    let _ = win.clone().run_on_main_thread(move || {
        if let Ok(app_win) = w.gtk_window() {
            let gtk_win: &gtk::Window = app_win.upcast_ref();
            gtk_win.present();
        }
        let _ = w.set_focus();
    });
}

pub fn keep_on_top(win: &WebviewWindow) {
    let w = win.clone();
    let is_notch = win.label() == "main";
    let _ = win.clone().run_on_main_thread(move || {
        let _ = w.set_always_on_top(true);
        if let Ok(app_win) = w.gtk_window() {
            let gtk_win: &gtk::Window = app_win.upcast_ref();
            gtk_win.set_keep_above(true);
            if is_notch {
                gtk_win.stick();
            }
        }
        apply_x11_dock_and_above(&w, is_notch);
    });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MonRect {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl MonRect {
    fn contains_point(self, px: i32, py: i32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }
}

fn is_x11_fullscreen(
    active_xid: u32,
    own_xids: &[u32],
    states: &[u32],
    fullscreen_atom: u32,
    win_monitor: Option<MonRect>,
    notch_monitor: Option<MonRect>,
) -> bool {
    if active_xid == 0 || fullscreen_atom == 0 || own_xids.contains(&active_xid) {
        return false;
    }
    if !states.contains(&fullscreen_atom) {
        return false;
    }
    match (win_monitor, notch_monitor) {
        (Some(wm), Some(nm)) => wm == nm,
        _ => false,
    }
}

fn x11_monitors_and_window_pos(conn: &x11rb::rust_connection::RustConnection, screen_num: usize) -> Vec<MonRect> {
    use x11rb::connection::Connection as _;
    use x11rb::protocol::randr::ConnectionExt as _;
    let screen = &conn.setup().roots[screen_num];
    let mut out = Vec::new();
    if let Ok(res_cookie) = conn.randr_get_screen_resources_current(screen.root) {
        if let Ok(res) = res_cookie.reply() {
            for &crtc in &res.crtcs {
                if let Ok(c) = conn.randr_get_crtc_info(crtc, res.config_timestamp) {
                    if let Ok(ci) = c.reply() {
                        if ci.width > 0 && ci.height > 0 {
                            out.push(MonRect {
                                x: ci.x as i32,
                                y: ci.y as i32,
                                w: ci.width as i32,
                                h: ci.height as i32,
                            });
                        }
                    }
                }
            }
        }
    }
    if out.is_empty() {
        out.push(MonRect {
            x: 0,
            y: 0,
            w: screen.width_in_pixels as i32,
            h: screen.height_in_pixels as i32,
        });
    }
    out
}

fn monitor_for_xid(
    conn: &x11rb::rust_connection::RustConnection,
    root: u32,
    xid: u32,
    monitors: &[MonRect],
) -> Option<MonRect> {
    use x11rb::protocol::xproto::ConnectionExt as _;
    let geom = conn.get_geometry(xid).ok()?.reply().ok()?;
    let tr = conn.translate_coordinates(xid, root, 0, 0).ok()?.reply().ok()?;
    let cx = tr.dst_x as i32 + geom.width as i32 / 2;
    let cy = tr.dst_y as i32 + geom.height as i32 / 2;
    monitors.iter().copied().find(|m| m.contains_point(cx, cy))
}

fn is_x11_foreground_fullscreen() -> bool {
    use x11rb::connection::Connection as _;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt};
    let Some(notch_win) = main_window() else { return false };
    let Some(notch_xid) = resolve_x11_xid(&notch_win) else { return false };
    let Ok((conn, screen_num)) = x11rb::connect(None) else { return false };
    let root = conn.setup().roots[screen_num].root;
    let atom = |name: &[u8]| -> Option<u32> {
        conn.intern_atom(false, name).ok()?.reply().ok().map(|r| r.atom)
    };
    let (Some(active_atom), Some(state_atom), Some(fs_atom)) = (
        atom(b"_NET_ACTIVE_WINDOW"),
        atom(b"_NET_WM_STATE"),
        atom(b"_NET_WM_STATE_FULLSCREEN"),
    ) else {
        return false;
    };
    let active_xid = conn
        .get_property(false, root, active_atom, AtomEnum::WINDOW, 0, 1)
        .ok()
        .and_then(|c| c.reply().ok())
        .and_then(|r| r.value32().and_then(|mut it| it.next()))
        .unwrap_or(0);
    if active_xid == 0 {
        return false;
    }

    let mut own_xids = vec![notch_xid];
    if let Some(pid_atom) = atom(b"_NET_WM_PID") {
        let active_pid = conn
            .get_property(false, active_xid, pid_atom, AtomEnum::CARDINAL, 0, 1)
            .ok()
            .and_then(|c| c.reply().ok())
            .and_then(|r| r.value32().and_then(|mut it| it.next()));
        if active_pid == Some(std::process::id()) {
            own_xids.push(active_xid);
        }
    }

    let states: Vec<u32> = conn
        .get_property(false, active_xid, state_atom, AtomEnum::ATOM, 0, 64)
        .ok()
        .and_then(|c| c.reply().ok())
        .and_then(|r| r.value32().map(|it| it.collect()))
        .unwrap_or_default();

    let monitors = x11_monitors_and_window_pos(&conn, screen_num);
    let win_monitor = monitor_for_xid(&conn, root, active_xid, &monitors);
    let notch_monitor = monitor_for_xid(&conn, root, notch_xid, &monitors);
    is_x11_fullscreen(active_xid, &own_xids, &states, fs_atom, win_monitor, notch_monitor)
}

fn apply_x11_game_hidden(hidden: bool) {
    let apply = |w: WebviewWindow| {
        if hidden {
            remove_x11_above(&w);
        } else {
            keep_on_top(&w);
        }
    };
    if let Some(w) = main_window() {
        apply(w);
    }
    for w in crate::notes::always_on_top_windows() {
        apply(w);
    }
    for w in crate::devkit::always_on_top_windows() {
        apply(w);
    }
}

pub fn is_game_hidden() -> bool {
    GAME_HIDDEN.load(Ordering::Relaxed)
}

pub fn apply_game_hidden_to(win: &WebviewWindow) {
    if is_layer_win(win) {
        let w = win.clone();
        let layer = crate::linux::layer_shell::desired_layer();
        let _ = on_main(move || {
            crate::linux::layer_shell::set_window_layer(&w, layer);
        });
    } else if crate::linux::env::uses_x11_gtk() {
        remove_x11_above(win);
    }
}

pub fn set_game_mode(on: bool) {
    if main_window().map_or(false, |w| is_layer_win(&w)) {
        let layer = if on {
            crate::linux::layer_shell::LAYER_TOP
        } else {
            crate::linux::layer_shell::LAYER_OVERLAY
        };
        let _ = on_main(move || {
            if let Some(w) = main_window() {
                crate::linux::layer_shell::set_window_layer(&w, layer);
            }
            for nw in crate::notes::always_on_top_windows() {
                crate::linux::layer_shell::set_window_layer(&nw, layer);
            }
        });
        return;
    }
    if crate::linux::env::get().desktop == "gnome" && crate::linux::env::uses_wayland_gtk() {
        crate::linux::gnome_ext::set_game_mode(on);
        return;
    }
    if crate::linux::env::uses_x11_gtk() {
        if !on {
            if GAME_HIDDEN.swap(false, Ordering::SeqCst) {
                apply_x11_game_hidden(false);
            }
            return;
        }
        if DRAGGING.load(Ordering::Relaxed) || WANTS.load(Ordering::Relaxed) {
            return;
        }
        let hidden = is_x11_foreground_fullscreen();
        if GAME_HIDDEN.swap(hidden, Ordering::SeqCst) != hidden {
            apply_x11_game_hidden(hidden);
        }
    }
}

fn target_geometry() -> Option<(&'static str, Area, f64, f64, f64, f64)> {
    let h_logical = *WIN_H_NOW.lock().unwrap();
    let dock = DOCK.lock().unwrap().or_else(|| {
        let m = core::app().primary_monitor().ok().flatten()?;
        let wa = work_area(&m);
        Some((wa.x + wa.w / 2.0, wa.y))
    })?;
    let m = monitor_at(dock.0, dock.1)?;
    let wa = work_area(&m);
    let (w, h) = (WIN_W * wa.scale, (h_logical * wa.scale).min(wa.h));
    let (edge, x, y) = dock_bounds(dock, &wa, w, h);
    Some((edge, wa, x, y, w, h))
}

pub fn place_window() {
    place(false);
}

fn place(slide: bool) {
    let Some(win) = main_window() else { return };
    let Some((edge, wa, x, y, w, h)) = target_geometry() else { return };

    let _ = win.set_size(PhysicalSize::new(w.round() as u32, h.round() as u32));
    emit("edge", json!({ "edge": edge }));

    if is_layer_win(&win) {
        let left_margin = ((x - wa.x) / wa.scale).round() as i32;
        let top_edge = edge == "top";
        let y_margin = if top_edge {
            ((y - wa.y) / wa.scale).round() as i32
        } else {
            0
        };
        let w2 = win.clone();
        let _ = win.run_on_main_thread(move || {
            crate::linux::layer_shell::move_notch(&w2, top_edge, left_margin, y_margin);
        });
        return;
    }

    if crate::linux::env::get().desktop == "gnome"
        && crate::linux::env::uses_wayland_gtk()
        && crate::linux::gnome_ext::ping().is_some()
    {
        crate::linux::gnome_ext::set_geometry(
            "Hawk",
            x.round() as i32,
            y.round() as i32,
            w.round() as i32,
            h.round() as i32,
        );
        return;
    }

    let from = win.outer_position().ok().filter(|_| slide);
    let Some(from) = from else {
        let _ = win.set_position(PhysicalPosition::new(x.round() as i32, y.round() as i32));
        return;
    };
    std::thread::spawn(move || {
        let (fx, fy) = (from.x as f64, from.y as f64);
        const STEPS: u32 = 18;
        for i in 1..=STEPS {
            let t = i as f64 / STEPS as f64;
            let (c1, c3) = (1.2, 2.2);
            let e = 1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2);
            let _ = win.set_position(PhysicalPosition::new(
                (fx + (x - fx) * e).round() as i32,
                (fy + (y - fy) * e).round() as i32,
            ));
            std::thread::sleep(Duration::from_millis(16));
        }
        let _ = win.set_position(PhysicalPosition::new(x.round() as i32, y.round() as i32));
    });
}

pub fn panel_height(want: f64) -> f64 {
    let extra = WIN_H - PANEL_H;
    let screen_h = main_window()
        .and_then(|w| w.current_monitor().ok().flatten())
        .map(|m| work_area(&m))
        .map(|a| a.h / a.scale)
        .unwrap_or(1000.0);
    let panel = want.max(PANEL_H).min(screen_h - extra).round();
    let next = panel + extra;
    let changed = {
        let mut h = WIN_H_NOW.lock().unwrap();
        let c = (*h - next).abs() > 0.5;
        *h = next;
        c
    };
    if changed {
        place_window();
    }
    panel
}

/// Uses GTK/GDK `input_shape_combine_region` on the main thread so clicks pass through
/// everywhere outside the reported island rectangles.
pub fn set_island_rect(v: &Value) {
    let parse_box = |obj: &Value| {
        let g = |k: &str| obj.get(k).and_then(Value::as_f64).unwrap_or(0.0);
        (g("x"), g("y"), g("w"), g("h"))
    };
    let mut list = Vec::new();
    if let Some(arr) = v.get("rects").and_then(Value::as_array) {
        for item in arr {
            let b = parse_box(item);
            if b.2 > 0.0 && b.3 > 0.0 {
                list.push(b);
            }
        }
    }
    if list.is_empty() {
        let b = parse_box(v);
        if b.2 > 0.0 && b.3 > 0.0 {
            list.push(b);
        }
    }
    *ISLAND.lock().unwrap() = list.clone();
    apply_input_region(&list);
}

fn apply_input_region(rects: &[(f64, f64, f64, f64)]) {
    let Some(win) = main_window() else { return };
    if rects.is_empty() {
        return;
    }
    let rects = rects.to_vec();
    let _ = win.clone().run_on_main_thread(move || {
        let Ok(app_win) = win.gtk_window() else { return };
        let gtk_win: &gtk::Window = app_win.upcast_ref();
        let Some(gdk_win) = gtk_win.window() else { return };

        let region = cairo::Region::create();
        for &(x, y, w, h) in &rects {
            let rect = cairo::RectangleInt::new(
                x.floor() as i32,
                y.floor() as i32,
                w.ceil().max(1.0) as i32,
                h.ceil().max(1.0) as i32,
            );
            let _ = region.union_rectangle(&rect);
        }
        gdk_win.input_shape_combine_region(&region, 0, 0);
    });
}

pub fn set_interactive(on: bool) {
    WANTS.store(on, Ordering::Relaxed);
}

#[allow(dead_code)]
pub fn over_island(x: f64, y: f64) -> bool {
    let Some(win) = main_window() else { return false };
    let (Ok(p), Ok(s)) = (win.outer_position(), win.scale_factor()) else { return false };
    let rects = ISLAND.lock().unwrap().clone();
    let (cx, cy) = ((x - p.x as f64) / s, (y - p.y as f64) / s);
    rects
        .iter()
        .any(|&(ix, iy, iw, ih)| iw > 0.0 && cx >= ix && cx <= ix + iw && cy >= iy && cy <= iy + ih)
}

pub fn focus(on: bool) {
    if let Some(w) = main_window() {
        if on {
            let _ = w.set_focus();
        }
    }
}

const ROPE_TOP: f64 = 16.0;

pub fn drag(phase: &str) {
    let Some(win) = main_window() else { return };
    if phase == "start" {
        if is_layer_win(&win) {
            if let Some((edge, wa, x, y, w, _h)) = target_geometry() {
                let (ox, oy) = (w / 2.0, ROPE_TOP * wa.scale);
                let cx = x + ox;
                let cy = if edge == "top" { y + oy } else { y + WIN_H * wa.scale - oy };
                *WAYLAND_DRAG.lock().unwrap() = Some(WaylandDragState { cx, cy, ox, oy, wa });
                DRAGGING.store(true, Ordering::Relaxed);
            }
            return;
        }
        if crate::linux::env::uses_wayland_gtk() {
            DRAGGING.store(true, Ordering::Relaxed);
            let _ = win.start_dragging();
            return;
        }
        let Ok(size) = win.outer_size() else { return };
        let scale = win.scale_factor().unwrap_or(1.0);
        let (ox, oy) = (size.width as f64 / 2.0, ROPE_TOP * scale);
        DRAGGING.store(true, Ordering::Relaxed);
        std::thread::spawn(move || {
            while DRAGGING.load(Ordering::Relaxed) {
                if let Ok(c) = core::app().cursor_position() {
                    let (nx, ny) = ((c.x - ox) as i32, (c.y - oy) as i32);
                    let _ = win.set_position(PhysicalPosition::new(nx, ny));
                }
                std::thread::sleep(Duration::from_millis(16));
            }
        });
    } else {
        DRAGGING.store(false, Ordering::Relaxed);
        if let Some(st) = WAYLAND_DRAG.lock().unwrap().take() {
            *DOCK.lock().unwrap() = Some((st.cx, st.cy));
            let _ = std::fs::write(core::user_file("dock.json"), json!({ "x": st.cx, "y": st.cy }).to_string());
            place(false);
            return;
        }
        if let Ok(c) = core::app().cursor_position() {
            *DOCK.lock().unwrap() = Some((c.x, c.y));
            let _ = std::fs::write(core::user_file("dock.json"), json!({ "x": c.x, "y": c.y }).to_string());
        }
        place(true);
    }
}

/// Applies pointer increments (CSS logical px) from `drag.js` during a layer-shell drag on Wayland.
pub fn drag_move(dx: f64, dy: f64) -> Value {
    if !DRAGGING.load(Ordering::Relaxed) {
        return Value::Null;
    }
    let Some(win) = main_window() else { return Value::Null };
    let (left, top, applied_dx, applied_dy) = {
        let mut guard = WAYLAND_DRAG.lock().unwrap();
        let Some(st) = guard.as_mut() else { return Value::Null };
        let prev_left = ((st.cx - st.ox - st.wa.x) / st.wa.scale).round() as i32;
        let prev_top = ((st.cy - st.oy - st.wa.y) / st.wa.scale)
            .clamp(0.0, (st.wa.h / st.wa.scale) - 44.0)
            .round() as i32;

        st.cx = (st.cx + dx * st.wa.scale).clamp(st.wa.x, st.wa.x + st.wa.w);
        st.cy = (st.cy + dy * st.wa.scale).clamp(st.wa.y, st.wa.y + st.wa.h);

        let left = ((st.cx - st.ox - st.wa.x) / st.wa.scale).round() as i32;
        let top = ((st.cy - st.oy - st.wa.y) / st.wa.scale)
            .clamp(0.0, (st.wa.h / st.wa.scale) - 44.0)
            .round() as i32;
        (left, top, (left - prev_left) as f64, (top - prev_top) as f64)
    };
    let w2 = win.clone();
    let _ = win.run_on_main_thread(move || {
        crate::linux::layer_shell::move_notch(&w2, true, left, top);
    });
    json!({ "dx": applied_dx, "dy": applied_dy })
}

/// Real on-top verification: verifies `_NET_WM_STATE_ABOVE` on X11/XWayland, `gtk_layer_is_layer_window`
/// on Wayland layer-shell, or GNOME Shell D-Bus `IsAbove` + `SetGeometry`. Persists `linuxOnTop` in `settings.json`.
pub fn verify_on_top() -> Value {
    let Some(win) = main_window() else {
        return json!({ "method": "none", "ok": false, "reason": "Janela do notch ainda não foi criada." });
    };
    let backend = crate::linux::env::get().window_backend.as_str();
    let desktop = crate::linux::env::get().desktop.as_str();

    let mut geometry_info: Option<Value> = None;

    let (method, ok, reason): (&'static str, bool, String) = if is_layer_win(&win) {
        ("layer-shell", true, "Camada Overlay do Wayland (zwlr_layer_shell_v1) ativa.".into())
    } else if matches!(backend, "x11" | "xwayland") {
        let m = if backend == "xwayland" { "xwayland" } else { "x11" };
        let confirmed = x11_has_above(&win);
        if confirmed {
            (m, true, "O gerenciador de janelas confirmou _NET_WM_STATE_ABOVE.".into())
        } else {
            (m, false, "O gerenciador de janelas não manteve _NET_WM_STATE_ABOVE.".into())
        }
    } else if desktop == "gnome" {
        if crate::linux::gnome_ext::ping().is_some() {
            let above = crate::linux::gnome_ext::is_above("Hawk");
            let mut actual = crate::linux::gnome_ext::get_geometry("Hawk");
            let mut expected = None;
            let mut geo_ok = false;
            if let Some((_, _, ex, ey, ew, eh)) = target_geometry() {
                let (ex_i, ey_i, ew_i, eh_i) = (ex.round() as i32, ey.round() as i32, ew.round() as i32, eh.round() as i32);
                expected = Some([ex_i, ey_i, ew_i, eh_i]);
                let needs_apply = actual.map_or(true, |a| (a.x - ex_i).abs() > 4 || (a.y - ey_i).abs() > 4);
                if needs_apply {
                    if let Some(applied) = crate::linux::gnome_ext::set_geometry("Hawk", ex_i, ey_i, ew_i, eh_i) {
                        actual = Some(applied);
                    }
                }
                geo_ok = actual.map_or(false, |a| (a.x - ex_i).abs() <= 4 && (a.y - ey_i).abs() <= 4);
            }
            geometry_info = Some(json!({
                "ok": geo_ok,
                "expected": expected,
                "actual": actual.map(|r| [r.x, r.y, r.w, r.h]),
            }));
            if above && geo_ok {
                let pos = actual.map(|r| format!("{}x{} em ({}, {})", r.w, r.h, r.x, r.y)).unwrap_or_default();
                ("gnome-extension", true, format!("Extensão Hawk Shell ativa: IsAbove OK e SetGeometry aplicado ({pos})."))
            } else if !above {
                ("gnome-extension", false, "Extensão respondeu ao D-Bus, mas IsAbove retornou falso para a janela.".into())
            } else {
                ("gnome-extension", false, "IsAbove OK, mas SetGeometry não posicionou a janela na borda esperada.".into())
            }
        } else {
            ("fallback", false, "No GNOME Wayland nativo, sem a extensão ativa e fora do XWayland, o sistema bloqueia janelas sempre no topo.".into())
        }
    } else {
        ("fallback", false, "Este compositor Wayland não aceita layer-shell; a janela comum pode ficar atrás de outros apps.".into())
    };

    let prev_user = {
        let s = settings().lock().unwrap();
        s.get("linuxOnTop")
            .and_then(|v| v.get("userConfirmed"))
            .and_then(Value::as_bool)
            .unwrap_or(false)
    };
    let mut record = json!({
        "method": method,
        "ok": ok,
        "reason": reason,
        "confirmedAt": core::now_ms(),
        "userConfirmed": prev_user,
    });
    if let Some(g) = geometry_info {
        record["geometry"] = g;
    }
    settings().lock().unwrap().insert("linuxOnTop".into(), record.clone());
    crate::settings::save();
    emit("linux-ontop", record.clone());
    record
}

pub fn create_window() -> tauri::Result<()> {
    let app = core::app();
    let use_layer_shell = crate::linux::env::uses_wayland_gtk()
        && crate::linux::layer_shell::is_supported();

    let win = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("renderer/index.html".into()))
        .title("Hawk")
        .inner_size(WIN_W, WIN_H)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .visible(!use_layer_shell) // layer-shell MUST initialize before GTK maps the surface
        .build()?;

    if use_layer_shell {
        let w = win.clone();
        let dock = DOCK.lock().unwrap().or_else(|| {
            let m = core::app().primary_monitor().ok().flatten()?;
            let wa = work_area(&m);
            Some((wa.x + wa.w / 2.0, wa.y))
        });
        let (left_margin, top_edge) = if let Some(pt) = dock.and_then(|p| monitor_at(p.0, p.1).map(|m| (p, work_area(&m)))) {
            let (p, wa) = pt;
            let (edge, x, _) = dock_bounds(p, &wa, WIN_W * wa.scale, WIN_H * wa.scale);
            (((x - wa.x) / wa.scale).round() as i32, edge == "top")
        } else {
            (200, true)
        };
        let _ = on_main(move || {
            let _ = crate::linux::layer_shell::init_notch(&w, top_edge, left_margin, 0);
            let _ = w.show();
        });
    } else {
        strip_frame(&win, false);
    }

    win.on_window_event(|e| {
        if let tauri::WindowEvent::DragDrop(d) = e {
            let (phase, paths) = match d {
                tauri::DragDropEvent::Enter { paths, .. } => ("enter", paths.clone()),
                tauri::DragDropEvent::Drop { paths, .. } => ("drop", paths.clone()),
                tauri::DragDropEvent::Leave => ("leave", Vec::new()),
                _ => return,
            };
            if crate::conv::enabled() {
                emit("conv-drag", json!({ "phase": phase, "paths": paths }));
            }
        }
    });

    place_window();
    apply_input_region(&[(0.0, 0.0, WIN_W, 44.0)]);

    let _ = settings();
    if !is_composited() {
        emit("linux-compositor", json!({ "composited": false }));
    }

    // Verify "always on top" shortly after mapping; open guide automatically on first run or if failing
    let first_run = settings().lock().unwrap().get("linuxOnTop").map_or(true, |v| v.is_null());
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(650));
        if crate::linux::env::get().desktop == "gnome" && crate::linux::env::uses_wayland_gtk() {
            crate::linux::gnome_ext::set_game_mode(core::flag("gameMode"));
        }
        let res = verify_on_top();
        let ok = res.get("ok").and_then(Value::as_bool).unwrap_or(false);
        if !ok {
            if first_run {
                crate::linux::onboarding::open();
            } else {
                emit("linux-ontop-warn", res);
            }
        }
    });

    if crate::linux::env::uses_x11_gtk() {
        std::thread::spawn(|| {
            loop {
                std::thread::sleep(Duration::from_millis(500));
                if DRAGGING.load(Ordering::Relaxed) || WANTS.load(Ordering::Relaxed) {
                    continue;
                }
                if !core::flag("gameMode") {
                    if GAME_HIDDEN.swap(false, Ordering::SeqCst) {
                        apply_x11_game_hidden(false);
                    }
                    continue;
                }
                let hidden = is_x11_foreground_fullscreen();
                if GAME_HIDDEN.swap(hidden, Ordering::SeqCst) != hidden {
                    apply_x11_game_hidden(hidden);
                }
            }
        });
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MON1: MonRect = MonRect { x: 0, y: 0, w: 1920, h: 1080 };
    const MON2: MonRect = MonRect { x: 1920, y: 0, w: 1920, h: 1080 };
    const FS: u32 = 100;
    const OTHER: u32 = 200;

    #[test]
    fn x11_fullscreen_decision_handles_states_monitor_and_own_windows() {
        assert!(is_x11_fullscreen(55, &[10, 11], &[OTHER, FS], FS, Some(MON1), Some(MON1)));
        assert!(!is_x11_fullscreen(55, &[10, 11], &[OTHER], FS, Some(MON1), Some(MON1)));
        assert!(!is_x11_fullscreen(55, &[10, 11], &[], FS, Some(MON1), Some(MON1)));
        // Fullscreen on second monitor does not hide notch on monitor 1
        assert!(!is_x11_fullscreen(55, &[10, 11], &[FS], FS, Some(MON2), Some(MON1)));
        // Own Hawk windows or missing monitor/xid never trigger
        assert!(!is_x11_fullscreen(10, &[10, 11], &[FS], FS, Some(MON1), Some(MON1)));
        assert!(!is_x11_fullscreen(0, &[10, 11], &[FS], FS, Some(MON1), Some(MON1)));
        assert!(!is_x11_fullscreen(55, &[10, 11], &[FS], FS, None, Some(MON1)));
    }
}
