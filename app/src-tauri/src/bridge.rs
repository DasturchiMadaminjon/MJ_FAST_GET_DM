//! Brauzer ko'prigini (Native Messaging host) dasturning o'zidan ro'yxatdan o'tkazish.
//!
//! Zanjir: brauzer → registr kaliti → manifest JSON → `mjfg-native-host` ning yo'li.
//! Dastur `MJ_Fast_Get_DM.exe` yonidagi (yoki `resources\` ichidagi) hostni topadi,
//! manifestni yozadi va Chrome / Edge / Brave uchun joriy foydalanuvchi (HKCU) registriga
//! ulaydi — administrator huquqi kerak emas. Faqat obuna faol bo'lganda ishlaydi.
//!
//! Registrga yozish `Registry` interfeysi orqasida: sinovlarda soxta, Windows'da `reg.exe`.

use std::path::{Path, PathBuf};

use serde::Serialize;

/// Native Messaging host nomi (kengaytma `background.js` dagi `HOST` bilan bir xil).
pub const HOST_NAME: &str = "uz.mjfastget.dm";
/// Kengaytmaning qat'iy ID'si (`extension/manifest.json` dagi `key` dan kelib chiqadi).
pub const EXTENSION_ID: &str = "cikgjbnlmhfejcbaaapbhdcknmocfhba";
/// Obunasiz foydalanuvchiga ko'rsatiladigan xabar (IPC va tugma uchun bir xil).
pub const NEEDS_SUBSCRIPTION: &str =
    "Brauzer integratsiyasi obuna bilan ishlaydi. MJ Fast Get DM → 🔑 Obuna bo'limini oching.";

/// (brauzer nomi, HKCU ichidagi asosiy kalit).
pub const BROWSERS: [(&str, &str); 3] = [
    ("Chrome", r"Software\Google\Chrome"),
    ("Edge", r"Software\Microsoft\Edge"),
    ("Brave", r"Software\BraveSoftware\Brave-Browser"),
];

#[cfg(windows)]
const HOST_EXE: &str = "mjfg-native-host.exe";
#[cfg(not(windows))]
const HOST_EXE: &str = "mjfg-native-host";

/// Registr (yoki unga o'xshash saqlash) — sinash uchun almashtiriladi.
pub trait Registry {
    /// Kalitning standart qiymatini yozadi (kalit bo'lmasa yaratadi).
    fn set_default(&self, key: &str, value: &str) -> Result<(), String>;
    /// Kalitning standart qiymatini o'qiydi (yo'q bo'lsa `None`).
    fn get_default(&self, key: &str) -> Option<String>;
}

/// Ko'prik holati (frontend uchun).
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct BridgeStatus {
    /// Bu tizimda avtomatik ulash qo'llab-quvvatlanadimi (hozircha faqat Windows).
    pub supported: bool,
    /// `mjfg-native-host` dastur yonida topildimi.
    pub host_found: bool,
    /// Kamida bitta brauzer joriy hostga ulanganmi.
    pub installed: bool,
    /// Joriy hostga ulangan brauzerlar.
    pub browsers: Vec<String>,
    /// Kengaytma papkasi (topilsa).
    pub extension_dir: Option<String>,
}

/// `install` natijasi.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct BridgeReport {
    pub browsers: Vec<String>,
    pub host_path: String,
    pub manifest_path: String,
    pub extension_dir: Option<String>,
}

/// Obuna brauzer integratsiyasiga ruxsat bermasa — xato.
pub fn ensure_allowed(browser_integration: bool) -> Result<(), String> {
    if browser_integration {
        Ok(())
    } else {
        Err(NEEDS_SUBSCRIPTION.to_string())
    }
}

/// HKCU ichidagi to'liq kalit yo'li.
pub fn registry_key(browser_base: &str) -> String {
    format!(r"HKCU\{browser_base}\NativeMessagingHosts\{HOST_NAME}")
}

/// Dastur papkasi va uning `resources\` ichki papkasida nomli fayl/papkani qidiradi.
fn find_beside(app_exe: &Path, rel: &[&str], accept: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let dir = app_exe.parent()?;
    let join = |base: PathBuf| rel.iter().fold(base, |p, part| p.join(part));
    [join(dir.to_path_buf()), join(dir.join("resources"))]
        .into_iter()
        .find(|p| accept(p))
}

/// `mjfg-native-host` ni dastur papkasidan yoki `resources\` dan qidiradi.
pub fn find_host(app_exe: &Path) -> Option<PathBuf> {
    find_beside(app_exe, &[HOST_EXE], |p| p.is_file())
}

