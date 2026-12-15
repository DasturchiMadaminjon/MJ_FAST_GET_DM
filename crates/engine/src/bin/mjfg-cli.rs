//! `mjfg-cli` — dvigatelni UI'siz sinash uchun buyruq qatori vositasi.
//!
//! ```text
//! mjfg-cli <URL> [-o PAPKA] [-c ULANISHLAR] [-l KB/s] [-n NOM]
//! ```
//! `Ctrl+C` — pauza (qayta ishga tushirilsa davom etadi).

use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

use mjfg_engine::{DownloadRequest, Downloader, EngineConfig, EngineError, Progress, RateLimiter};
use tokio_util::sync::CancellationToken;

const USAGE: &str = "Foydalanish: mjfg-cli <URL> [-o PAPKA] [-c ULANISHLAR] [-l KB/s] [-n NOM]";

struct Args {
    url: String,
    out: PathBuf,
    connections: usize,
    limit_kbps: u64,
    name: Option<String>,
}

fn parse_args() -> Result<Args, String> {
    let mut it = std::env::args().skip(1);
    let mut url = None;
    let mut out = PathBuf::from(".");
    let mut connections = 8;
    let mut limit_kbps = 0;
    let mut name = None;
    while let Some(a) = it.next() {
        match a.as_str() {
            "-h" | "--help" => return Err(USAGE.into()),
            "-o" => out = it.next().ok_or("-o qiymati yo'q")?.into(),
            "-c" => {
                connections = it
                    .next()
                    .ok_or("-c qiymati yo'q")?
                    .parse()
                    .map_err(|_| "-c son bo'lishi kerak")?
            }
            "-l" => {
                limit_kbps = it
                    .next()
                    .ok_or("-l qiymati yo'q")?
                    .parse()
                    .map_err(|_| "-l son bo'lishi kerak")?
            }
            "-n" => name = Some(it.next().ok_or("-n qiymati yo'q")?),
            other if url.is_none() => url = Some(other.to_string()),
            other => return Err(format!("noma'lum argument: {other}\n{USAGE}")),
        }
    }
    Ok(Args {
        url: url.ok_or(USAGE)?,
        out,
        connections,
        limit_kbps,
        name,
    })
}

fn human(bytes: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    format!("{v:.1} {}", U[i])
}

fn render(p: &Progress) {
    let pct = p
        .total
        .filter(|t| *t > 0)
        .map(|t| format!("{:5.1}%", p.downloaded as f64 * 100.0 / t as f64))
        .unwrap_or_else(|| "  ?  ".into());
    let total = p.total.map(human).unwrap_or_else(|| "?".into());
    print!(
        "\r{pct}  {} / {}  {}/s  ulanish: {:<2}   ",
        human(p.downloaded),
        total,
        human(p.speed_bps),
        p.active_connections
    );
    let _ = std::io::stdout().flush();
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn".into()),
        )
        .with_writer(std::io::stderr)
        .init();

    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };

    let cfg = EngineConfig {
        connections: args.connections,
        ..Default::default()
    }
    .validated();
    let limiter = Arc::new(RateLimiter::new(args.limit_kbps * 1024));
    let dl = match Downloader::new(&cfg, limiter) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("Xato: {e}");
            std::process::exit(1);
        }
    };

    let cancel = CancellationToken::new();
    let c2 = cancel.clone();
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            c2.cancel();
        }
    });

    let req = DownloadRequest {
        url: args.url,
        dest_dir: args.out,
        file_name: args.name,
        ctx: Default::default(),
    };
    match dl.run(&cfg, req, Arc::new(|p| render(&p)), cancel).await {
        Ok(path) => println!("\n✅ Tayyor: {}", path.display()),
        Err(EngineError::Cancelled) => {
            println!("\n⏸  Pauza. Shu buyruqni qayta ishga tushirsangiz, yuklash davom etadi.");
            std::process::exit(130);
        }
        Err(e) => {
            eprintln!("\n❌ Xato: {e}");
            std::process::exit(1);
        }
    }
}
