//! "Iniciar com o Windows" / "Iniciar com o sistema":
//! - Windows: `Hawk.lnk` shortcut in the user's Startup folder, started with `--autostart`.
//! - Linux: `~/.config/autostart/hawk.desktop` pointing at `$APPIMAGE` (or `current_exe()`) with `--autostart`.

use crate::core;
use crate::{settings, tray};
use std::path::PathBuf;

#[cfg(windows)]
mod platform {
    use super::*;
    use std::os::windows::process::CommandExt;
    const NO_WINDOW: u32 = 0x0800_0000;

    fn startup_dir() -> PathBuf {
        let appdata = std::env::var("APPDATA").map(PathBuf::from).unwrap_or_default();
        appdata.join("Microsoft").join("Windows").join("Start Menu").join("Programs").join("Startup")
    }
    fn link() -> PathBuf { startup_dir().join("Hawk.lnk") }
    pub fn is_on() -> bool { link().exists() }

    fn write_link(path: &std::path::Path) -> bool {
        let exe = std::env::current_exe().unwrap_or_default();
        let dir = exe.parent().map(|p| p.to_path_buf()).unwrap_or_default();
        let q = |p: &std::path::Path| p.to_string_lossy().replace('\'', "''");
        let script = format!(
            "$s = (New-Object -ComObject WScript.Shell).CreateShortcut('{}'); $s.TargetPath = '{}'; $s.Arguments = '--autostart'; \
             $s.WorkingDirectory = '{}'; $s.IconLocation = '{},0'; $s.Description = 'Hawk'; $s.Save()",
            q(path), q(&exe), q(&dir), q(&exe));
        std::process::Command::new("powershell.exe").args(["-NoProfile", "-Command", &script])
            .creation_flags(NO_WINDOW).status().map(|s| s.success()).unwrap_or(false)
    }

    pub fn set(on: bool) {
        let path = link();
        if on {
            if !write_link(&path) { core::log_launch("autostart: could not create the Startup shortcut"); }
        } else if path.exists() {
            let _ = std::fs::remove_file(&path);
        }
    }

    pub fn refresh_link() {
        if link().exists() { let _ = write_link(&link()); }
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::*;

    fn desktop_file() -> PathBuf {
        let cfg = std::env::var("XDG_CONFIG_HOME")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| core::home().join(".config"));
        cfg.join("autostart").join("hawk.desktop")
    }

    fn exec_path() -> PathBuf {
        std::env::var("APPIMAGE")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::current_exe().ok())
            .unwrap_or_else(|| PathBuf::from("hawk"))
    }

    pub fn escape_desktop_exec_arg(s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        for ch in s.chars() {
            match ch {
                '\\' => out.push_str("\\\\"),
                '"' => out.push_str("\\\""),
                '`' => out.push_str("\\`"),
                '$' => out.push_str("\\$"),
                '%' => out.push_str("%%"),
                _ => out.push(ch),
            }
        }
        out
    }

    pub fn is_on() -> bool { desktop_file().exists() }

    fn write_desktop(path: &std::path::Path) -> bool {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let exe = exec_path();
        let escaped = escape_desktop_exec_arg(&exe.to_string_lossy());
        let content = format!(
            "[Desktop Entry]\nType=Application\nName=Hawk\nComment=Notch inteligente para produtividade e IA\nExec=\"{escaped}\" --autostart\nIcon=hawk\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
        );
        std::fs::write(path, content).is_ok()
    }

    pub fn set(on: bool) {
        let path = desktop_file();
        if on {
            if !write_desktop(&path) {
                core::log_launch("autostart: could not create ~/.config/autostart/hawk.desktop");
            }
        } else if path.exists() {
            let _ = std::fs::remove_file(&path);
        }
    }

    pub fn refresh_link() {
        if desktop_file().exists() {
            let _ = write_desktop(&desktop_file());
        }
    }
}

pub fn is_on() -> bool { platform::is_on() }

pub fn set(on: bool) {
    platform::set(on);
    settings::send();
    tray::update_menu();
}

pub fn refresh_link() { platform::refresh_link(); }

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::platform::escape_desktop_exec_arg;

    #[test]
    fn desktop_exec_escaping_matches_freedesktop_spec() {
        let raw = r#"/home/u ser/App$"Hawk"\100%.AppImage"#;
        assert_eq!(
            escape_desktop_exec_arg(raw),
            r#"/home/u ser/App\$\"Hawk\"\\100%%.AppImage"#
        );
    }
}