/// `extension\` papkasini (ichida `manifest.json` bor) qidiradi.
pub fn find_extension_dir(app_exe: &Path) -> Option<PathBuf> {
    find_beside(app_exe, &["extension"], |p| {
        p.join("manifest.json").is_file()
    })
}

/// Native Messaging manifest JSON matni.
pub fn manifest_json(host: &Path) -> String {
    let manifest = serde_json::json!({
        "name": HOST_NAME,
        "description": "MJ Fast Get DM native messaging host",
        "path": host.to_string_lossy(),
        "type": "stdio",
        "allowed_origins": [format!("chrome-extension://{EXTENSION_ID}/")],
    });
    serde_json::to_string_pretty(&manifest).unwrap_or_default()
}

/// Manifest fayli joylashadigan papka: `%LOCALAPPDATA%\MJ_Fast_Get_DM`
/// (o'rnatuvchi skript `install-native-host.ps1` bilan bir xil joy).
pub fn manifest_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join(mjfg_ipc::APP_DIR_NAME)
}

fn manifest_path_in(manifest_dir: &Path) -> PathBuf {
    manifest_dir.join(format!("{HOST_NAME}.json"))
}

/// Hostni topadi, manifestni yozadi va brauzerlarni ulaydi.
///
/// Hech bo'lmaganda bitta brauzer ulansa muvaffaqiyat; hech biri ulanmasa xato.
pub fn install(
    app_exe: &Path,
    manifest_dir: &Path,
    reg: &dyn Registry,
) -> Result<BridgeReport, String> {
    let host = find_host(app_exe).ok_or_else(|| {
        format!("{HOST_EXE} topilmadi: u MJ_Fast_Get_DM bilan bir papkada bo'lishi kerak")
    })?;
    if !host.is_absolute() {
        return Err(format!("ko'prik yo'li to'liq emas: {}", host.display()));
    }

    std::fs::create_dir_all(manifest_dir)
        .map_err(|e| format!("manifest papkasini yaratib bo'lmadi: {e}"))?;
    let manifest_path = manifest_path_in(manifest_dir);
    // BOM'siz UTF-8: Chrome BOM'li JSON'ni o'qimaydi (`fs::write` BOM qo'shmaydi)
    std::fs::write(&manifest_path, manifest_json(&host))
        .map_err(|e| format!("manifestni yozib bo'lmadi: {e}"))?;
    let manifest_str = manifest_path.to_string_lossy().to_string();

    let mut browsers = Vec::new();
    let mut errors = Vec::new();
    for (name, base) in BROWSERS {
        match reg.set_default(&registry_key(base), &manifest_str) {
            Ok(()) => browsers.push(name.to_string()),
            Err(e) => errors.push(format!("{name}: {e}")),
        }
    }
    if browsers.is_empty() {
        return Err(format!(
            "hech bir brauzer ro'yxatdan o'tmadi ({})",
            errors.join("; ")
        ));
    }
    Ok(BridgeReport {
        browsers,
        host_path: host.to_string_lossy().to_string(),
        manifest_path: manifest_str,
        extension_dir: find_extension_dir(app_exe).map(|p| p.to_string_lossy().to_string()),
    })
}

/// Manifest hozirgi hostga ishora qilyaptimi.
fn manifest_points_to(manifest_path: &Path, host: &Path) -> bool {
    std::fs::read(manifest_path)
        .ok()
        .and_then(|raw| serde_json::from_slice::<serde_json::Value>(&raw).ok())
        .and_then(|v| v["path"].as_str().map(str::to_owned))
        .is_some_and(|p| p == host.to_string_lossy())
}

/// Joriy holatni tekshiradi.
///
/// Eslatma: `reg query` chiqishi OEM kodlashda; yo'lda lotin bo'lmagan harf bo'lsa taqqoslash
/// muvaffaqiyatsiz bo'lib, "ulanmagan" ko'rinishi mumkin — tugmani qayta bosish zararsiz.
pub fn status(app_exe: &Path, manifest_dir: &Path, reg: &dyn Registry) -> BridgeStatus {
    let host = find_host(app_exe);
    let manifest_path = manifest_path_in(manifest_dir);
    let manifest_str = manifest_path.to_string_lossy().to_string();
    let fresh = host
        .as_deref()
        .is_some_and(|h| manifest_points_to(&manifest_path, h));
    let browsers = if fresh {
        BROWSERS
            .iter()
            .filter(|(_, base)| {
                reg.get_default(&registry_key(base)).as_deref() == Some(&manifest_str)
            })
            .map(|(name, _)| name.to_string())
            .collect()
    } else {
        Vec::new()
    };
    BridgeStatus {
        supported: cfg!(windows),
        host_found: host.is_some(),
        installed: !browsers.is_empty(),
        browsers,
        extension_dir: find_extension_dir(app_exe).map(|p| p.to_string_lossy().to_string()),
    }
}

