//! Detects the Linux desktop environment, display server (X11/Wayland), portals,
//! compositor support, firewall tools, and runtime packaging once at startup.

use serde_json::{json, Value};
use std::process::Command;
use std::sync::OnceLock;

#[derive(Clone, Debug)]
pub struct EnvInfo {
    pub session: String,        // real display session: "wayland" | "x11" | "unknown"
    pub window_backend: String, // active GTK backend: "wayland" | "xwayland" | "x11" | "unknown"
    pub desktop: String,        // "gnome" | "kde" | "cinnamon" | "xfce" | "sway" | "hyprland" | "cosmic" | "mate" | "outro"
    pub version: String,        // e.g. "46.2" or "6.1.5"
    pub distro: String,         // "ubuntu" | "debian" | "fedora" | "arch" | ...
    pub distro_name: String,    // pretty name
    pub package_format: String, // "appimage" | "deb" | "dev"
    pub portal_global_shortcuts: bool,
    pub portal_input_capture: bool,
    pub portal_remote_desktop: bool,
    pub portal_screen_cast: bool,
    pub portal_screenshot: bool,
    pub ufw_present: bool,
    pub firewalld_present: bool,
    pub bluez_present: bool,
    pub upower_present: bool,
}

static ENV: OnceLock<EnvInfo> = OnceLock::new();

pub fn get() -> &'static EnvInfo {
    ENV.get_or_init(detect)
}

pub fn is_wayland_session() -> bool {
    get().session == "wayland"
}

pub fn uses_wayland_gtk() -> bool {
    get().window_backend == "wayland"
}

pub fn uses_x11_gtk() -> bool {
    matches!(get().window_backend.as_str(), "x11" | "xwayland")
}

/// Called in `main()` BEFORE GTK/Tauri initializes:
/// On GNOME Wayland (without `linuxUseGnomeExtension = true` and when not explicitly overridden),
/// forces `GDK_BACKEND=x11` so the notch runs on XWayland where always-on-top, positioning, and click-through work automatically.
pub fn configure_pre_gtk() {
    if std::env::var("GDK_BACKEND").is_ok() {
        return;
    }
    let session_type = std::env::var("XDG_SESSION_TYPE").unwrap_or_default().to_ascii_lowercase();
    let has_wayland = std::env::var("WAYLAND_DISPLAY").map_or(false, |v| !v.is_empty());
    let is_wayland = session_type == "wayland" || (session_type.is_empty() && has_wayland);
    if !is_wayland {
        return;
    }
    let cur = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_ascii_lowercase();
    let sess = std::env::var("DESKTOP_SESSION").unwrap_or_default().to_ascii_lowercase();
    let is_gnome = cur.contains("gnome") || sess.contains("gnome");
    if !is_gnome {
        return;
    }
    // Check saved user preference in settings.json before Tauri starts
    let wants_extension = std::fs::read_to_string(crate::core::user_file("settings.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.get("linuxUseGnomeExtension").and_then(Value::as_bool))
        .unwrap_or(false);
    if !wants_extension && std::env::var("DISPLAY").map_or(false, |d| !d.is_empty()) {
        std::env::set_var("GDK_BACKEND", "x11");
    }
}

fn cmd_stdout(bin: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(bin).args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if s.is_empty() { None } else { Some(s) }
}

fn has_bin(name: &str) -> bool {
    if let Ok(path) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path) {
            if dir.join(name).is_file() {
                return true;
            }
        }
    }
    matches!(name, "ufw" if std::path::Path::new("/usr/sbin/ufw").exists())
}

