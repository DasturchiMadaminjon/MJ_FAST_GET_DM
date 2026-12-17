//! Admin panel Tauri buyruqlari (yupqa qatlam — mantiq `core.rs` da).

use std::sync::Arc;

use mjfg_license::api::{BotStatus, Contact, OrderView, PaymentCard, SettingsPayload, Stats};
use mjfg_license::PlanTemplate;
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

use crate::core::{AdminCore, Dashboard, ServerSettings, SyncReport, VaultStatus};
use crate::store::{Customer, LocalKey};

type S<'a> = State<'a, Arc<AdminCore>>;
type R<T> = Result<T, String>;

#[tauri::command]
pub fn vault_status(c: S<'_>) -> R<VaultStatus> {
    c.status()
}
#[tauri::command]
pub fn vault_init(c: S<'_>, password: String) -> R<String> {
    c.init(&password)
}
#[tauri::command]
pub fn vault_unlock(c: S<'_>, password: String) -> R<()> {
    c.unlock(&password)
}
#[tauri::command]
pub fn vault_lock(c: S<'_>) {
    c.lock()
}
#[tauri::command]
pub fn change_password(c: S<'_>, old: String, new: String) -> R<()> {
    c.change_password(&old, &new)
}
#[tauri::command]
pub fn issuer_env_line(c: S<'_>) -> R<String> {
    c.require_unlocked()?;
    c.issuer_env_line()
}

#[tauri::command]
pub fn dashboard(c: S<'_>) -> R<Dashboard> {
    c.dashboard()
}

#[tauri::command]
pub fn list_customers(c: S<'_>) -> R<Vec<Customer>> {
    c.require_unlocked()?;
    c.store.list_customers().map_err(|e| e.to_string())
}
#[tauri::command]
pub fn save_customer(c: S<'_>, customer: Customer) -> R<i64> {
    c.save_customer(&customer)
}
#[tauri::command]
pub fn delete_customer(c: S<'_>, id: i64) -> R<()> {
    c.require_unlocked()?;
    match c.store.delete_customer(id).map_err(|e| e.to_string())? {
        true => Ok(()),
        false => Err("bu mijozda kalitlar bor — o'chirib bo'lmaydi".into()),
    }
}

#[tauri::command]
pub fn list_plans(c: S<'_>) -> R<Vec<PlanTemplate>> {
    c.require_unlocked()?;
    c.store.list_plans().map_err(|e| e.to_string())
}
#[tauri::command]
pub fn save_plan(c: S<'_>, plan: PlanTemplate) -> R<()> {
    c.save_plan(&plan)
}
#[tauri::command]
pub fn delete_plan(c: S<'_>, id: u16) -> R<()> {
    c.require_unlocked()?;
    c.store.delete_plan(id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_keys(c: S<'_>, customer_id: Option<i64>) -> R<Vec<LocalKey>> {
    c.require_unlocked()?;
    c.store.list_keys(customer_id).map_err(|e| e.to_string())
}
#[tauri::command]
pub fn generate_keys(
    c: S<'_>,
    customer_id: i64,
    plan_id: u16,
    days: Option<u32>,
    count: u32,
    note: String,
) -> R<Vec<LocalKey>> {
    c.generate_keys(customer_id, plan_id, days, count, &note)
}
/// Oflayn (`MJFG2`) kalit: mijoz Qurilma ID si bo'yicha, bitta kompyuter uchun.
#[tauri::command]
pub fn generate_device_key(
    c: S<'_>,
    customer_id: i64,
    plan_id: u16,
    device_id: String,
    note: String,
) -> R<LocalKey> {
    c.generate_device_key(customer_id, plan_id, &device_id, &note)
}
#[tauri::command]
pub fn set_revoked(c: S<'_>, key_id: String, revoked: bool, reason: String) -> R<()> {
    c.set_revoked(&key_id, revoked, &reason)
}

#[tauri::command]
pub fn server_settings(c: S<'_>) -> R<ServerSettings> {
    c.require_unlocked()?;
    c.server_settings()
}
#[tauri::command]
pub fn save_server_settings(c: S<'_>, url: String, token: Option<String>) -> R<()> {
    c.save_server_settings(&url, token.as_deref())
}
#[tauri::command]
pub async fn test_server(c: S<'_>) -> R<Stats> {
    c.test_server().await
}
#[tauri::command]
pub async fn sync_now(c: S<'_>) -> R<SyncReport> {
    c.sync().await
}
#[tauri::command]
pub async fn list_orders(c: S<'_>) -> R<Vec<OrderView>> {
    c.require_unlocked()?;
    c.orders().await
}
#[tauri::command]
pub async fn decide_order(c: S<'_>, id: i64, approve: bool) -> R<OrderView> {
    c.require_unlocked()?;
    c.decide_order(id, approve).await
}
#[tauri::command]
pub async fn bot_status(c: S<'_>) -> R<BotStatus> {
    c.bot_status().await
}
/// «Saqlash va botni ishga tushirish»: token bo'sh bo'lsa — serverda saqlangani ishlatiladi.
#[tauri::command]
pub async fn bot_start(c: S<'_>, token: Option<String>) -> R<BotStatus> {
    c.bot_start(token.as_deref()).await
}
#[tauri::command]
pub async fn bot_stop(c: S<'_>) -> R<BotStatus> {
    c.bot_stop().await
}
#[tauri::command]
pub async fn bot_forget(c: S<'_>) -> R<BotStatus> {
    c.bot_forget().await
}
#[tauri::command]
pub async fn bot_settings(c: S<'_>) -> R<SettingsPayload> {
    c.require_unlocked()?;
    c.bot_settings().await
}
#[tauri::command]
pub async fn save_bot_settings(
    c: S<'_>,
    payment_info: String,
    admin_ids: Vec<i64>,
    cards: Vec<PaymentCard>,
    contacts: Vec<Contact>,
) -> R<SettingsPayload> {
    c.require_unlocked()?;
    c.save_bot_settings(payment_info, admin_ids, cards, contacts)
        .await
}
#[tauri::command]
pub async fn remove_device(c: S<'_>, key_id: String, device_hash: String) -> R<()> {
    c.remove_device(&key_id, &device_hash).await
}

/// Matnni foydalanuvchi tanlagan faylga saqlaydi (CSV eksport).
#[tauri::command]
pub async fn export_csv(app: AppHandle, c: S<'_>) -> R<bool> {
    let csv = c.export_csv()?;
    let Some(path) = app
        .dialog()
        .file()
        .set_file_name("mjfg-kalitlar.csv")
        .add_filter("CSV", &["csv"])
        .blocking_save_file()
        .and_then(|p| p.into_path().ok())
    else {
        return Ok(false);
    };
    // Excel o'zbekcha harflarni to'g'ri ochishi uchun BOM
    std::fs::write(path, format!("\u{feff}{csv}")).map_err(|e| e.to_string())?;
    Ok(true)
}

/// Bazaning zaxira nusxasi.
#[tauri::command]
pub async fn backup_db(app: AppHandle, c: S<'_>) -> R<bool> {
    c.require_unlocked()?;
    let Some(path) = app
        .dialog()
        .file()
        .set_file_name("mjfg-admin-backup.sqlite")
        .blocking_save_file()
        .and_then(|p| p.into_path().ok())
    else {
        return Ok(false);
    };
    let _ = std::fs::remove_file(&path);
    c.store.backup_to(&path).map_err(|e| e.to_string())?;
    Ok(true)
}
