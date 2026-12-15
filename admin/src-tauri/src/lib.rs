//! MJ Fast Get DM — oflayn admin panel.
//!
//! Internetsiz ishlaydi: mijozlar, tariflar va kalitlar lokal bazada,
//! kalitlar admin panelning shaxsiy (issuer) kaliti bilan imzolanadi.
//! Internet bo'lsa — litsenziya serveri bilan sinxronlanadi.

mod commands;
pub mod core;
pub mod store;
mod sync;

use std::sync::Arc;

use tracing::error;

use crate::core::AdminCore;

/// Ma'lumotlar papkasi: `%APPDATA%\MJ_Fast_Get_Admin`.
pub fn data_dir() -> std::path::PathBuf {
    dirs::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("MJ_Fast_Get_Admin")
}

pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    let core = match AdminCore::open(&data_dir()) {
        Ok(c) => Arc::new(c),
        Err(e) => {
            error!("admin bazasi ochilmadi: {e}");
            std::process::exit(1);
        }
    };

    let result = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            use tauri::Manager;
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.show();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .manage(core)
        .invoke_handler(tauri::generate_handler![
            commands::vault_status,
            commands::vault_init,
            commands::vault_unlock,
            commands::vault_lock,
            commands::change_password,
            commands::issuer_env_line,
            commands::dashboard,
            commands::list_customers,
            commands::save_customer,
            commands::delete_customer,
            commands::list_plans,
            commands::save_plan,
            commands::delete_plan,
            commands::list_keys,
            commands::generate_keys,
            commands::set_revoked,
            commands::server_settings,
            commands::save_server_settings,
            commands::test_server,
            commands::sync_now,
            commands::remove_device,
            commands::export_csv,
            commands::backup_db,
        ])
        .run(tauri::generate_context!());
    if let Err(e) = result {
        error!("admin panel xatosi: {e}");
    }
}
