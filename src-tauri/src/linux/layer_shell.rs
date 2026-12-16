//! Runtime loader for `libgtk-layer-shell.so.0` (`gtk-layer-shell` 0.7+ on Ubuntu 22.04 and 0.8+ on newer distros).
//! Using `dlopen` keeps the binary runnable on X11/GNOME setups where `libgtk-layer-shell0` is not installed.

use gtk::gdk;
use gtk::glib::translate::ToGlibPtr;
use gtk::prelude::Cast;
use std::ffi::CStr;
use std::os::raw::{c_char, c_int, c_void};
use std::sync::OnceLock;

#[allow(dead_code)]
pub const LAYER_BOTTOM: c_int = 1;
pub const LAYER_TOP: c_int = 2;
pub const LAYER_OVERLAY: c_int = 3;

pub fn desired_layer() -> c_int {
    if crate::core::flag("gameMode") { LAYER_TOP } else { LAYER_OVERLAY }
}

pub const EDGE_LEFT: c_int = 0;
pub const EDGE_RIGHT: c_int = 1;
pub const EDGE_TOP: c_int = 2;
pub const EDGE_BOTTOM: c_int = 3;

pub const KEYBOARD_NONE: c_int = 0;
pub const KEYBOARD_EXCLUSIVE: c_int = 1;
pub const KEYBOARD_ON_DEMAND: c_int = 2;

struct Api {
    init_for_window: unsafe extern "C" fn(*mut c_void),
    is_supported: unsafe extern "C" fn() -> c_int,
    is_layer_window: unsafe extern "C" fn(*mut c_void) -> c_int,
    set_layer: unsafe extern "C" fn(*mut c_void, c_int),
    set_anchor: unsafe extern "C" fn(*mut c_void, c_int, c_int),
    set_margin: unsafe extern "C" fn(*mut c_void, c_int, c_int),
    set_exclusive_zone: unsafe extern "C" fn(*mut c_void, c_int),
    set_keyboard_mode: Option<unsafe extern "C" fn(*mut c_void, c_int)>,
    set_keyboard_interactivity: Option<unsafe extern "C" fn(*mut c_void, c_int)>,
    set_namespace: Option<unsafe extern "C" fn(*mut c_void, *const c_char)>,
    set_monitor: Option<unsafe extern "C" fn(*mut c_void, *mut c_void)>,
}

static API: OnceLock<Option<Api>> = OnceLock::new();

unsafe fn sym(handle: *mut c_void, name: &[u8]) -> Option<*mut c_void> {
    let p = libc::dlsym(handle, name.as_ptr() as *const c_char);
    if p.is_null() { None } else { Some(p) }
}

fn load_api() -> Option<&'static Api> {
    API.get_or_init(|| unsafe {
        let mut handle = std::ptr::null_mut();
        for soname in [b"libgtk-layer-shell.so.0\0".as_slice(), b"libgtk-layer-shell.so\0".as_slice()] {
            handle = libc::dlopen(soname.as_ptr() as *const c_char, libc::RTLD_LAZY | libc::RTLD_LOCAL);
            if !handle.is_null() {
                break;
            }
        }
        if handle.is_null() {
            return None;
        }
        Some(Api {
            init_for_window: std::mem::transmute(sym(handle, b"gtk_layer_init_for_window\0")?),
            is_supported: std::mem::transmute(sym(handle, b"gtk_layer_is_supported\0")?),
            is_layer_window: std::mem::transmute(sym(handle, b"gtk_layer_is_layer_window\0")?),
            set_layer: std::mem::transmute(sym(handle, b"gtk_layer_set_layer\0")?),
            set_anchor: std::mem::transmute(sym(handle, b"gtk_layer_set_anchor\0")?),
            set_margin: std::mem::transmute(sym(handle, b"gtk_layer_set_margin\0")?),
            set_exclusive_zone: std::mem::transmute(sym(handle, b"gtk_layer_set_exclusive_zone\0")?),
            set_keyboard_mode: sym(handle, b"gtk_layer_set_keyboard_mode\0").map(|p| std::mem::transmute(p)),
            set_keyboard_interactivity: sym(handle, b"gtk_layer_set_keyboard_interactivity\0")
                .map(|p| std::mem::transmute(p)),
            set_namespace: sym(handle, b"gtk_layer_set_namespace\0").map(|p| std::mem::transmute(p)),
            set_monitor: sym(handle, b"gtk_layer_set_monitor\0").map(|p| std::mem::transmute(p)),
        })
    })
    .as_ref()
}

