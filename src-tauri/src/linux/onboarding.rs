//! "Deixar o Hawk sempre no topo": Linux onboarding & diagnostic guide window (`ui/onboarding-linux/`).

use crate::core::{self, emit, settings};
use serde_json::{json, Value};
use std::process::Command;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

pub const LABEL: &str = "onboarding-linux";

pub fn open() {
    let app = core::app();
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.show();
        let _ = w.unminimize();
        crate::window::take_focus(&w);
        return;
    }
    let built = WebviewWindowBuilder::new(
        app,
        LABEL,
        WebviewUrl::App("onboarding-linux/onboarding.html".into()),
    )
    .title("Hawk · Sempre no topo no Linux")
    .inner_size(620.0, 620.0)
    .min_inner_size(500.0, 440.0)
    .resizable(true)
    .center()
    .decorations(false)
    .shadow(false)
    .build();
    match built {
        Ok(w) => {
            crate::window::strip_frame(&w, true);
            crate::window::take_focus(&w);
        }
        Err(e) => core::log_launch(&format!("onboarding-linux window: {e}")),
    }
}

pub fn close() {
    if let Some(w) = core::app().get_webview_window(LABEL) {
        let _ = w.close();
    }
}

pub fn minimize() {
    if let Some(w) = core::app().get_webview_window(LABEL) {
        let _ = w.minimize();
    }
}

pub fn dispatch(channel: &str, args: &[Value]) -> Value {
    let arg = |i: usize| args.get(i).unwrap_or(&Value::Null);
    let _s = |i: usize| arg(i).as_str().unwrap_or("").to_string();
    match channel {
        "linux-onb-open" => {
            std::thread::spawn(open);
            Value::Null
        }
        "linux-onb-close" => {
            close();
            Value::Null
        }
        "linux-onb-min" => {
            minimize();
            Value::Null
        }
        "linux-onb-verify" => crate::linux::window::verify_on_top(),
        "linux-onb-user-confirm" => {
            let confirmed = arg(0).as_bool().unwrap_or(false);
            {
                let mut st = settings().lock().unwrap();
                let mut cur = st.get("linuxOnTop").cloned().unwrap_or_else(|| json!({}));
                if let Some(obj) = cur.as_object_mut() {
                    obj.insert("userConfirmed".into(), Value::Bool(confirmed));
                    obj.insert("confirmedAt".into(), json!(core::now_ms()));
                }
                st.insert("linuxOnTop".into(), cur.clone());
                emit("linux-ontop", cur);
            }
            crate::settings::save();
            json!({ "ok": true })
        }
        "linux-onb-gnome-install" => match crate::linux::gnome_ext::install_and_enable() {
            Ok(()) => json!({ "ok": true }),
            Err(e) => json!({ "ok": false, "error": e }),
        },
        "linux-onb-gnome-logout" => {
            let _ = Command::new("gnome-session-quit").arg("--logout").spawn();
            json!({ "ok": true })
        }
        "linux-onb-gnome-ext-app" => {
            for bin in ["gnome-extensions-app", "extension-manager"] {
                if Command::new(bin).spawn().is_ok() {
                    return json!({ "ok": true });
                }
            }
            if Command::new("flatpak")
                .args(["run", "com.mattjakeman.ExtensionManager"])
                .spawn()
                .is_ok()
            {
                return json!({ "ok": true });
            }
            core::open_url("https://extensions.gnome.org/local/");
            json!({ "ok": true })
        }
        "linux-onb-gnome-appindicator" => {
            core::open_url("https://extensions.gnome.org/extension/615/");
            json!({ "ok": true })
        }
        "linux-onb-gnome-xwayland" => {
            // false = XWayland automatic compatibility mode; true = native Wayland with GNOME extension
            let use_ext = arg(0).as_bool().unwrap_or(false);
            settings()
                .lock()
                .unwrap()
                .insert("linuxUseGnomeExtension".into(), Value::Bool(use_ext));
            crate::settings::save();
            restart_self();
            json!({ "ok": true })
        }
        "linux-onb-kde-rule" => install_kde_rule(),
        "linux-onb-kde-open" => {
            let ok = Command::new("systemsettings")
                .arg("kcm_kwinrules")
                .spawn()
                .is_ok()
                || Command::new("kcmshell5").arg("kwinrules").spawn().is_ok();
            json!({ "ok": ok })
        }
        "linux-onb-x11-wm" => {
            let desktop = crate::linux::env::get().desktop.as_str();
            let ok = match desktop {
                "xfce" => Command::new("xfwm4-settings").spawn().is_ok(),
                "cinnamon" => Command::new("cinnamon-settings").arg("windows").spawn().is_ok(),
                "mate" => Command::new("mate-window-properties").spawn().is_ok(),
                _ => false,
            };
            json!({ "ok": ok })
        }
        "linux-onb-gnome-shortcuts" => crate::shortcuts::install_gnome_shortcuts(),
        "linux-onb-udev-install" => install_udev_rules(),
        _ => Value::Null,
    }
}

