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
///
/// `MJFG_ADMIN_DATA_DIR` o'rnatilgan bo'lsa, shu papka ishlatiladi. Bu sinov
/// muhitini (`scripts\mjfg-setup.ps1`) haqiqiy admin ma'lumotlaridan ajratadi.
pub fn data_dir() -> std::path::PathBuf {
    resolve_data_dir(std::env::var_os("MJFG_ADMIN_DATA_DIR"), dirs::data_dir())
}

/// Papkani aniqlash (sof funksiya: muhitga bog'liq emas, shuning uchun testlanadi).
fn resolve_data_dir(
    override_dir: Option<std::ffi::OsString>,
    base: Option<std::path::PathBuf>,
) -> std::path::PathBuf {
    if let Some(p) = override_dir.filter(|p| !p.is_empty()) {
        return p.into();
    }
    base.unwrap_or_else(std::env::temp_dir)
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
            commands::generate_device_key,
            commands::set_revoked,
            commands::server_settings,
            commands::save_server_settings,
            commands::test_server,
            commands::sync_now,
            commands::remove_device,
            commands::list_orders,
            commands::decide_order,
            commands::bot_status,
            commands::bot_start,
            commands::bot_stop,
            commands::bot_forget,
            commands::bot_settings,
            commands::save_bot_settings,
            commands::export_csv,
            commands::backup_db,
        ])
        .run(tauri::generate_context!());
    if let Err(e) = result {
        error!("admin panel xatosi: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::path::PathBuf;

    #[test]
    fn resolve_data_dir_uses_override_when_set() {
        let p = resolve_data_dir(Some(OsString::from("/tmp/mjfg-test-admin")), None);
        assert_eq!(p, PathBuf::from("/tmp/mjfg-test-admin"));
    }

    #[test]
    fn resolve_data_dir_ignores_empty_override() {
        let base = PathBuf::from("/base");
        let p = resolve_data_dir(Some(OsString::new()), Some(base.clone()));
        assert_eq!(p, base.join("MJ_Fast_Get_Admin"));
    }

    #[test]
    fn resolve_data_dir_defaults_to_app_folder_under_base() {
        let base = PathBuf::from("/base");
        assert_eq!(
            resolve_data_dir(None, Some(base.clone())),
            base.join("MJ_Fast_Get_Admin")
        );
    }
}
