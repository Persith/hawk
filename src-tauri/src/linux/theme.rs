//! Reads and watches `org.freedesktop.appearance color-scheme` via the XDG Settings portal,
//! updates GTK's `gtk-application-prefer-dark-theme`, and notifies WebKitGTK windows when it changes.

use crate::core::emit;
use futures_util::StreamExt;
use gtk::prelude::GtkSettingsExt;
use serde_json::json;
use std::sync::atomic::{AtomicU8, Ordering};

// 0 = no preference (dark default), 1 = prefer dark, 2 = prefer light
static LAST_SCHEME: AtomicU8 = AtomicU8::new(1);

pub fn current_theme() -> &'static str {
    if LAST_SCHEME.load(Ordering::Relaxed) == 2 {
        "light"
    } else {
        "dark"
    }
}

fn read_portal_scheme_blocking() -> Option<u8> {
    let conn = zbus::blocking::Connection::session().ok()?;
    let msg = conn
        .call_method(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            Some("org.freedesktop.portal.Settings"),
            "ReadOne",
            &("org.freedesktop.appearance", "color-scheme"),
        )
        .ok()?;
    let v: zbus::zvariant::OwnedValue = msg.body().deserialize().ok()?;
    let raw = u32::try_from(&v).ok()?;
    Some(raw.min(2) as u8)
}

fn apply_to_gtk_and_emit(scheme: u8) {
    LAST_SCHEME.store(scheme, Ordering::Relaxed);
    let prefer_dark = scheme != 2;
    if let Some(app) = crate::core::APP.get() {
        let a = app.clone();
        let _ = a.run_on_main_thread(move || {
            if let Some(st) = gtk::Settings::default() {
                st.set_gtk_application_prefer_dark_theme(prefer_dark);
            }
        });
    }
    emit(
        "linux-theme",
        json!({ "scheme": scheme, "theme": if prefer_dark { "dark" } else { "light" } }),
    );
}

pub fn init() {
    if let Some(scheme) = read_portal_scheme_blocking() {
        apply_to_gtk_and_emit(scheme);
    } else {
        // Fallback: GTK theme name check on main thread
        let dark = crate::window::on_main(|| {
            gtk::Settings::default()
                .and_then(|s| s.gtk_theme_name())
                .map_or(true, |n| !n.to_ascii_lowercase().ends_with("-light"))
        })
        .unwrap_or(true);
        apply_to_gtk_and_emit(if dark { 1 } else { 2 });
    }

    // Listen to live SettingChanged signals from the XDG Desktop portal
    tauri::async_runtime::spawn(async move {
        let Ok(conn) = zbus::Connection::session().await else { return };
        let Ok(proxy) = zbus::Proxy::new(
            &conn,
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings",
        )
        .await
        else {
            return;
        };
        let Ok(mut stream) = proxy.receive_signal("SettingChanged").await else { return };
        while let Some(msg) = stream.next().await {
            if let Ok((ns, key, val)) =
                msg.body().deserialize::<(String, String, zbus::zvariant::OwnedValue)>()
            {
                if ns == "org.freedesktop.appearance" && key == "color-scheme" {
                    if let Ok(raw) = u32::try_from(&val) {
                        apply_to_gtk_and_emit(raw.min(2) as u8);
                    }
                }
            }
        }
    });
}
