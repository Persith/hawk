//! Manages the Hawk GNOME Shell extension (`hawk@assistentehawk.com.br`) and its D-Bus bridge
//! (`com.assistentehawk.HawkShell`).

use crate::core;
use std::path::PathBuf;
use std::process::Command;

pub const EXT_UUID: &str = "hawk@assistentehawk.com.br";
const DEST_BUS: &str = "com.assistentehawk.HawkShell";
const DEST_PATH: &str = "/com/assistentehawk/HawkShell";

const EMBED_METADATA: &str = include_str!("../../linux/gnome-extension/metadata.json");
const EMBED_EXTENSION: &str = include_str!("../../linux/gnome-extension/extension.js");

pub fn target_dir() -> PathBuf {
    core::home()
        .join(".local")
        .join("share")
        .join("gnome-shell")
        .join("extensions")
        .join(EXT_UUID)
}

pub fn is_installed() -> bool {
    target_dir().join("metadata.json").exists() && target_dir().join("extension.js").exists()
}

/// Copies the GNOME 45+ extension files to `~/.local/share/gnome-shell/extensions/`, ensures user
/// extensions are allowed, and enables `hawk@assistentehawk.com.br`.
pub fn install_and_enable() -> Result<(), String> {
    let dir = target_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Não consegui criar {}: {e}", dir.display()))?;
    std::fs::write(dir.join("metadata.json"), EMBED_METADATA)
        .map_err(|e| format!("Erro ao gravar metadata.json: {e}"))?;
    std::fs::write(dir.join("extension.js"), EMBED_EXTENSION)
        .map_err(|e| format!("Erro ao gravar extension.js: {e}"))?;

    let _ = Command::new("gsettings")
        .args(["set", "org.gnome.shell", "disable-user-extensions", "false"])
        .status();
    let _ = Command::new("gnome-extensions")
        .args(["enable", EXT_UUID])
        .status();
    Ok(())
}

pub fn ping() -> Option<String> {
    let conn = zbus::blocking::Connection::session().ok()?;
    let reply = conn
        .call_method(Some(DEST_BUS), DEST_PATH, Some(DEST_BUS), "Ping", &())
        .ok()?;
    reply.body().deserialize::<String>().ok()
}

#[derive(Clone, Copy, Debug)]
pub struct ExtRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

pub fn set_geometry(title: &str, x: i32, y: i32, w: i32, h: i32) -> Option<ExtRect> {
    let conn = zbus::blocking::Connection::session().ok()?;
    let reply = conn
        .call_method(
            Some(DEST_BUS),
            DEST_PATH,
            Some(DEST_BUS),
            "SetGeometry",
            &(title, x, y, w, h),
        )
        .ok()?;
    let (ok, ax, ay, aw, ah) = reply.body().deserialize::<(bool, i32, i32, i32, i32)>().ok()?;
    ok.then_some(ExtRect { x: ax, y: ay, w: aw, h: ah })
}

pub fn get_geometry(title: &str) -> Option<ExtRect> {
    let conn = zbus::blocking::Connection::session().ok()?;
    let reply = conn
        .call_method(Some(DEST_BUS), DEST_PATH, Some(DEST_BUS), "GetGeometry", &(title,))
        .ok()?;
    let (ok, ax, ay, aw, ah) = reply.body().deserialize::<(bool, i32, i32, i32, i32)>().ok()?;
    ok.then_some(ExtRect { x: ax, y: ay, w: aw, h: ah })
}

pub fn is_above(title: &str) -> bool {
    let Ok(conn) = zbus::blocking::Connection::session() else { return false };
    let Ok(reply) = conn.call_method(Some(DEST_BUS), DEST_PATH, Some(DEST_BUS), "IsAbove", &(title,)) else {
        return false;
    };
    reply.body().deserialize::<bool>().unwrap_or(false)
}

/// Pushes the gameMode toggle to the GNOME Shell extension; returns false cleanly if unsupported/absent.
pub fn set_game_mode(enabled: bool) -> bool {
    let Ok(conn) = zbus::blocking::Connection::session() else { return false };
    let Ok(reply) = conn.call_method(Some(DEST_BUS), DEST_PATH, Some(DEST_BUS), "SetGameMode", &(enabled,)) else {
        return false;
    };
    reply.body().deserialize::<bool>().unwrap_or(false)
}

pub fn supports_game_mode() -> bool {
    let Ok(conn) = zbus::blocking::Connection::session() else { return false };
    let Ok(reply) = conn.call_method(
        Some(DEST_BUS),
        DEST_PATH,
        Some("org.freedesktop.DBus.Introspectable"),
        "Introspect",
        &(),
    ) else {
        return false;
    };
    reply
        .body()
        .deserialize::<String>()
        .map_or(false, |xml| xml.contains("SetGameMode"))
}
