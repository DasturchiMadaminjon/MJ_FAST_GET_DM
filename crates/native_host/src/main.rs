//! `mjfg-native-host` — brauzer kengaytmasi va dastur o'rtasidagi ko'prik.
//!
//! Brauzer bu dasturni har bir xabar uchun ishga tushiradi (stdin/stdout).
//! Host xabarni tekshiradi va lokal TCP orqali asosiy dasturga uzatadi.
//! Dastur ishlamayotgan bo'lsa — uni ishga tushirib, qayta urinadi.

use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use mjfg_ipc::{
    ipc_file_path, read_native_message, validate_message, write_native_message, BrowserMessage,
    IpcEndpoint, IpcRequest, IpcResponse,
};

#[cfg(windows)]
const APP_EXES: [&str; 2] = ["MJ_Fast_Get_DM.exe", "mj-fast-get-dm.exe"];
#[cfg(not(windows))]
const APP_EXES: [&str; 2] = ["MJ_Fast_Get_DM", "mj-fast-get-dm"];

fn main() {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut input = stdin.lock();
    let mut output = stdout.lock();

    loop {
        let resp = match read_native_message(&mut input) {
            Ok(Some(raw)) => handle(&raw),
            Ok(None) => return, // brauzer ulanishni yopdi
            Err(e) => IpcResponse::err(format!("xabarni o'qib bo'lmadi: {e}")),
        };
        let json = serde_json::to_vec(&resp).unwrap_or_else(|_| b"{\"ok\":false}".to_vec());
        if write_native_message(&mut output, &json).is_err() {
            return;
        }
    }
}

fn handle(raw: &[u8]) -> IpcResponse {
    let msg: BrowserMessage = match serde_json::from_slice(raw) {
        Ok(m) => m,
        Err(e) => return IpcResponse::err(format!("JSON xato: {e}")),
    };
    if let Err(e) = validate_message(&msg) {
        return IpcResponse::err(e);
    }
    match send_to_app(&msg) {
        Ok(r) => r,
        Err(_) => {
            // Dastur ishlamayapti — ishga tushirib, 10 soniya kutamiz
            if launch_app().is_err() {
                return IpcResponse::err("MJ Fast Get DM topilmadi yoki ishga tushmadi");
            }
            let deadline = Instant::now() + Duration::from_secs(10);
            while Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(400));
                if let Ok(r) = send_to_app(&msg) {
                    return r;
                }
            }
            IpcResponse::err("dastur javob bermadi")
        }
    }
}

fn send_to_app(msg: &BrowserMessage) -> std::io::Result<IpcResponse> {
    let raw = std::fs::read(ipc_file_path())?;
    let ep: IpcEndpoint = serde_json::from_slice(&raw)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let addr = SocketAddr::from(([127, 0, 0, 1], ep.port));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(2))?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let req = IpcRequest {
        token: ep.token,
        msg: msg.clone(),
    };
    let mut line = serde_json::to_vec(&req)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    line.push(b'\n');
    stream.write_all(&line)?;
    let mut reader = BufReader::new(stream);
    let mut resp = String::new();
    reader.read_line(&mut resp)?;
    serde_json::from_str(&resp).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

fn launch_app() -> std::io::Result<()> {
    let exe = std::env::current_exe()?;
    let dir = exe.parent().map(PathBuf::from).unwrap_or_default();
    // O'rnatilganda host `resources/` ichida, dastur esa bir pog'ona yuqorida
    let app = APP_EXES
        .iter()
        .flat_map(|name| [dir.join(name), dir.join("..").join(name)])
        .find(|p| p.exists())
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "dastur topilmadi"))?;
    std::process::Command::new(app).arg("--minimized").spawn()?;
    Ok(())
}
