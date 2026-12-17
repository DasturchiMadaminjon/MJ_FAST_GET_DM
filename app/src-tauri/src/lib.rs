//! MJ Fast Get DM — Tauri desktop ilovasi.
//!
//! Bu qatlam faqat **orkestratsiya** qiladi: dvigatel (`mjfg-engine`),
//! saqlash (`mjfg-storage`) va IPC (`mjfg_ipc`) ni bir-biriga ulaydi,
//! hodisalarni frontendga uzatadi.

mod bridge;
mod commands;
mod ipc_server;
mod license;
mod settings;
mod state;
mod tray;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mjfg_engine::{DownloadManager, JobStatus, ManagerEvent};
use mjfg_storage::Store;
use tauri::{AppHandle, Emitter, Manager, WindowEvent};
use tokio::sync::broadcast::error::RecvError;
use tracing::{error, info};

use crate::settings::AppSettings;
use crate::state::AppState;

/// Progress paytida bazaga yozish oralig'i.
const PERSIST_EVERY: Duration = Duration::from_secs(3);

/// Ilovani ishga tushiradi.
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,mjfg_engine=info".into()),
        )
        .init();

    let start_minimized = std::env::args().any(|a| a == "--minimized");

    let result = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            tray::show_main(app);
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(move |app| {
            setup(app.handle())?;
            if start_minimized {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.hide();
                }
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let to_tray = window
                    .app_handle()
                    .try_state::<AppState>()
                    .map(|s| s.settings().minimize_to_tray)
                    .unwrap_or(false);
                if to_tray {
                    api.prevent_close();
                    let _ = window.hide();
                } else {
                    ipc_server::cleanup();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_jobs,
            commands::add_download,
            commands::pause_job,
            commands::resume_job,
            commands::remove_job,
            commands::pause_all,
            commands::resume_all,
            commands::get_settings,
            commands::save_settings,
            commands::pick_folder,
            commands::open_file,
            commands::open_folder,
            commands::app_info,
            commands::license_status,
            commands::license_activate,
            commands::license_refresh,
            commands::license_deactivate,
            commands::open_bot,
            commands::bridge_status,
            commands::bridge_install,
        ])
        .run(tauri::generate_context!());

    if let Err(e) = result {
        error!(error = %e, "ilova xato bilan yakunlandi");
    }
}

fn setup(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let data_dir = mjfg_ipc::app_data_dir();
    std::fs::create_dir_all(&data_dir)?;
    let store = Arc::new(Store::open(&data_dir.join("mjfg.sqlite"))?);

    let settings: AppSettings = store.get_setting("settings")?.unwrap_or_default();
    let settings = settings.normalized();
    std::fs::create_dir_all(&settings.download_dir)?;

    let rt = tauri::async_runtime::block_on(async { tokio::runtime::Handle::current() });
    let manager = DownloadManager::new(
        settings.engine_config(),
        settings.max_concurrent,
        settings.speed_limit_kbps * 1024,
        rt,
    )?;
    manager.restore(store.load_jobs()?);

    let rx = manager.subscribe();
    let license = Arc::new(license::LicenseManager::new(&data_dir));
    app.manage(AppState {
        manager,
        store: store.clone(),
        settings: Mutex::new(settings),
        license,
    });
    app.state::<AppState>().apply_limits();
    tauri::async_runtime::spawn(license_heartbeat(app.clone()));

    tauri::async_runtime::spawn(forward_events(app.clone(), store, rx));

    let ipc_app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = ipc_server::start(ipc_app).await {
            error!(error = %e, "IPC server ishga tushmadi — brauzer integratsiyasi o'chiq");
        }
    });

    tray::build(app)?;
    info!(dir = %data_dir.display(), "MJ Fast Get DM tayyor");
    Ok(())
}

/// Menejer hodisalarini frontendga uzatadi va bazaga yozadi.
async fn forward_events(
    app: AppHandle,
    store: Arc<Store>,
    mut rx: tokio::sync::broadcast::Receiver<ManagerEvent>,
) {
    let mut last_saved: HashMap<uuid::Uuid, Instant> = HashMap::new();
    loop {
        let ev = match rx.recv().await {
            Ok(ev) => ev,
            Err(RecvError::Lagged(_)) => continue,
            Err(RecvError::Closed) => return,
        };
        let _ = app.emit("job-event", &ev);
        match &ev {
            ManagerEvent::Updated(job) => {
                let due = last_saved
                    .get(&job.id)
                    .map_or(true, |t| t.elapsed() >= PERSIST_EVERY);
                if job.status != JobStatus::Downloading || due {
                    if let Err(e) = store.upsert_job(job) {
                        error!(error = %e, "bazaga yozilmadi");
                    }
                    last_saved.insert(job.id, Instant::now());
                }
            }
            ManagerEvent::Removed(id) => {
                last_saved.remove(id);
                let _ = store.delete_job(*id);
            }
        }
    }
}

/// Obuna heartbeat: ishga tushgandan 5 s keyin, so'ng har 6 soatda.
async fn license_heartbeat(app: AppHandle) {
    tokio::time::sleep(Duration::from_secs(5)).await;
    loop {
        let state = app.state::<AppState>();
        let status = state.license.refresh().await;
        state.apply_limits();
        let _ = app.emit("license-changed", &status);
        tokio::time::sleep(Duration::from_secs(6 * 3600)).await;
    }
}