/// `reg query` chiqishidan standart qiymatni ajratadi (tilga bog'liq emas: `REG_SZ` dan keyin).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn parse_reg_query(output: &str) -> Option<String> {
    output.lines().find_map(|line| {
        let idx = line.find("REG_SZ")?;
        let value = line[idx + "REG_SZ".len()..].trim();
        (!value.is_empty()).then(|| value.to_string())
    })
}

/// `reg add` argumentlari (har biri alohida — qo'shtirnoq muammosi yo'q).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn reg_add_args(key: &str, value: &str) -> Vec<String> {
    ["add", key, "/ve", "/t", "REG_SZ", "/d", value, "/f"]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

/// Haqiqiy tizim registri (Windows: `reg.exe`).
pub struct SystemRegistry;

#[cfg(windows)]
impl SystemRegistry {
    fn reg(args: &[String]) -> std::io::Result<std::process::Output> {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("reg")
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
    }
}

#[cfg(windows)]
impl Registry for SystemRegistry {
    fn set_default(&self, key: &str, value: &str) -> Result<(), String> {
        let out = Self::reg(&reg_add_args(key, value)).map_err(|e| e.to_string())?;
        if out.status.success() {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
        }
    }

    fn get_default(&self, key: &str) -> Option<String> {
        let args = ["query", key, "/ve"].map(String::from);
        let out = Self::reg(&args).ok()?;
        out.status
            .success()
            .then(|| parse_reg_query(&String::from_utf8_lossy(&out.stdout)))
            .flatten()
    }
}

#[cfg(not(windows))]
impl Registry for SystemRegistry {
    fn set_default(&self, _key: &str, _value: &str) -> Result<(), String> {
        Err("brauzerni avtomatik ulash hozircha faqat Windows'da (Linux/macOS: installer/install-native-host.sh)".into())
    }

    fn get_default(&self, _key: &str) -> Option<String> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::fs;

    #[derive(Default)]
    struct FakeRegistry {
        map: RefCell<HashMap<String, String>>,
        fail_on: Vec<String>,
    }

    impl Registry for FakeRegistry {
        fn set_default(&self, key: &str, value: &str) -> Result<(), String> {
            if self.fail_on.iter().any(|f| key.contains(f.as_str())) {
                return Err("ruxsat yo'q".into());
            }
            self.map.borrow_mut().insert(key.into(), value.into());
            Ok(())
        }
        fn get_default(&self, key: &str) -> Option<String> {
            self.map.borrow().get(key).cloned()
        }
    }

    /// `<tmp>/app/MJ_Fast_Get_DM(.exe)` va (ixtiyoriy) host yaratadi.
    fn app_dir(tmp: &Path, with_host: bool) -> PathBuf {
        let dir = tmp.join("app");
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("MJ_Fast_Get_DM.exe");
        fs::write(&exe, b"app").unwrap();
        if with_host {
            fs::write(dir.join(HOST_EXE), b"host").unwrap();
        }
        exe
    }

    // ---- ruxsat ----

    #[test]
    fn free_plan_cannot_install_bridge() {
        assert_eq!(ensure_allowed(false), Err(NEEDS_SUBSCRIPTION.to_string()));
    }

    #[test]
    fn subscribed_plan_may_install_bridge() {
        assert_eq!(ensure_allowed(true), Ok(()));
    }

    // ---- qidirish ----

    #[test]
    fn finds_host_next_to_the_app() {
        let t = tempfile::tempdir().unwrap();
        let exe = app_dir(t.path(), true);
        assert_eq!(find_host(&exe), Some(exe.parent().unwrap().join(HOST_EXE)));
    }

    #[test]
    fn finds_host_in_resources_folder_of_an_installed_app() {
        let t = tempfile::tempdir().unwrap();
        let exe = app_dir(t.path(), false);
        let res = exe.parent().unwrap().join("resources");
        fs::create_dir_all(&res).unwrap();
        fs::write(res.join(HOST_EXE), b"host").unwrap();
        assert_eq!(find_host(&exe), Some(res.join(HOST_EXE)));
    }

    #[test]
    fn missing_host_is_none() {
        let t = tempfile::tempdir().unwrap();
        let exe = app_dir(t.path(), false);
        assert_eq!(find_host(&exe), None);
    }

