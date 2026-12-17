//! Frontend chaqiradigan Tauri buyruqlari.
//!
//! Barcha xatolar foydalanuvchiga ko'rsatish uchun `String` ga aylantiriladi.

use std::path::PathBuf;

use mjfg_engine::{JobInfo, JobStatus, RequestContext};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;
use uuid::Uuid;

use crate::settings::AppSettings;
use crate::state::AppState;

type CmdResult<T> = Result<T, String>;

fn parse_id(id: &str) -> CmdResult<Uuid> {
    Uuid::parse_str(id).map_err(|_| "noto'g'ri ID".to_string())
}

#[tauri::command]
pub fn list_jobs(state: State<'_, AppState>) -> Vec<JobInfo> {
    state.manager.list()
}

#[tauri::command]
pub fn add_download(
    state: State<'_, AppState>,
    url: String,
    file_name: Option<String>,
    dest_dir: Option<String>,
) -> CmdResult<JobInfo> {
    let dir = dest_dir
        .filter(|d| !d.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| state.settings().download_dir);
    let job = state
        .manager
        .add(&url, dir, file_name, RequestContext::default())
        .map_err(|e| e.to_string())?;
    let _ = state.store.upsert_job(&job);
    Ok(job)
}

#[tauri::command]
pub fn pause_job(state: State<'_, AppState>, id: String) -> CmdResult<JobInfo> {
    state
        .manager
        .pause(parse_id(&id)?)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn resume_job(state: State<'_, AppState>, id: String) -> CmdResult<JobInfo> {
    state
        .manager
        .resume(parse_id(&id)?)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn remove_job(state: State<'_, AppState>, id: String, delete_files: bool) -> CmdResult<()> {
    let id = parse_id(&id)?;
    state
        .manager
        .remove(id, delete_files)
        .map_err(|e| e.to_string())?;
    state.store.delete_job(id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn pause_all(state: State<'_, AppState>) {
    for j in state.manager.list() {
        if matches!(j.status, JobStatus::Downloading | JobStatus::Queued) {
            let _ = state.manager.pause(j.id);
        }
    }
}

#[tauri::command]
pub fn resume_all(state: State<'_, AppState>) {
    for j in state.manager.list() {
        if matches!(j.status, JobStatus::Paused | JobStatus::Failed) {
            let _ = state.manager.resume(j.id);
        }
    }
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> AppSettings {
    state.settings()
}

#[tauri::command]
pub fn save_settings(state: State<'_, AppState>, settings: AppSettings) -> CmdResult<AppSettings> {
    let s = settings.normalized();
    std::fs::create_dir_all(&s.download_dir).map_err(|e| format!("papka yaratilmadi: {e}"))?;
    state.manager.set_engine_config(s.engine_config());
    state.manager.set_max_concurrent(s.max_concurrent);
    state.manager.set_speed_limit(s.speed_limit_kbps * 1024);
    state
        .store
        .set_setting("settings", &s)
        .map_err(|e| e.to_string())?;
    if let Ok(mut cur) = state.settings.lock() {
        *cur = s.clone();
    }
    Ok(s)
}

#[tauri::command]
pub async fn pick_folder(app: AppHandle) -> Option<String> {
    app.dialog()
        .file()
        .blocking_pick_folder()
        .and_then(|p| p.into_path().ok())
        .map(|p| p.to_string_lossy().to_string())
}

#[tauri::command]
pub fn open_file(app: AppHandle, state: State<'_, AppState>, id: String) -> CmdResult<()> {
    let job = state.manager.get(parse_id(&id)?).ok_or("topilmadi")?;
    let path = job.saved_path.ok_or("fayl hali tayyor emas")?;
    app.opener()
        .open_path(path.to_string_lossy(), None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn open_folder(app: AppHandle, state: State<'_, AppState>, id: String) -> CmdResult<()> {
    let job = state.manager.get(parse_id(&id)?).ok_or("topilmadi")?;
    match job.saved_path {
        Some(p) => app
            .opener()
            .reveal_item_in_dir(p)
            .map_err(|e| e.to_string()),
        None => app
            .opener()
            .open_path(job.dest_dir.to_string_lossy(), None::<&str>)
            .map_err(|e| e.to_string()),
    }
}

#[derive(Serialize)]
pub struct AppInfo {
    version: &'static str,
    data_dir: String,
}

#[tauri::command]
pub fn app_info() -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION"),
        data_dir: mjfg_ipc::app_data_dir().to_string_lossy().to_string(),
    }
}

// ───────────────────────── obuna ─────────────────────────

use crate::license::LicenseStatus;

fn after_license_change(app: &AppHandle, state: &AppState, status: &LicenseStatus) {
    state.apply_limits();
    let _ = app.emit("license-changed", status);
}

#[tauri::command]
pub fn license_status(state: State<'_, AppState>) -> LicenseStatus {
    state.license.status()
}

#[tauri::command]
pub async fn license_activate(
    app: AppHandle,
    state: State<'_, AppState>,
    key: String,
) -> CmdResult<LicenseStatus> {
    let st = state.license.activate(&key).await?;
    after_license_change(&app, &state, &st);
    Ok(st)
}

#[tauri::command]
pub async fn license_refresh(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CmdResult<LicenseStatus> {
    let st = state.license.refresh().await;
    after_license_change(&app, &state, &st);
    Ok(st)
}

#[tauri::command]
pub async fn license_deactivate(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CmdResult<LicenseStatus> {
    let st = state.license.deactivate().await;
    after_license_change(&app, &state, &st);
    Ok(st)
}

/// Botni ochadi. Bot nomi ma'lum bo'lsa, Qurilma ID havolaga qo'shiladi (`?start=d_…`):
/// oflayn kalit uchun mijoz ID ni qo'lda yozmaydi.
#[tauri::command]
pub fn open_bot(app: AppHandle, state: State<'_, AppState>) -> CmdResult<()> {
    let st = state.license.status();
    let url = if st.bot_start_url.is_empty() {
        crate::license::BOT_URL.to_string()
    } else {
        st.bot_start_url
    };
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| e.to_string())
}

// ───────────────────────── brauzer ko'prigi ─────────────────────────

use crate::bridge::{self, BridgeReport, BridgeStatus, SystemRegistry};

fn current_exe() -> CmdResult<PathBuf> {
    std::env::current_exe().map_err(|e| format!("dastur yo'lini aniqlab bo'lmadi: {e}"))
}

/// Brauzer ko'prigi ulanganmi (obunadan qat'i nazar o'qish mumkin).
#[tauri::command]
pub fn bridge_status() -> CmdResult<BridgeStatus> {
    Ok(bridge::status(
        &current_exe()?,
        &bridge::manifest_dir(),
        &SystemRegistry,
    ))
}

/// Ko'prikni Chrome / Edge / Brave'ga ulaydi. Faqat brauzer integratsiyasi obunada bo'lsa.
#[tauri::command]
pub fn bridge_install(state: State<'_, AppState>) -> CmdResult<BridgeReport> {
    bridge::ensure_allowed(state.license.limits().browser_integration)?;
    bridge::install(&current_exe()?, &bridge::manifest_dir(), &SystemRegistry)
}