pub fn is_supported() -> bool {
    if !crate::linux::env::uses_wayland_gtk() {
        return false;
    }
    if std::env::var("WAYLAND_DISPLAY").map_or(true, |v| v.is_empty()) {
        return false;
    }
    let Some(api) = load_api() else {
        return false;
    };
    unsafe { (api.is_supported)() != 0 }
}

pub fn init_notch(win: &tauri::WebviewWindow, top_edge: bool, left_margin: i32, y_margin: i32) -> bool {
    let Some(api) = load_api() else { return false };
    let Ok(app_win) = win.gtk_window() else { return false };
    let gtk_win: &gtk::Window = app_win.upcast_ref();
    let ptr: *mut gtk::ffi::GtkWindow = gtk_win.to_glib_none().0;
    let raw = ptr as *mut c_void;
    unsafe {
        if (api.is_supported)() == 0 {
            return false;
        }
        if (api.is_layer_window)(raw) == 0 {
            (api.init_for_window)(raw);
        }
        (api.set_layer)(raw, desired_layer());
        if let Some(ns) = api.set_namespace {
            let name = CStr::from_bytes_with_nul_unchecked(b"hawk\0");
            ns(raw, name.as_ptr());
        }
        (api.set_exclusive_zone)(raw, 0);
        if let Some(km) = api.set_keyboard_mode {
            km(raw, KEYBOARD_ON_DEMAND);
        } else if let Some(ki) = api.set_keyboard_interactivity {
            ki(raw, 1);
        }
        (api.set_anchor)(raw, EDGE_TOP, if top_edge { 1 } else { 0 });
        (api.set_anchor)(raw, EDGE_BOTTOM, if top_edge { 0 } else { 1 });
        (api.set_anchor)(raw, EDGE_LEFT, 1);
        (api.set_anchor)(raw, EDGE_RIGHT, 0);
        (api.set_margin)(raw, EDGE_LEFT, left_margin.max(0));
        (api.set_margin)(raw, if top_edge { EDGE_TOP } else { EDGE_BOTTOM }, y_margin.max(0));
        (api.is_layer_window)(raw) != 0
    }
}

pub fn move_notch(win: &tauri::WebviewWindow, top_edge: bool, left_margin: i32, y_margin: i32) -> bool {
    let Some(api) = load_api() else { return false };
    let Ok(app_win) = win.gtk_window() else { return false };
    let gtk_win: &gtk::Window = app_win.upcast_ref();
    let ptr: *mut gtk::ffi::GtkWindow = gtk_win.to_glib_none().0;
    let raw = ptr as *mut c_void;
    unsafe {
        if (api.is_layer_window)(raw) == 0 {
            return false;
        }
        (api.set_anchor)(raw, EDGE_TOP, if top_edge { 1 } else { 0 });
        (api.set_anchor)(raw, EDGE_BOTTOM, if top_edge { 0 } else { 1 });
        (api.set_margin)(raw, EDGE_LEFT, left_margin.max(0));
        (api.set_margin)(raw, if top_edge { EDGE_TOP } else { EDGE_BOTTOM }, y_margin.max(0));
        true
    }
}

pub fn init_right_note(win: &tauri::WebviewWindow, top_margin: i32) -> bool {
    let Some(api) = load_api() else { return false };
    let Ok(app_win) = win.gtk_window() else { return false };
    let gtk_win: &gtk::Window = app_win.upcast_ref();
    let ptr: *mut gtk::ffi::GtkWindow = gtk_win.to_glib_none().0;
    let raw = ptr as *mut c_void;
    unsafe {
        if (api.is_supported)() == 0 {
            return false;
        }
        if (api.is_layer_window)(raw) == 0 {
            (api.init_for_window)(raw);
        }
        (api.set_layer)(raw, desired_layer());
        (api.set_exclusive_zone)(raw, 0);
        if let Some(km) = api.set_keyboard_mode {
            km(raw, KEYBOARD_ON_DEMAND);
        }
        (api.set_anchor)(raw, EDGE_TOP, 1);
        (api.set_anchor)(raw, EDGE_RIGHT, 1);
        (api.set_anchor)(raw, EDGE_LEFT, 0);
        (api.set_anchor)(raw, EDGE_BOTTOM, 0);
        (api.set_margin)(raw, EDGE_RIGHT, 0);
        (api.set_margin)(raw, EDGE_TOP, top_margin.max(0));
        (api.is_layer_window)(raw) != 0
    }
}

pub fn is_layer_window(win: &tauri::WebviewWindow) -> bool {
    let Some(api) = load_api() else { return false };
    let Ok(app_win) = win.gtk_window() else { return false };
    let gtk_win: &gtk::Window = app_win.upcast_ref();
    let ptr: *mut gtk::ffi::GtkWindow = gtk_win.to_glib_none().0;
    let raw = ptr as *mut c_void;
    unsafe { (api.is_layer_window)(raw) != 0 }
}