    #[test]
    fn extension_dir_needs_a_manifest_inside() {
        let t = tempfile::tempdir().unwrap();
        let exe = app_dir(t.path(), true);
        let ext = exe.parent().unwrap().join("extension");
        fs::create_dir_all(&ext).unwrap();
        assert_eq!(find_extension_dir(&exe), None, "manifest.json yo'q");
        fs::write(ext.join("manifest.json"), b"{}").unwrap();
        assert_eq!(find_extension_dir(&exe), Some(ext));
    }

    // ---- manifest ----

    #[test]
    fn manifest_trusts_only_our_extension() {
        let json = manifest_json(Path::new("/opt/mj/mjfg-native-host"));
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["name"], HOST_NAME);
        assert_eq!(v["type"], "stdio");
        assert_eq!(v["path"], "/opt/mj/mjfg-native-host");
        assert_eq!(
            v["allowed_origins"],
            serde_json::json!([format!("chrome-extension://{EXTENSION_ID}/")])
        );
    }

    #[test]
    fn extension_id_matches_extension_key() {
        use base64::Engine;
        use sha2::{Digest, Sha256};
        let manifest: serde_json::Value =
            serde_json::from_str(include_str!("../../../extension/manifest.json")).unwrap();
        let der = base64::engine::general_purpose::STANDARD
            .decode(manifest["key"].as_str().unwrap())
            .unwrap();
        let hash = Sha256::digest(&der);
        let id: String = hash[..16]
            .iter()
            .flat_map(|b| [b >> 4, b & 0x0f])
            .map(|n| (b'a' + n) as char)
            .collect();
        assert_eq!(id, EXTENSION_ID);
    }

    #[test]
    fn installer_files_use_the_same_ids() {
        for text in [
            include_str!("../../../installer/native-host-manifest.json"),
            include_str!("../../../installer/install-native-host.ps1"),
        ] {
            assert!(text.contains(EXTENSION_ID));
            assert!(text.contains(HOST_NAME));
        }
    }

    #[test]
    fn registry_key_is_under_hkcu_native_messaging_hosts() {
        assert_eq!(
            registry_key(r"Software\Google\Chrome"),
            r"HKCU\Software\Google\Chrome\NativeMessagingHosts\uz.mjfastget.dm"
        );
    }

    // ---- o'rnatish ----

    #[test]
    fn install_writes_manifest_and_registers_every_browser() {
        let t = tempfile::tempdir().unwrap();
        let exe = app_dir(t.path(), true);
        let mdir = t.path().join("local");
        let reg = FakeRegistry::default();

        let rep = install(&exe, &mdir, &reg).unwrap();

        let manifest = mdir.join(format!("{HOST_NAME}.json"));
        assert_eq!(rep.manifest_path, manifest.to_string_lossy());
        assert_eq!(rep.browsers, vec!["Chrome", "Edge", "Brave"]);
        let v: serde_json::Value = serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
        assert_eq!(
            v["path"],
            exe.parent()
                .unwrap()
                .join(HOST_EXE)
                .to_string_lossy()
                .as_ref()
        );
        for (_, base) in BROWSERS {
            assert_eq!(
                reg.get_default(&registry_key(base)),
                Some(manifest.to_string_lossy().to_string())
            );
        }
    }

    #[test]
    fn manifest_is_written_without_a_bom() {
        let t = tempfile::tempdir().unwrap();
        let exe = app_dir(t.path(), true);
        let mdir = t.path().join("local");
        install(&exe, &mdir, &FakeRegistry::default()).unwrap();
        let bytes = fs::read(mdir.join(format!("{HOST_NAME}.json"))).unwrap();
        assert_ne!(
            &bytes[..3],
            &[0xEF, 0xBB, 0xBF],
            "Chrome BOM'li JSON'ni o'qimaydi"
        );
    }

    #[test]
    fn install_without_host_fails_and_touches_nothing() {
        let t = tempfile::tempdir().unwrap();
        let exe = app_dir(t.path(), false);
        let mdir = t.path().join("local");
        let reg = FakeRegistry::default();

        let err = install(&exe, &mdir, &reg).unwrap_err();

        assert!(err.contains("topilmadi"), "{err}");
        assert!(reg.map.borrow().is_empty());
        assert!(!mdir.exists());
    }

    #[test]
    fn install_survives_one_browser_failing() {
        let t = tempfile::tempdir().unwrap();
        let exe = app_dir(t.path(), true);
        let reg = FakeRegistry {
            fail_on: vec!["BraveSoftware".into()],
            ..Default::default()
        };
        let rep = install(&exe, &t.path().join("l"), &reg).unwrap();
        assert_eq!(rep.browsers, vec!["Chrome", "Edge"]);
    }

    #[test]
    fn install_fails_when_no_browser_accepts_it() {
        let t = tempfile::tempdir().unwrap();
        let exe = app_dir(t.path(), true);
        let reg = FakeRegistry {
            fail_on: vec!["NativeMessagingHosts".into()],
            ..Default::default()
        };
        let err = install(&exe, &t.path().join("l"), &reg).unwrap_err();
        assert!(err.contains("ro'yxatdan o'tmadi"), "{err}");
    }

    #[test]
    fn install_twice_is_harmless() {
        let t = tempfile::tempdir().unwrap();
        let exe = app_dir(t.path(), true);
        let reg = FakeRegistry::default();
        let mdir = t.path().join("l");
        install(&exe, &mdir, &reg).unwrap();
        assert!(install(&exe, &mdir, &reg).is_ok());
    }

    // ---- holat ----

    #[test]
    fn status_before_and_after_install() {
        let t = tempfile::tempdir().unwrap();
        let exe = app_dir(t.path(), true);
        let mdir = t.path().join("l");
        let reg = FakeRegistry::default();

        let before = status(&exe, &mdir, &reg);
        assert!(before.host_found);
        assert!(!before.installed);
        assert!(before.browsers.is_empty());

        install(&exe, &mdir, &reg).unwrap();
        let after = status(&exe, &mdir, &reg);
        assert!(after.installed);
        assert_eq!(after.browsers, vec!["Chrome", "Edge", "Brave"]);
    }

    #[test]
    fn status_detects_a_stale_host_path_after_moving_the_app() {
        let t = tempfile::tempdir().unwrap();
        let old_exe = app_dir(t.path(), true);
        let mdir = t.path().join("l");
        let reg = FakeRegistry::default();
        install(&old_exe, &mdir, &reg).unwrap();

        // dastur boshqa papkaga ko'chirildi
        let moved = t.path().join("moved");
        fs::create_dir_all(&moved).unwrap();
        fs::write(moved.join("MJ_Fast_Get_DM.exe"), b"app").unwrap();
        fs::write(moved.join(HOST_EXE), b"host").unwrap();

        let st = status(&moved.join("MJ_Fast_Get_DM.exe"), &mdir, &reg);
        assert!(st.host_found);
        assert!(!st.installed, "manifest eski yo'lga ishora qilmoqda");
    }

    #[test]
    fn status_without_host_reports_it() {
        let t = tempfile::tempdir().unwrap();
        let exe = app_dir(t.path(), false);
        let st = status(&exe, &t.path().join("l"), &FakeRegistry::default());
        assert!(!st.host_found);
        assert!(!st.installed);
    }

    // ---- reg.exe ----

    #[test]
    fn parses_english_reg_query_output() {
        let out = "\r\nHKEY_CURRENT_USER\\Software\\Google\\Chrome\\NativeMessagingHosts\\uz.mjfastget.dm\r\n    (Default)    REG_SZ    C:\\Users\\a b\\AppData\\Local\\MJ\\uz.mjfastget.dm.json\r\n\r\n";
        assert_eq!(
            parse_reg_query(out),
            Some(r"C:\Users\a b\AppData\Local\MJ\uz.mjfastget.dm.json".to_string())
        );
    }

    #[test]
    fn parses_russian_reg_query_output() {
        let out =
            "HKEY_CURRENT_USER\\Software\\X\r\n    (По умолчанию)    REG_SZ    D:\\mj\\m.json\r\n";
        assert_eq!(parse_reg_query(out), Some(r"D:\mj\m.json".to_string()));
    }

    #[test]
    fn reg_query_without_a_value_is_none() {
        assert_eq!(parse_reg_query("HKEY_CURRENT_USER\\Software\\X\r\n"), None);
        assert_eq!(parse_reg_query(""), None);
        assert_eq!(parse_reg_query("    (Default)    REG_SZ    \r\n"), None);
    }

    #[test]
    fn reg_add_args_are_separate_and_unquoted() {
        assert_eq!(
            reg_add_args(r"HKCU\Software\X", r"C:\a b\m.json"),
            vec![
                "add",
                r"HKCU\Software\X",
                "/ve",
                "/t",
                "REG_SZ",
                "/d",
                r"C:\a b\m.json",
                "/f"
            ]
        );
    }
}