fn detect() -> EnvInfo {
    let gdk_backend = std::env::var("GDK_BACKEND").unwrap_or_default().to_ascii_lowercase();
    let xdg_sess = std::env::var("XDG_SESSION_TYPE").unwrap_or_default().to_ascii_lowercase();
    let has_wayland = std::env::var("WAYLAND_DISPLAY").map_or(false, |v| !v.is_empty());
    let has_x11 = std::env::var("DISPLAY").map_or(false, |v| !v.is_empty());

    // Real user session (unaffected by GDK_BACKEND=x11)
    let session = if xdg_sess == "wayland" || (xdg_sess.is_empty() && has_wayland) {
        "wayland".to_string()
    } else if xdg_sess == "x11" || has_x11 {
        "x11".to_string()
    } else {
        "unknown".to_string()
    };

    // Effective GTK window backend
    let window_backend = if session == "wayland" && gdk_backend == "x11" {
        "xwayland".to_string()
    } else if gdk_backend == "x11" {
        "x11".to_string()
    } else {
        session.clone()
    };

    let cur = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_ascii_lowercase();
    let dsess = std::env::var("DESKTOP_SESSION").unwrap_or_default().to_ascii_lowercase();
    let combined = format!("{cur}:{dsess}");

    let desktop = if combined.contains("hyprland") || std::env::var("HYPRLAND_INSTANCE_SIGNATURE").is_ok() {
        "hyprland"
    } else if combined.contains("sway") || std::env::var("SWAYSOCK").is_ok() {
        "sway"
    } else if combined.contains("cosmic") {
        "cosmic"
    } else if combined.contains("kde") || combined.contains("plasma") {
        "kde"
    } else if combined.contains("cinnamon") || combined.contains("x-cinnamon") {
        "cinnamon"
    } else if combined.contains("xfce") {
        "xfce"
    } else if combined.contains("mate") {
        "mate"
    } else if combined.contains("gnome") {
        "gnome"
    } else {
        "outro"
    }
    .to_string();

    let version = match desktop.as_str() {
        "gnome" => cmd_stdout("gnome-shell", &["--version"])
            .and_then(|s| s.split_whitespace().last().map(String::from))
            .unwrap_or_default(),
        "kde" => cmd_stdout("plasmashell", &["--version"])
            .and_then(|s| s.split_whitespace().last().map(String::from))
            .unwrap_or_default(),
        "cinnamon" => cmd_stdout("cinnamon", &["--version"])
            .and_then(|s| s.split_whitespace().last().map(String::from))
            .unwrap_or_default(),
        "xfce" => cmd_stdout("xfce4-session", &["--version"])
            .and_then(|s| s.lines().next().and_then(|l| l.split_whitespace().last()).map(String::from))
            .unwrap_or_default(),
        "sway" => cmd_stdout("sway", &["--version"])
            .and_then(|s| s.split_whitespace().nth(2).map(String::from))
            .unwrap_or_default(),
        _ => String::new(),
    };

    let (distro, distro_name) = parse_os_release();

    let package_format = if std::env::var("APPIMAGE").map_or(false, |v| !v.is_empty()) {
        "appimage"
    } else if std::env::current_exe()
        .ok()
        .map_or(false, |p| p.starts_with("/usr/"))
    {
        "deb"
    } else {
        "dev"
    }
    .to_string();

    // Probe D-Bus session portals via introspection XML on /org/freedesktop/portal/desktop
    let portal_xml = zbus::blocking::Connection::session()
        .ok()
        .and_then(|conn| {
            conn.call_method(
                Some("org.freedesktop.portal.Desktop"),
                "/org/freedesktop/portal/desktop",
                Some("org.freedesktop.DBus.Introspectable"),
                "Introspect",
                &(),
            )
            .ok()
        })
        .and_then(|msg| msg.body().deserialize::<String>().ok())
        .unwrap_or_default();

    let sys_conn = zbus::blocking::Connection::system().ok();
    let has_sys_name = |name: &str| -> bool {
        sys_conn.as_ref().map_or(false, |c| {
            c.call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "NameHasOwner",
                &(name,),
            )
            .ok()
            .and_then(|m| m.body().deserialize::<bool>().ok())
            .unwrap_or(false)
        })
    };

    EnvInfo {
        session,
        window_backend,
        desktop,
        version,
        distro,
        distro_name,
        package_format,
        portal_global_shortcuts: portal_xml.contains("org.freedesktop.portal.GlobalShortcuts"),
        portal_input_capture: portal_xml.contains("org.freedesktop.portal.InputCapture"),
        portal_remote_desktop: portal_xml.contains("org.freedesktop.portal.RemoteDesktop"),
        portal_screen_cast: portal_xml.contains("org.freedesktop.portal.ScreenCast"),
        portal_screenshot: portal_xml.contains("org.freedesktop.portal.Screenshot"),
        ufw_present: has_bin("ufw"),
        firewalld_present: has_bin("firewall-cmd"),
        bluez_present: has_sys_name("org.bluez"),
        upower_present: has_sys_name("org.freedesktop.UPower"),
    }
}

