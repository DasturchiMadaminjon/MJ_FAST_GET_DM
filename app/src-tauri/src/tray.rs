//! Tizim tray ikonkasi.

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

use crate::state::AppState;

/// Asosiy oynani ko'rsatadi.
pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Tray'ni yaratadi.
pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Ochish", true, None::<&str>)?;
    let pause = MenuItem::with_id(app, "pause_all", "Hammasini pauza", true, None::<&str>)?;
    let resume = MenuItem::with_id(
        app,
        "resume_all",
        "Hammasini davom ettirish",
        true,
        None::<&str>,
    )?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "Chiqish", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &pause, &resume, &sep, &quit])?;

    let mut builder = TrayIconBuilder::with_id("main")
        .tooltip("MJ Fast Get DM")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main(app),
            "pause_all" => crate::commands::pause_all(app.state::<AppState>()),
            "resume_all" => crate::commands::resume_all(app.state::<AppState>()),
            "quit" => {
                crate::ipc_server::cleanup();
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}
