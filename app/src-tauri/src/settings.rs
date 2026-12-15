//! Foydalanuvchi sozlamalari.

use std::path::PathBuf;

use mjfg_engine::EngineConfig;
use serde::{Deserialize, Serialize};

/// Sozlamalar (SQLite'da `settings` kaliti ostida saqlanadi).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct AppSettings {
    /// Standart yuklash papkasi.
    pub download_dir: PathBuf,
    /// Bir vaqtda nechta yuklash (1..=16).
    pub max_concurrent: usize,
    /// Bitta yuklash uchun ulanishlar (1..=32).
    pub connections: usize,
    /// Umumiy tezlik limiti, KB/s (0 — cheklovsiz).
    pub speed_limit_kbps: u64,
    /// Oynani yopganda tray'ga yashirish.
    pub minimize_to_tray: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            download_dir: dirs::download_dir()
                .or_else(dirs::home_dir)
                .unwrap_or_else(std::env::temp_dir)
                .join("MJ_Fast_Get_DM"),
            max_concurrent: 3,
            connections: 8,
            speed_limit_kbps: 0,
            minimize_to_tray: true,
        }
    }
}

impl AppSettings {
    /// Chegaralarni to'g'rilaydi.
    pub fn normalized(mut self) -> Self {
        self.max_concurrent = self.max_concurrent.clamp(1, 16);
        self.connections = self.connections.clamp(1, 32);
        if self.download_dir.as_os_str().is_empty() {
            self.download_dir = Self::default().download_dir;
        }
        self
    }

    /// Dvigatel sozlamalariga aylantiradi.
    pub fn engine_config(&self) -> EngineConfig {
        EngineConfig {
            connections: self.connections,
            ..Default::default()
        }
        .validated()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalized_clamps_values() {
        let s = AppSettings {
            max_concurrent: 0,
            connections: 99,
            download_dir: PathBuf::new(),
            ..Default::default()
        }
        .normalized();
        assert_eq!(s.max_concurrent, 1);
        assert_eq!(s.connections, 32);
        assert!(!s.download_dir.as_os_str().is_empty());
    }
}