fn parse_os_release() -> (String, String) {
    let raw = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let mut id = String::new();
    let mut pretty = String::new();
    for line in raw.lines() {
        if let Some(rest) = line.strip_prefix("ID=") {
            id = rest.trim().trim_matches('"').to_ascii_lowercase();
        } else if let Some(rest) = line.strip_prefix("PRETTY_NAME=") {
            pretty = rest.trim().trim_matches('"').to_string();
        }
    }
    if id.is_empty() {
        id = "linux".to_string();
    }
    if pretty.is_empty() {
        pretty = "Linux".to_string();
    }
    (id, pretty)
}

pub fn find_in_path(bin: &str) -> Option<std::path::PathBuf> {
    if bin.contains('/') {
        let p = std::path::PathBuf::from(bin);
        return is_exec(&p).then_some(p);
    }
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let cand = dir.join(bin);
        if is_exec(&cand) {
            return Some(cand);
        }
    }
    None
}

fn is_exec(p: &std::path::Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).map_or(false, |m| m.is_file() && (m.permissions().mode() & 0o111) != 0)
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum DistroFamily {
    Apt,
    Dnf,
    Pacman,
    Unknown,
}

pub fn distro_family(distro: &str) -> DistroFamily {
    match distro.trim().to_ascii_lowercase().as_str() {
        "ubuntu" | "debian" | "linuxmint" | "pop" | "elementary" | "zorin" | "kali" | "neon" => DistroFamily::Apt,
        "fedora" | "rhel" | "centos" | "rocky" | "almalinux" | "nobara" => DistroFamily::Dnf,
        "arch" | "manjaro" | "endeavouros" | "garuda" | "cachyos" => DistroFamily::Pacman,
        _ => DistroFamily::Unknown,
    }
}

pub fn distro_install_command(distro: &str, pkgs: &[&str]) -> Option<String> {
    if pkgs.is_empty() {
        return None;
    }
    let joined = pkgs.join(" ");
    match distro_family(distro) {
        DistroFamily::Apt => Some(format!("sudo apt install -y {joined}")),
        DistroFamily::Dnf => Some(format!("sudo dnf install -y {joined}")),
        DistroFamily::Pacman => Some(format!("sudo pacman -S --noconfirm {joined}")),
        DistroFamily::Unknown => None,
    }
}

/// Executes a fixed root script via `pkexec sh -c`, optionally streaming `stdin_data` (avoids `/tmp` files).
pub fn run_pkexec(script: &str, stdin_data: Option<&[u8]>) -> Result<(), String> {
    use std::io::Write;
    use std::process::Stdio;
    let mut child = Command::new("pkexec")
        .args(["sh", "-c", script])
        .stdin(if stdin_data.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("pkexec indisponível: {e}"))?;
    if let Some(bytes) = stdin_data {
        if let Some(mut sin) = child.stdin.take() {
            sin.write_all(bytes).map_err(|e| e.to_string())?;
        }
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if err.is_empty() {
            "Permissão negada ou pkexec cancelado".into()
        } else {
            err
        })
    }
}