pub fn set_window_layer(win: &tauri::WebviewWindow, layer: c_int) -> bool {
    let Some(api) = load_api() else { return false };
    let Ok(app_win) = win.gtk_window() else { return false };
    let gtk_win: &gtk::Window = app_win.upcast_ref();
    let ptr: *mut gtk::ffi::GtkWindow = gtk_win.to_glib_none().0;
    let raw = ptr as *mut c_void;
    unsafe {
        if (api.is_layer_window)(raw) == 0 {
            return false;
        }
        (api.set_layer)(raw, layer);
        true
    }
}

/// Initializes a raw `gtk::Window` as a fullscreen layer-shell `Overlay` bound to `monitor`.
pub fn init_fullscreen_overlay(
    gtk_win: &gtk::Window,
    monitor: Option<&gdk::Monitor>,
    keyboard_exclusive: bool,
) -> bool {
    let Some(api) = load_api() else { return false };
    if !crate::linux::env::uses_wayland_gtk() {
        return false;
    }
    let ptr: *mut gtk::ffi::GtkWindow = gtk_win.to_glib_none().0;
    let raw = ptr as *mut c_void;
    unsafe {
        if (api.is_supported)() == 0 {
            return false;
        }
        if (api.is_layer_window)(raw) == 0 {
            (api.init_for_window)(raw);
        }
        (api.set_layer)(raw, LAYER_OVERLAY);
        if let (Some(sm), Some(m)) = (api.set_monitor, monitor) {
            let m_ptr: *mut gdk::ffi::GdkMonitor = m.to_glib_none().0;
            sm(raw, m_ptr as *mut c_void);
        }
        if let Some(ns) = api.set_namespace {
            let name = CStr::from_bytes_with_nul_unchecked(b"hawk-overlay\0");
            ns(raw, name.as_ptr());
        }
        (api.set_exclusive_zone)(raw, -1);
        let kb = if keyboard_exclusive { KEYBOARD_EXCLUSIVE } else { KEYBOARD_ON_DEMAND };
        if let Some(km) = api.set_keyboard_mode {
            km(raw, kb);
        } else if let Some(ki) = api.set_keyboard_interactivity {
            ki(raw, 1);
        }
        for edge in [EDGE_TOP, EDGE_BOTTOM, EDGE_LEFT, EDGE_RIGHT] {
            (api.set_anchor)(raw, edge, 1);
            (api.set_margin)(raw, edge, 0);
        }
        (api.is_layer_window)(raw) != 0
    }
}

/// Places a floating `WebviewWindow` (such as the picker magnifier) on `LAYER_OVERLAY` at `(x, y)`.
pub fn place_overlay_popup(
    win: &tauri::WebviewWindow,
    monitor: Option<&gdk::Monitor>,
    x: i32,
    y: i32,
) -> bool {
    let Some(api) = load_api() else { return false };
    if !crate::linux::env::uses_wayland_gtk() {
        return false;
    }
    let Ok(app_win) = win.gtk_window() else { return false };
    let gtk_win: &gtk::Window = app_win.upcast_ref();
    let ptr: *mut gtk::ffi::GtkWindow = gtk_win.to_glib_none().0;
    let raw = ptr as *mut c_void;
    unsafe {
        if (api.is_supported)() == 0 {
            return false;
        }
        if (api.is_layer_window)(raw) == 0 {
            (api.init_for_window)(raw);
        }
        (api.set_layer)(raw, LAYER_OVERLAY);
        if let (Some(sm), Some(m)) = (api.set_monitor, monitor) {
            let m_ptr: *mut gdk::ffi::GdkMonitor = m.to_glib_none().0;
            sm(raw, m_ptr as *mut c_void);
        }
        if let Some(ns) = api.set_namespace {
            let name = CStr::from_bytes_with_nul_unchecked(b"hawk-picker\0");
            ns(raw, name.as_ptr());
        }
        (api.set_exclusive_zone)(raw, -1);
        if let Some(km) = api.set_keyboard_mode {
            km(raw, KEYBOARD_NONE);
        }
        (api.set_anchor)(raw, EDGE_TOP, 1);
        (api.set_anchor)(raw, EDGE_LEFT, 1);
        (api.set_anchor)(raw, EDGE_RIGHT, 0);
        (api.set_anchor)(raw, EDGE_BOTTOM, 0);
        (api.set_margin)(raw, EDGE_LEFT, x.max(0));
        (api.set_margin)(raw, EDGE_TOP, y.max(0));
        (api.is_layer_window)(raw) != 0
    }
}
