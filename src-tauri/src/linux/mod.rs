//! Linux-specific helper modules for Hawk (only compiled on `target_os = "linux"`).
//! Swapped modules (window, media, devices, etc.) live in `src-tauri/src/linux/<name>.rs`
//! and are mounted once from `main.rs` via `#[cfg_attr(target_os = "linux", path = "...")]`.

pub mod capture;
pub mod devkit;
pub mod env;
pub mod firewall;
pub mod gnome_ext;
pub mod layer_shell;
pub mod net;
pub mod onboarding;
pub mod pulse;
pub mod theme;

pub(crate) use crate::window;

/// Starts Hawk again once this process is gone, then the caller exits. Started earlier, the new Hawk would find
/// this one still holding the single-instance lock, hand over to it and quit, leaving no Hawk at all.
/// AppImage: `$APPIMAGE` (not the /tmp mount); a replaced binary reads "<path> (deleted)" in /proc/self/exe.
/// `GDK_BACKEND` is dropped so `env::configure_pre_gtk` decides again (XWayland or not).
pub fn relaunch_after_exit() {
    let bin = std::env::var_os("APPIMAGE")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| {
            let p = std::env::current_exe().ok()?;
            let s = p.to_string_lossy();
            Some(s.strip_suffix(" (deleted)").map(std::path::PathBuf::from).unwrap_or_else(|| p.clone()))
        });
    let Some(bin) = bin else { return };
    let pid = std::process::id().to_string();
    let _ = std::process::Command::new("sh")
        .args(["-c", "while kill -0 \"$1\" 2>/dev/null; do sleep 0.2; done; exec \"$2\"", "hawk-relaunch", &pid])
        .arg(&bin)
        .env_remove("GDK_BACKEND")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

/// Reveals a `file://` URI using `org.freedesktop.FileManager1.ShowItems`.
pub fn show_items_dbus(uri: &str) -> bool {
    let Ok(conn) = zbus::blocking::Connection::session() else {
        return false;
    };
    let reply = conn.call_method(
        Some("org.freedesktop.FileManager1"),
        "/org/freedesktop/FileManager1",
        Some("org.freedesktop.FileManager1"),
        "ShowItems",
        &(vec![uri], ""),
    );
    reply.is_ok()
}