/// Installs distro packages via `pkexec` without invoking a shell or writing temp files.
pub fn install_packages(pkgs: &[&str]) -> Result<(), String> {
    use std::process::Stdio;
    if pkgs.is_empty() {
        return Err("Nenhum pacote informado".into());
    }
    for p in pkgs {
        let ok = !p.is_empty()
            && !p.starts_with('-')
            && p.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '+'));
        if !ok {
            return Err(format!("Nome de pacote inválido: {p}"));
        }
    }
    let mut cmd = Command::new("pkexec");
    match distro_family(&get().distro) {
        DistroFamily::Apt => {
            cmd.args(["apt-get", "install", "-y"]).args(pkgs);
        }
        DistroFamily::Dnf => {
            cmd.args(["dnf", "install", "-y"]).args(pkgs);
        }
        DistroFamily::Pacman => {
            cmd.args(["pacman", "-S", "--noconfirm"]).args(pkgs);
        }
        DistroFamily::Unknown => {
            return Err("Distribuição não reconhecida para instalação automática".into());
        }
    }
    let out = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("pkexec indisponível: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if err.is_empty() {
            "Instalação cancelada ou falhou".into()
        } else {
            err
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distro_install_commands_for_apt_dnf_pacman() {
        let pkgs = &["tesseract-ocr", "tesseract-ocr-por"];
        assert_eq!(
            distro_install_command("ubuntu", pkgs).as_deref(),
            Some("sudo apt install -y tesseract-ocr tesseract-ocr-por")
        );
        assert_eq!(
            distro_install_command("debian", pkgs).as_deref(),
            Some("sudo apt install -y tesseract-ocr tesseract-ocr-por")
        );
        assert_eq!(
            distro_install_command("fedora", &["tesseract", "tesseract-langpack-por"]).as_deref(),
            Some("sudo dnf install -y tesseract tesseract-langpack-por")
        );
        assert_eq!(
            distro_install_command("arch", &["tesseract", "tesseract-data-por"]).as_deref(),
            Some("sudo pacman -S --noconfirm tesseract tesseract-data-por")
        );
        assert_eq!(distro_install_command("void", pkgs), None);
    }
}

pub fn platform_info() -> Value {
    let e = get();
    let secret_service = !crate::secure::using_fallback();
    let layer_shell = uses_wayland_gtk() && crate::linux::layer_shell::is_supported();
    let composited = if uses_wayland_gtk() {
        true
    } else {
        crate::linux::window::is_composited()
    };
    let on_top = crate::core::settings()
        .lock()
        .unwrap()
        .get("linuxOnTop")
        .cloned()
        .unwrap_or(Value::Null);
    let xwayland_mode = e.window_backend == "xwayland";
    let ext_installed = crate::linux::gnome_ext::is_installed();
    let ext_active = if e.desktop == "gnome" {
        crate::linux::gnome_ext::ping().is_some()
    } else {
        false
    };
    let game_mode = if layer_shell {
        "layer"
    } else if uses_x11_gtk() && e.session == "x11" {
        "x11"
    } else if e.desktop == "gnome" && ext_active && crate::linux::gnome_ext::supports_game_mode() {
        "gnome-ext"
    } else {
        "limitado"
    };

    json!({
        "os": "linux",
        "session": e.session,
        "windowBackend": e.window_backend,
        "rawWayland": e.session == "wayland",
        "xwayland": xwayland_mode,
        "desktop": e.desktop,
        "version": e.version,
        "distro": e.distro,
        "distroName": e.distro_name,
        "packageFormat": e.package_format,
        "theme": crate::linux::theme::current_theme(),
        "gnomeExtension": {
            "installed": ext_installed,
            "active": ext_active,
        },
        "features": {
            "compositor": composited,
            "layerShell": layer_shell,
            "gameMode": game_mode,
            "portalGlobalShortcuts": e.portal_global_shortcuts,
            "portalInputCapture": e.portal_input_capture,
            "portalRemoteDesktop": e.portal_remote_desktop,
            "portalScreenCast": e.portal_screen_cast,
            "portalScreenshot": e.portal_screenshot,
            "secretService": secret_service,
            "ufw": e.ufw_present,
            "firewalld": e.firewalld_present,
            "bluez": e.bluez_present,
            "upower": e.upower_present,
            "udevDonglePermissionNeeded": crate::dongles::needs_udev_permission(),
            "ocr": crate::ocr::availability(),
        },
        "onTop": on_top,
    })
}
