# 🚀 Ishga tushirish yo'riqnomasi

Bu qo'llanma toza Windows 10/11 kompyuterdan boshlab dasturni ishga tushirish, `.exe` o'rnatuvchini yig'ish va GitHub'ga xavfsiz yuklashni bosqichma-bosqich ko'rsatadi.

> ⏱ Birinchi marta taxminan 30–40 daqiqa ketadi (asosan yuklab olish va kompilyatsiya). Keyingi safar 1–2 daqiqa.

---

## 1-qadam. Kerakli dasturlarni o'rnatish (bir martalik)

| # | Dastur | Qayerdan | Izoh |
|---|---|---|---|
| 1 | **Visual Studio Build Tools 2022** | https://visualstudio.microsoft.com/visual-cpp-build-tools/ | O'rnatishda **"Desktop development with C++"** ni belgilang |
| 2 | **WebView2 Runtime** | https://developer.microsoft.com/microsoft-edge/webview2/ | Windows 11'da odatda allaqachon bor |
| 3 | **Rust** | https://rustup.rs → `rustup-init.exe` | Standart variantni tanlang (Enter) |
| 4 | **Git** | https://git-scm.com/download/win | |

O'rnatgandan keyin **yangi** PowerShell oynasini oching va tekshiring:

```powershell
rustc --version     # rustc 1.77 yoki yangiroq
cargo --version
git --version
```

Tauri CLI'ni o'rnating (5–10 daqiqa):

```powershell
cargo install tauri-cli --version "^2" --locked
```

## 2-qadam. Loyihani ochish

ZIP'dan foydalansangiz, arxivni masalan `C:\Projects\MJ_Fast_Get_DM` ga oching. Keyin:

```powershell
cd C:\Projects\MJ_Fast_Get_DM
```

## 3-qadam. Testlarni yurgizish

```powershell
cargo test --workspace
```

Kutilgan natija: barcha qatorlarda `test result: ok`, jami **115 passed, 0 failed** (`cargo test --workspace`).

## 4-qadam. Dvigatelni CLI orqali sinash (ixtiyoriy)

```powershell
cargo run --release -p mjfg-engine --bin mjfg-cli -- https://proof.ovh.net/files/100Mb.dat -o $HOME\Downloads -c 8
```

URL o'rniga istalgan to'g'ridan-to'g'ri fayl havolasini qo'yish mumkin. `Ctrl+C` bosilsa yuklash pauzaga o'tadi. Shu buyruqni qayta yurgizsangiz, qolgan joyidan davom etadi.

## 5-qadam. Dasturni ishlab chiqish rejimida ochish

```powershell
powershell -ExecutionPolicy Bypass -File scripts\dev.ps1
```

Dastur oynasi ochiladi. **＋ Qo'shish** tugmasini bosing, URL kiriting va **Yuklashni boshlash** ni bosing.

## 6-qadam. Tayyor o'rnatuvchini yig'ish (.exe / .msi)

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-windows.ps1
```

Natija quyidagi papkalarda paydo bo'ladi:

```
target\release\bundle\nsis\MJ Fast Get DM_0.1.0_x64-setup.exe   ← tavsiya etiladi
target\release\bundle\msi\MJ Fast Get DM_0.1.0_x64_en-US.msi
```

`setup.exe` administrator huquqisiz, joriy foydalanuvchi uchun o'rnatadi va brauzer ko'prigini avtomatik ro'yxatdan o'tkazadi.

> ⚠️ **SmartScreen ogohlantirishi.** Imzolanmagan `.exe` uchun Windows "Unknown publisher" deb ogohlantiradi. "More info" → "Run anyway" ni bosing. Ommaga tarqatish uchun kod imzosi sertifikati kerak (SECURITY.md'ga qarang).

## 7-qadam. Brauzer kengaytmasini o'rnatish

1. Chrome'da `chrome://extensions` ni oching (Edge'da `edge://extensions`).
2. O'ng yuqoridagi **Developer mode** ni yoqing.
3. **Load unpacked** ni bosing va loyihadagi `extension` papkasini tanlang.
4. Kengaytma ID'si **`cikgjbnlmhfejcbaaapbhdcknmocfhba`** bo'lishi kerak. ID `manifest.json`dagi ochiq kalit bilan qat'iy belgilangan.
5. Agar dasturni `setup.exe` orqali o'rnatgan bo'lsangiz, ko'prik allaqachon ro'yxatdan o'tgan. Faqat `dev` rejimida ishlayotgan bo'lsangiz, ko'prikni qo'lda ro'yxatdan o'tkazing:

