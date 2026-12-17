//! `mjfg-license-server` — MJ Fast Get DM litsenziya serveri va Telegram bot.
//!
//! ```text
//! mjfg-license-server serve      # API + bot (standart)
//! mjfg-license-server keygen     # server kalitini yaratish (bo'lsa — o'zgartirmaydi)
//! mjfg-license-server trust      # mijoz uchun config/license-trust.json mazmuni
//! ```
//! Sozlamalar: muhit o'zgaruvchilari (server/.env.example ga qarang).

mod bot;
mod botctl;
mod config;
mod db;
mod http;
mod service;
mod settings;
mod telegram;

use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;

use mjfg_license::KeyPair;
use tracing::{error, info, warn};

use crate::config::Config;
use crate::db::Db;
use crate::http::{AppState, RateLimiter};
use crate::service::LicenseService;

fn load_or_create_server_key(path: &Path) -> std::io::Result<(KeyPair, bool)> {
    if let Ok(s) = std::fs::read_to_string(path) {
        let kp = KeyPair::from_seed_b64(&s)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;
        return Ok((kp, false));
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let kp = KeyPair::generate();
    std::fs::write(path, kp.seed_b64())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok((kp, true))
}

fn build_service(cfg: &Config) -> Result<Arc<LicenseService>, String> {
    std::fs::create_dir_all(&cfg.data_dir).map_err(|e| format!("data papka: {e}"))?;
    let (key, created) = load_or_create_server_key(&cfg.server_key_path())
        .map_err(|e| format!("server kaliti: {e}"))?;
    if created {
        warn!(path = %cfg.server_key_path().display(), "YANGI server kaliti yaratildi — zaxira nusxasini saqlang!");
    }
    let db = Arc::new(Db::open(&cfg.db_path()).map_err(|e| format!("DB: {e}"))?);
    LicenseService::new(db, key, &cfg.issuer_pubkeys, cfg.lease_days)
        .map(Arc::new)
        .map_err(|e| e.to_string())
}

async fn serve(cfg: Config) -> Result<(), String> {
    let svc = build_service(&cfg)?;
    info!(server_pubkey = %svc.server_public_b64(), issuers = cfg.issuer_pubkeys.len(), "litsenziya xizmati tayyor");
    if cfg.issuer_pubkeys.is_empty() {
        warn!("MJFG_ISSUER_PUBKEYS bo'sh — admin paneldan chiqarilgan kalitlar qabul qilinmaydi");
    }
    if cfg.admin_token.is_empty() {
        warn!("MJFG_ADMIN_TOKEN yo'q — admin API va admin panel sinxronizatsiyasi o'chiq");
    }

    // Bot: panelda saqlangan (shifrlangan) token, bo'lmasa TELEGRAM_BOT_TOKEN. Token
    // paneldan o'zgartirilsa, bot server qayta ishga tushmasdan almashadi.
    let bot = botctl::BotController::new(
        svc.clone(),
        cfg.telegram_admin_ids.clone(),
        cfg.payment_info.clone(),
        cfg.telegram_token.clone(),
        Arc::new(botctl::HttpFactory),
    );
    tokio::spawn(bot.clone().boot(std::time::Duration::from_secs(30), 20));

    let settings = Arc::new(settings::Settings::new(
        svc.db.clone(),
        cfg.telegram_admin_ids.clone(),
        cfg.payment_info.clone(),
    ));
    let state = AppState {
        svc,
        settings,
        bot,
        admin_token: Arc::new(cfg.admin_token.clone()),
        trust_proxy: cfg.trust_proxy,
        limiter: Arc::new(RateLimiter::new(cfg.rate_limit_per_min)),
    };
    let app = http::router(state);
    let listener = tokio::net::TcpListener::bind(cfg.bind)
        .await
        .map_err(|e| format!("bind {}: {e}", cfg.bind))?;
    info!(addr = %cfg.bind, "HTTP server tinglamoqda");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async {
        let _ = tokio::signal::ctrl_c().await;
        info!("to'xtatilmoqda...");
    })
    .await
    .map_err(|e| e.to_string())
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,mjfg_license_server=info".into()),
        )
        .with_writer(std::io::stderr) // stdout — faqat buyruq natijasi (trust JSON) uchun
        .init();

    let cfg = match Config::from_env() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Sozlama xatosi: {e}");
            std::process::exit(2);
        }
    };

    let cmd = std::env::args().nth(1).unwrap_or_else(|| "serve".into());
    let result = match cmd.as_str() {
        "serve" => serve(cfg).await,
        "keygen" => build_service(&cfg).map(|s| {
            println!(
                "Server ochiq kaliti (mijozga joylanadi):\n{}",
                s.server_public_b64()
            );
        }),
        "trust" => build_service(&cfg).map(|s| {
            println!(
                "{}",
                serde_json::to_string_pretty(&s.trust_config()).unwrap_or_default()
            );
        }),
        _ => Err("Foydalanish: mjfg-license-server [serve|keygen|trust]".into()),
    };
    if let Err(e) = result {
        error!("{e}");
        std::process::exit(1);
    }
}
