//! Linux equivalent of `devkit::place`: positions/maximizes/topmosts windows on X11 and Wayland.

use tauri::{PhysicalPosition, PhysicalSize, WebviewWindow};

pub(crate) fn place(
    w: &WebviewWindow,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    maximized: bool,
    topmost: bool,
) {
    let on_top = topmost && !maximized;
    let _ = w.set_always_on_top(on_top);
    let _ = w.set_size(PhysicalSize::new(width.max(1) as u32, height.max(1) as u32));
    let _ = w.set_position(PhysicalPosition::new(x, y));
    if on_top {
        crate::linux::window::keep_on_top(w);
    }
}
