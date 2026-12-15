//! Ilovaning umumiy holati (Tauri `State`).

use std::sync::{Arc, Mutex};

use mjfg_engine::DownloadManager;
use mjfg_storage::Store;

use crate::license::LicenseManager;
use crate::settings::AppSettings;

/// Barcha buyruqlar foydalanadigan holat.
pub struct AppState {
    pub manager: DownloadManager,
    pub store: Arc<Store>,
    pub settings: Mutex<AppSettings>,
    pub license: Arc<LicenseManager>,
}

impl AppState {
    /// Joriy sozlamalar nusxasi.
    pub fn settings(&self) -> AppSettings {
        self.settings.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// Sozlamalarni obuna cheklovlari bilan birlashtirib dvigatelga qo'llaydi.
    /// Foydalanuvchi sozlamasi saqlanadi — faqat amaldagi qiymat cheklanadi.
    pub fn apply_limits(&self) {
        let lim = self.license.limits();
        let s = self.settings();
        let mut cfg = s.engine_config();
        cfg.connections = cfg.connections.min(usize::from(lim.max_connections)).max(1);
        self.manager.set_engine_config(cfg);
        self.manager
            .set_max_concurrent(s.max_concurrent.min(usize::from(lim.max_concurrent)).max(1));
    }
}
