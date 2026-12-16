//! Tray icon and its menu.

use crate::core::{self, emit};
use crate::{autostart, window};
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use std::sync::OnceLock;

static TRAY: OnceLock<TrayIcon> = OnceLock::new();

fn build_menu() -> tauri::Result<Menu<tauri::Wry>> {
    let app = core::app();
    let title = MenuItem::with_id(app, "title", "Hawk", false, None::<&str>)?;
    let toggle_label = format!("Abrir / fechar painel   {}", crate::shortcuts::label(&crate::shortcuts::accel("toggle")));
    let toggle = MenuItem::with_id(app, "toggle", toggle_label, true, None::<&str>)?;
    let auto_label = if cfg!(target_os = "linux") {
        "Iniciar com o sistema"
    } else {
        "Iniciar com o Windows"
    };
    let auto = CheckMenuItem::with_id(app, "autostart", auto_label, true, autostart::is_on(), None::<&str>)?;
    let reload = MenuItem::with_id(app, "reload", "Recarregar", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Sair do Hawk", true, None::<&str>)?;
    Menu::with_items(app, &[&title, &toggle, &PredefinedMenuItem::separator(app)?, &auto, &reload,
        &PredefinedMenuItem::separator(app)?, &quit])
}

pub fn create() -> tauri::Result<()> {
    let app = core::app();
    let icon = app.default_window_icon().cloned();
    let mut b = TrayIconBuilder::with_id("hawk").tooltip("Hawk").menu(&build_menu()?).show_menu_on_left_click(false)
        .on_menu_event(|_app, ev| match ev.id().as_ref() {
            "toggle" => emit("toggle", ()),
            "autostart" => autostart::set(!autostart::is_on()),
            "reload" => { if let Some(w) = window::main_window() { let _ = w.eval("location.reload()"); } }
            "quit" => core::app().exit(0),
            _ => {}
        })
        .on_tray_icon_event(|_tray, ev| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev { emit("toggle", ()); }
        });
    if let Some(i) = icon { b = b.icon(i); }
    let tray = b.build(app)?;
    let _ = TRAY.set(tray);
    Ok(())
}

/// keeps the checkboxes in sync with the Ajustes screen
pub fn update_menu() {
    if let (Some(t), Ok(m)) = (TRAY.get(), build_menu()) { let _ = t.set_menu(Some(m)); }
}