const UDEV_RULES_TEXT: &str = include_str!("../../linux/70-hawk.rules");

fn install_udev_rules() -> Value {
    let script = "cat > /etc/udev/rules.d/70-hawk.rules && chmod 0644 /etc/udev/rules.d/70-hawk.rules && udevadm control --reload && udevadm trigger --subsystem-match=hidraw";
    match crate::linux::env::run_pkexec(script, Some(UDEV_RULES_TEXT.as_bytes())) {
        Ok(()) => json!({ "ok": true }),
        Err(error) => json!({ "ok": false, "error": error }),
    }
}

fn restart_self() {
    crate::linux::relaunch_after_exit();
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_millis(250));
        core::app().exit(0);
    });
}

fn install_kde_rule() -> Value {
    let kwrite = ["kwriteconfig6", "kwriteconfig5"]
        .into_iter()
        .find(|bin| Command::new(bin).arg("--version").output().map_or(false, |o| o.status.success()));
    let Some(kw) = kwrite else {
        return json!({ "ok": false, "error": "kwriteconfig6/kwriteconfig5 não encontrado." });
    };

    let cfg = core::home().join(".config").join("kwinrulesrc");
    let raw = std::fs::read_to_string(&cfg).unwrap_or_default();
    let count: usize = raw
        .lines()
        .find_map(|l| l.strip_prefix("count=").and_then(|v| v.trim().parse().ok()))
        .unwrap_or(0);
    // Reuse existing "Hawk" rule id if found
    let existing = raw
        .lines()
        .find_map(|l| {
            let rest = l.strip_prefix("rules=")?;
            rest.split(',').find(|id| raw.contains(&format!("[{}]", id.trim())) && raw.contains("Description=Hawk"))
        })
        .map(|s| s.trim().to_string());

    let group_id = existing.unwrap_or_else(|| "hawk-notch".to_string());
    let set = |key: &str, val: &str| {
        let _ = Command::new(kw)
            .args(["--file", "kwinrulesrc", "--group", &group_id, "--key", key, val])
            .status();
    };
    set("Description", "Hawk Notch");
    set("wmclass", "hawk");
    set("wmclassmatch", "1");
    set("above", "true");
    set("aboverule", "2");
    set("skiptaskbar", "true");
    set("skiptaskbarrule", "2");
    set("skippager", "true");
    set("skippagerrule", "2");
    set("desktops", "\\0");
    set("desktopsrule", "2");

    if !raw.contains(&group_id) {
        let mut ids: Vec<String> = raw
            .lines()
            .find_map(|l| l.strip_prefix("rules="))
            .map(|r| r.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect())
            .unwrap_or_default();
        if !ids.contains(&group_id) {
            ids.push(group_id.clone());
        }
        let next_count = ids.len().max(count + 1);
        let _ = Command::new(kw)
            .args(["--file", "kwinrulesrc", "--group", "General", "--key", "count", &next_count.to_string()])
            .status();
        let _ = Command::new(kw)
            .args(["--file", "kwinrulesrc", "--group", "General", "--key", "rules", &ids.join(",")])
            .status();
    }

    let reloaded = Command::new("qdbus6")
        .args(["org.kde.KWin", "/KWin", "reconfigure"])
        .status()
        .map_or(false, |s| s.success())
        || Command::new("qdbus")
            .args(["org.kde.KWin", "/KWin", "reconfigure"])
            .status()
            .map_or(false, |s| s.success());

    json!({ "ok": reloaded })
}