```powershell
cargo build --release -p mjfg-native-host
powershell -ExecutionPolicy Bypass -File installer\install-native-host.ps1 -HostPath target\release\mjfg-native-host.exe
```

6. Kengaytma ikonkasini bosing. **"✓ Dastur bilan aloqa bor"** yozuvi chiqishi kerak.

## 7.5-qadam. Obuna tizimini sozlash

Server, Telegram bot va admin panelni sozlash bo'yicha alohida bosqichma-bosqich qo'llanma bor: **[OBUNA_TIZIMI.md → 2. Birinchi sozlash](OBUNA_TIZIMI.md#2-birinchi-sozlash-bir-martalik-20-daqiqa)**.

Qisqacha tartib:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-admin.ps1   # 1) admin panel → master parol
# 2) VPS: server/.env to'ldirish → docker compose up -d
# 3) mjfg-license-server trust → config\license-trust.json
$env:MJFG_LICENSE_SERVER="https://license.domeningiz.uz"
powershell -ExecutionPolicy Bypass -File scripts\build-windows.ps1  # 4) mijoz dasturi
```

> Obuna tizimi sozlanmagan bo'lsa ham dastur ishlaydi, lekin faqat **bepul rejimda** (2 ulanish, 1 parallel yuklash).

## 8-qadam. GitHub'ga xavfsiz yuklash

### 8.1 Yuklashdan oldin tekshiruv

```powershell
# Git Bash yoki WSL'da:
./scripts/check.sh            # format + clippy + test + sirlar skani
```

Repoga tushmasligi kerak bo'lgan fayllar `.gitignore` da allaqachon bor: `.env`, `*.pem`, `*.key`, `*.pfx`, `target/`, `*.sqlite`, `*.mjfg.part`.

### 8.2 Pre-commit hook'ni yoqish (tavsiya etiladi)

```bash
git config core.hooksPath .githooks
```

Shundan keyin har bir commit oldidan sirlar skani va format tekshiruvi avtomatik ishlaydi.

### 8.3 Repo yaratish va push

1. GitHub'da yangi repo yarating: `MJ_Fast_Get_DM`. **Private** yoki Public bo'lishi mumkin. README qo'shmang.
2. `Cargo.toml` va `README.md` dagi `DasturchiMadaminjon` ni o'z login'ingizga almashtiring.
3. Quyidagi buyruqlarni yurgizing:

```bash
git init
git add .
git status                         # ro'yxatda .env, .pem yoki target/ YO'QLIGINI tekshiring
git commit -m "feat: MJ Fast Get DM v0.1.0 — dastlabki versiya"
git branch -M main
git remote add origin https://github.com/DasturchiMadaminjon/MJ_Fast_Get_DM.git
git push -u origin main
```

4. GitHub'da **Settings → Code security** bo'limida **Secret scanning** va **Push protection** ni yoqing.
5. **Actions** bo'limida CI yashil bo'lishi kerak (test, clippy, gitleaks).

### 8.4 Avtomatik reliz (GitHub o'zi .exe yig'adi)

```bash
git tag v0.1.0
git push origin v0.1.0
```

10–15 daqiqadan keyin **Releases** bo'limida draft reliz paydo bo'ladi. Unda `setup.exe`, `.msi` va `MJ_Fast_Get_DM-extension.zip` bo'ladi. Tekshirib, **Publish** ni bosing.

---

## ❓ Muammolar va yechimlar

| Belgi | Sabab | Yechim |
|---|---|---|
| `link.exe not found` | C++ Build Tools yo'q | 1-qadamdagi 1-bandni bajaring |
| `cargo tauri: no such command` | Tauri CLI yo'q | `cargo install tauri-cli --version "^2" --locked` |
| Oyna oq yoki bo'sh | WebView2 yo'q | WebView2 Runtime'ni o'rnating |
| Kengaytma "Dastur topilmadi" deydi | Ko'prik ro'yxatdan o'tmagan | 7-qadamdagi 5-bandni bajaring, keyin brauzerni qayta oching |
| `Access is denied` (.part fayl) | Antivirus faylni ushlab turibdi | Yuklash papkasini antivirus istisnolariga qo'shing |
| Linux: `appindicator` xatosi | Tray kutubxonasi yo'q | `sudo apt install libayatana-appindicator3-1` |
| Linux build xatosi | WebKit kutubxonalari yo'q | `sudo apt install libwebkit2gtk-4.1-dev libsoup-3.0-dev librsvg2-dev libxdo-dev` |
