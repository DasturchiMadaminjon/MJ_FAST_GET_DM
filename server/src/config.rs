//! Server sozlamalari (muhit o'zgaruvchilaridan).

use std::net::SocketAddr;
use std::path::PathBuf;

/// Server konfiguratsiyasi.
#[derive(Clone, Debug)]
pub struct Config {
    /// `MJFG_BIND` (std: `0.0.0.0:8080`)
    pub bind: SocketAddr,
    /// `MJFG_DATA_DIR` (std: `./data`) — DB va server kaliti shu yerda.
    pub data_dir: PathBuf,
    /// `MJFG_ADMIN_TOKEN` — admin API tokeni (bo'sh bo'lsa admin API o'chiq).
    pub admin_token: String,
    /// `MJFG_ISSUER_PUBKEYS` — admin panel ochiq kalit(lar)i, vergul bilan.
    pub issuer_pubkeys: Vec<String>,
    /// `MJFG_LEASE_DAYS` (std: 7) — oflayn ishlash muddati.
    pub lease_days: u64,
    /// `MJFG_TRUST_PROXY` (std: false) — `X-Forwarded-For` ga ishonish (Caddy/Nginx ortida).
    pub trust_proxy: bool,
    /// `MJFG_RATE_LIMIT` (std: 30) — bitta IP uchun daqiqasiga so'rovlar.
    pub rate_limit_per_min: u32,
    /// `TELEGRAM_BOT_TOKEN` — bo'sh bo'lsa bot ishga tushmaydi.
    pub telegram_token: String,
    /// `TELEGRAM_ADMIN_IDS` — admin Telegram ID'lari, vergul bilan.
    pub telegram_admin_ids: Vec<i64>,
    /// `MJFG_PAYMENT_INFO` — to'lov yo'riqnomasi (bot buyurtmada ko'rsatadi).
    pub payment_info: String,
}

fn env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn list(name: &str) -> Vec<String> {
    env(name)
        .map(|v| {
            v.split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

impl Config {
    /// Muhit o'zgaruvchilaridan o'qiydi.
    pub fn from_env() -> Result<Self, String> {
        let bind = env("MJFG_BIND")
            .unwrap_or_else(|| "0.0.0.0:8080".into())
            .parse()
            .map_err(|e| format!("MJFG_BIND noto'g'ri: {e}"))?;
        let telegram_admin_ids = list("TELEGRAM_ADMIN_IDS")
            .iter()
            .map(|s| {
                s.parse::<i64>()
                    .map_err(|_| format!("TELEGRAM_ADMIN_IDS da noto'g'ri ID: {s}"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let admin_token = env("MJFG_ADMIN_TOKEN").unwrap_or_default();
        if !admin_token.is_empty() && admin_token.len() < 24 {
            return Err("MJFG_ADMIN_TOKEN kamida 24 belgi bo'lishi kerak".into());
        }
        Ok(Self {
            bind,
            data_dir: env("MJFG_DATA_DIR")
                .unwrap_or_else(|| "./data".into())
                .into(),
            admin_token,
            issuer_pubkeys: list("MJFG_ISSUER_PUBKEYS"),
            lease_days: env("MJFG_LEASE_DAYS")
                .and_then(|v| v.parse().ok())
                .unwrap_or(7)
                .clamp(1, 60),
            trust_proxy: env("MJFG_TRUST_PROXY")
                .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true")),
            rate_limit_per_min: env("MJFG_RATE_LIMIT")
                .and_then(|v| v.parse().ok())
                .unwrap_or(30)
                .max(1),
            telegram_token: env("TELEGRAM_BOT_TOKEN").unwrap_or_default(),
            telegram_admin_ids,
            payment_info: env("MJFG_PAYMENT_INFO").unwrap_or_else(|| {
                "To'lov ma'lumotlari hali sozlanmagan. Admin bilan bog'laning.".into()
            }),
        })
    }

    /// DB fayli.
    pub fn db_path(&self) -> PathBuf {
        self.data_dir.join("license.sqlite")
    }

    /// Server shaxsiy kaliti fayli.
    pub fn server_key_path(&self) -> PathBuf {
        self.data_dir.join("server_key.b64")
    }
}
