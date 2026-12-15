//! Lokal IPC server: native host'dan (brauzer kengaytmasi) buyruqlarni qabul qiladi.
//!
//! Xavfsizlik:
//! - faqat `127.0.0.1` da tinglaydi (tarmoqdan kirish yo'q)
//! - har ishga tushishda yangi tasodifiy token; `ipc.json` faqat joriy
//!   foydalanuvchi papkasida (Unix'da 0600 huquq bilan)
//! - qator uzunligi 64 KB bilan cheklangan, URL sxemasi tekshiriladi

use std::sync::Arc;

use mjfg_engine::RequestContext;
use mjfg_ipc::{
    ipc_file_path, tokens_equal, validate_message, IpcEndpoint, IpcRequest, IpcResponse,
};
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tracing::{info, warn};

use crate::state::AppState;

const MAX_LINE: u64 = 64 * 1024;

/// Serverni ishga tushiradi va `ipc.json` ni yozadi.
pub async fn start(app: AppHandle) -> std::io::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let token = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    write_endpoint(&IpcEndpoint {
        port,
        token: token.clone(),
    })?;
    info!(port, "IPC server tayyor");

    let token = Arc::new(token);
    tokio::spawn(async move {
        loop {
            let Ok((sock, peer)) = listener.accept().await else {
                continue;
            };
            if !peer.ip().is_loopback() {
                continue;
            }
            let (app, token) = (app.clone(), token.clone());
            tokio::spawn(async move {
                if let Err(e) = handle(sock, app, token).await {
                    warn!(error = %e, "IPC ulanish xatosi");
                }
            });
        }
    });
    Ok(())
}

fn write_endpoint(ep: &IpcEndpoint) -> std::io::Result<()> {
    let path = ipc_file_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_vec(ep).map_err(std::io::Error::other)?;
    std::fs::write(&path, json)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

/// Dastur yopilganda `ipc.json` ni o'chiradi.
pub fn cleanup() {
    let _ = std::fs::remove_file(ipc_file_path());
}

async fn handle(
    sock: tokio::net::TcpStream,
    app: AppHandle,
    token: Arc<String>,
) -> std::io::Result<()> {
    let (r, mut w) = sock.into_split();
    let mut reader = BufReader::new(r.take(MAX_LINE));
    let mut line = String::new();
    reader.read_line(&mut line).await?;

    let resp = process(&line, &app, &token);
    let mut out = serde_json::to_vec(&resp).map_err(std::io::Error::other)?;
    out.push(b'\n');
    w.write_all(&out).await?;
    w.shutdown().await
}

fn process(line: &str, app: &AppHandle, token: &str) -> IpcResponse {
    let req: IpcRequest = match serde_json::from_str(line.trim()) {
        Ok(r) => r,
        Err(_) => return IpcResponse::err("noto'g'ri so'rov"),
    };
    if !tokens_equal(&req.token, token) {
        return IpcResponse::err("ruxsat yo'q");
    }
    if let Err(e) = validate_message(&req.msg) {
        return IpcResponse::err(e);
    }
    if req.msg.cmd == "ping" {
        return IpcResponse::ok("pong");
    }

    let state = app.state::<AppState>();
    if !state.license.limits().browser_integration {
        return IpcResponse::err(
            "Brauzer integratsiyasi obuna bilan ishlaydi. MJ Fast Get DM → 🔑 Obuna bo'limini oching.",
        );
    }
    let dir = state.settings().download_dir;
    let ctx = RequestContext {
        referrer: req.msg.referrer.clone(),
        cookies: req.msg.cookies.clone(),
        user_agent: req.msg.user_agent.clone(),
    };
    match state
        .manager
        .add(&req.msg.url, dir, req.msg.file_name.clone(), ctx)
    {
        Ok(job) => {
            let _ = state.store.upsert_job(&job);
            let _ = app.emit("browser-added", &job);
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.show();
                let _ = w.set_focus();
            }
            IpcResponse::ok("yuklash qo'shildi")
        }
        Err(e) => IpcResponse::err(e.to_string()),
    }
}
