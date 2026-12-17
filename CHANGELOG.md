# O'zgarishlar tarixi

Format: [Keep a Changelog](https://keepachangelog.com/) · Versiyalash: [SemVer](https://semver.org/)

## [Unreleased]

### Qo'shildi — brauzerni dasturning o'zidan ulash
- Obuna oynasida **🌐 Brauzerni ulash** tugmasi (`bridge_install`): dastur `mjfg-native-host` ni o'z yonidan (yoki `resources\` dan) topib, manifestni `%LOCALAPPDATA%\MJ_Fast_Get_DM` ga yozadi va Chrome, Edge, Brave uchun HKCU registriga ulaydi (`reg.exe`, administrator huquqi shart emas, yangi kutubxona yo'q). Skript ishga tushirish shart emas.
- Tugma **faqat obuna brauzer integratsiyasiga ruxsat bersa** yonadi (bepul rejimda o'chiq, izohida "Obuna kerak"); buyruq o'zi ham qayta tekshiradi. Obuna xabari IPC bilan bir manbadan (`bridge::NEEDS_SUBSCRIPTION`).
- Holat qatori: `ulanmagan` / `ulangan ✓ (Chrome, Edge, Brave)` / `ko'prik fayli topilmadi` / `faqat Windows'da`. Dastur boshqa papkaga ko'chirilsa, eski yo'l aniqlanadi va tugma "Qayta ulash" ga aylanadi.
- Tugmadan keyin kengaytmani bir marta qo'shish ko'rsatmasi (`Load unpacked` + `extension\` yo'li) chiqadi.
- `YIGISH_VA_SINASH.bat` -> 5: `extension\` papkasi `dist\release\` ga nusxalanadi; yakunda mijozga nimalar beriladi (Admin EXE BERILMAYDI) yozib chiqiladi. Gen G-35.
- Testlar: mijoz 21 -> 44 (23 yangi: qidirish, manifest, ro'yxatdan o'tkazish, eskirgan yo'l, `reg` chiqishini tahlil qilish, kengaytma ID `manifest.json` dagi kalitdan hisoblangan ID bilan mosligi) + jsdom.

### Tuzatildi
- Admin panel, Kalitlar: qidiruv endi **Qurilma ID** bo'yicha ham topadi (registr, chiziqcha va `MJ` prefiksiga qaramaydi). Avval ID yozilsa ro'yxat bo'sh ko'rinar edi.

### Qo'shildi — faqat oflayn (serversiz) versiya
- Mijoz endi `config/license-trust.json` da **faqat admin (issuer) kaliti** bo'lsa ham oflayn `MJFG2` kalitni qabul qiladi (`TrustStore::offline_ready`). Avval server kaliti ham talab qilinar edi. `MJFG1` bunday build'da aniq xabar bilan rad etiladi; issuer ham, server ham bo'sh bo'lsa "sozlanmagan" xabari saqlanadi.
- `LicenseStatus`: `online_available`, `bot_available`. Bot nomi noma'lum bo'lsa "Telegram bot" tugmasi yashiriladi.
- `YIGISH_VA_SINASH.bat` -> 5: trust'da faqat issuer bo'lsa, server manzilisiz **faqat oflayn** production yig'ish taklif qilinadi. Onlayn obunaga o'tish: trust'ga server kalitini qo'shib qayta yig'ish (admin kaliti o'zgarmasin). Gen G-34.

### Qo'shildi — oflayn kalit (`MJFG2`) va botni paneldan ishga tushirish
- **Oflayn kalit:** bitta kompyuterga bog'langan, **serversiz va internetsiz** ishlaydigan kalit. Alohida modul `crates/license/src/devkey.rs`; onlayn `MJFG1` tizimiga tegilmagan. 4 tarif: **1 oy, 3 oy, 1 yil, umrbod** (`off_month`, `off_3month`, `off_year`, `off_lifetime`; narxlar namunaviy, panelda o'zgartiriladi). Eski bazalarga tariflar bir marta qo'shiladi.
- **Qurilma ID:** `MJ-XXXX-XXXX-XXXX-XXXX-CC` (64 bit + CRC-8). Mijoz dasturida ko'rinadi, "📋 Qurilma ID" tugmasi nusxalaydi. Bot: `/start d_<ID>` yoki `/qurilma <ID>` (ID oddiy matn sifatida ham tanib olinadi).
- **Bot:** oflayn tarif tanlansa ID so'raladi, keyin buyurtma o'zi davom etadi; admin `/issue <tg_id> <tarif> <qurilma_ID>`. Chek majburiy qoidasi (G-27) o'zgarmagan.
- **Admin panel:** **💻 Oflayn kalit** oynasi (ID jonli tekshiriladi), kalitlar jadvalida Qurilma ID, tarif turi (Onlayn/Oflayn). `admin_cli devkey <mijoz> <tarif> <ID>`.
- **Mijoz:** yangi holat "Kalit yaroqsiz" (boshqa kompyuter, soxta imzo, soat orqaga surilgan); oflayn kalitda "Tekshirish" yashirin, "Kalitni olib tashlash".
- **Bot tokeni paneldan:** Server → **💾 Saqlash va botni ishga tushirish**. Server tokenni `getMe` bilan tekshiradi, **shifrlab** saqlaydi va botni qayta ishga tushirmasdan almashtiradi. Yangi API: `GET /admin/v1/bot`, `POST /admin/v1/bot/start|stop`, `DELETE /admin/v1/bot/token`. Server yoqilganda tarmoq tayyor bo'lmasa, 30 soniyada qayta uriniladi.
- **VPS:** `server/deploy/DEPLOY_VPS.md` (Docker yoki systemd + Caddy, HTTPS), `Caddyfile.systemd`.
- Genlar G-30…G-33. Testlar: license 49, server 129, admin 23, mijoz 16 (+ jsdom interfeys testlari).

### Cheklovlar (ataylab)
- Oflayn kalitni serversiz **bekor qilib bo'lmaydi** (server `revoked` ni saqlaydi, mijoz tekshirmaydi). Kerak bo'lsa: ixtiyoriy "onlayn tekshiruv" bosqichi.
- Windows qayta o'rnatilsa Qurilma ID o'zgaradi: yangi kalit kerak. Reestr soxtalashtirilishi mumkin; `license.json` o'chirilsa soat himoyasi (`last_seen`) yo'qoladi.
- VPS bosqichi haqiqiy serverda sinalmagan; bot Telegram bilan faqat soxta (mock) mijoz orqali sinalgan.

### Qo'shildi — obuna tizimini to'ldirish
- **Chek majburiy:** buyurtmani chek yuborilmasdan tasdiqlab bo'lmaydi (`LicenseService::decide_order`; bot, admin API va panel uchun yagona qoida). Avval tasdiqlash tugmalari buyurtma ochilganda, chekdan oldin ham chiqar edi. Endi adminlarga tugmalar chek kelgach boradi. Kalit chiqarilmasa buyurtma `pending` ga qaytariladi.
- **Admin panel:** **🧾 Buyurtmalar** sahifasi (tasdiqlash/rad etish), **🤖 Bot sozlamalari** (to'lov ma'lumoti, qo'shimcha adminlar Telegram ID), qurilmalar jadvalida **Qurilma ID** ustuni.
- **Server API:** `GET /admin/v1/orders`, `POST /admin/v1/orders/{id}/approve|reject`, `GET|PUT /admin/v1/settings`.
- **Bot:** `/pay`, `/setpay`, `/admins`, `/addadmin`, `/deladmin`, `/unbind`. To'lov ma'lumoti va qo'shimcha adminlar bazada (`kv`) saqlanadi, `.env` qiymati standart sifatida qoladi. Qurilma nomi va ID `/kalitlarim` va `/info` da ko'rinadi.
- **Avtomatik xabarlar** (`bot::run_jobs`, har 15 soniyada): panelda qabul qilingan qaror mijozga yetkaziladi; yangi qurilma ulanganda egasiga va adminlarga xabar; obuna tugashiga 3 kun qolganda va tugagach eslatma. Har biri bir martadan (belgilar `kv` da).
- **Baza:** `orders.receipt_at`, `orders.notified` ustunlari. Eski baza o'zi yangilanadi; eski qarorlar `notified = 1` bo'ladi, shuning uchun eski mijozlarga takroriy xabar bormaydi.
- **To'lov kartalari:** alohida kartalar ro'yxati (raqam, ega, nom): qo'shish, tahrirlash, ko'rinishni o'zgartirish (o'chirmasdan yashirish), o'chirish. Raqam 13–19 raqam va Luhn bo'yicha tekshiriladi; takroriy karta rad etiladi (≤ 10). Mijoz faqat ko'rinadigan kartalarni ko'radi. Bot: `/cards`, `/addcard`, `/editcard`, `/hidecard`, `/usecard`, `/delcard`. Audit jurnaliga faqat oxirgi 4 raqam yoziladi.
- **Admin bilan aloqa:** Telegram havola (`@nom`, `t.me/nom` → `https://t.me/nom`) va telefon (`+998901234567`) ro'yxati: qo'shish, tahrirlash, yashirish, o'chirish. Mijoz uchun `/aloqa`; shuningdek buyurtma xabarida ("Savol bo'lsa") va `/yordam` da. Bot: `/contacts`, `/addcontact`, `/editcontact`, `/hidecontact`, `/usecontact`, `/delcontact`. Panel: **Server → Bot sozlamalari** da jadval va forma.
- Admin buyurtma xabarida mijoz ismi `tg://user?id=…` havolasi (bir bosishda chat ochiladi).
- `PUT /admin/v1/settings` atomik: karta, aloqa, admin ID yoki izoh xato bo'lsa hech narsa o'zgarmaydi. `SettingsPayload` ga `cards`, `contacts` qo'shildi.
- Testlar: server 87 (bot 32), admin 14. Jami 186 ta test o'tadi. Admin panel UI'si jsdom orqali haqiqiy serverga qarshi sinaldi (karta va aloqa: qo'shish, xato, tahrirlash, yashirish, o'chirish).

- **`YIGISH_VA_SINASH.bat`** va **`scripts/mjfg-setup.ps1`:** menyuli yig'ish va sinash vositasi.
  - Sinov muhitini bir bosishda tayyorlaydi (server, admin vault, trust, mijoz, demo kalit, oynalar). Sirlar `.devdata/`, EXE'lar `dist/test/` da.
  - `config/license-trust.json` ni yig'ish vaqtida vaqtincha almashtirib, doim asl baytlariga qaytaradi.
  - Obuna zanjirini avtomatik sinaydi (13 tekshiruv: aktivatsiya, `device_limit`, soxta kalit, admin API, bekor qilish).
  - Production yig'ish (`dist/release/`): trust va server manzilini tekshiradi, SHA-256 yozadi.
  - Brauzer ko'prigini ro'yxatdan o'tkazish (menyu 9).
- Sinov yig'ishi Telegram tokenidan bot nomini (`getMe`) aniqlaydi va `MJFG_BOT_URL` sifatida mijozga joylaydi: "Telegram bot orqali olish" tugmasi endi to'g'ri botni ochadi.
- **`MJFG_ADMIN_DATA_DIR`:** admin panel ma'lumotlar papkasini almashtirish (sinov haqiqiy vaultdan ajratiladi). +3 test (admin: 13, jami 118).
- **Hujjatlar:** `OBUNA_YORIQNOMASI.md` (admin panel va Telegram bot bo'yicha amaliy qo'llanma), `ISHLATISH_YORIQNOMASI.md` (birinchi yuklash, fayl nomi qoidalari, brauzer integratsiyasi).

### Tuzatildi
- `scripts/mjfg-setup.ps1`: vault paroli `state.json` dagidan farq qilsa (masalan panelda parol o'zgartirilgan), 2- va 3-menyu endi tushunarsiz `NULL` xatosi bilan emas, aniq xabar bilan to'xtaydi va hozirgi parolni so'rab `state.json` ni yangilaydi. Sinov mijozi/kalit yaratilmasa, xato darhol ko'rsatiladi.
- `scripts/mjfg-setup.ps1`: menyu 2 oldingi sinov oynalarini (tray'ga yashiringan bo'lsa ham) yig'ishdan oldin yopadi; avval "fayl band" xatosi chiqardi.
- `scripts/build-windows.ps1`: ishonchli kalitlar tekshiruvi ko'p qatorli JSON'da hech qachon mos kelmas edi (doim noto'g'ri ogohlantirish). Endi JSON o'qiladi.
- `scripts/build-windows.ps1`, `build-admin.ps1`: `cargo tauri --version 2>$null` tekshiruvi Windows PowerShell 5.1 da xato berishi mumkin edi. Endi `Get-Command cargo-tauri`.
- `.gitignore`: `.devdata/`; `.gitattributes`: `*.bat` uchun CRLF.

## [0.2.0] — 2026-12-15

### Qo'shildi — obuna tizimi
- **`crates/license`:** `MJFG1-…` kalit formati (32 bayt + Ed25519 imzo), qurilmaga bog'langan lease, tariflar, qurilma xeshi, vault (Argon2id + ChaCha20-Poly1305).
- **Litsenziya serveri** (`server/`, axum + SQLite):
  - aktivatsiya, heartbeat, qurilma limiti, bekor qilish/tiklash;
  - admin API, rate limit, audit;
  - Docker, Caddy (HTTPS) va systemd fayllari.
- **Telegram bot:**
  - foydalanuvchi uchun tariflar, sinov kaliti, buyurtma, chek yuborish va kalitlarni ko'rish;
  - admin uchun tasdiqlash tugmalari, `/issue`, `/revoke`, `/unrevoke`, `/info`, `/reset`, `/orders`, `/stats`, `/plans`.
- **Oflayn admin panel** (`admin/`, Tauri EXE):
  - master parol bilan himoya;
  - mijozlar va tariflar;
  - har bir mijoz va tarif uchun alohida kalit yaratish (500 tagacha bir vaqtda);
  - bekor qilish, qurilmalarni ko'rish va bo'shatish;
  - server bilan sinxronlash, CSV eksport, zaxira nusxa.
- **Mijoz:**
  - 🔑 Obuna oynasi, serverda real aktivatsiya, har 6 soatda heartbeat;
  - 7 kunlik oflayn ishlash, soat orqaga surilganini aniqlash;
  - tarif cheklovlari: ulanishlar, parallel yuklashlar, brauzer integratsiyasi.
- Reliz workflow endi admin panel va Linux server arxivini ham yig'adi.
- 64 ta yangi test (jami 115).

### O'zgardi
- Asboblar paneli ixchamlashtirildi ("Hammasi" tugmalari ikonkaga aylandi).

## [0.1.0] — 2026-12-11

### Qo'shildi
- **Dvigatel:** dinamik segmentatsiya (1–32 ulanish), probe (Range, ETag, Content-Disposition), resume (`.mjfg.meta`, atomik), o'sib boruvchi kutish bilan qayta urinish, token bucket tezlik cheklovi, bitta oqim rejimi.
- **Menejer:** navbat, `max_concurrent`, holatlar mashinasi, hodisalar oqimi.
- **Saqlash:** SQLite (tarix va sozlamalar), WAL rejimi, sxema versiyasi.
- **Desktop ilova (Tauri 2):** jadval, filtrlar, segmentlar xaritasi, sozlamalar, tray, bitta nusxa (single instance), `--minimized`.
- **Brauzer integratsiyasi:** MV3 kengaytmasi (Chrome, Edge, Brave), native host, lokal IPC (token bilan).
- **CLI:** `mjfg-cli`.
- **Infratuzilma:** CI (fmt, clippy, test, gitleaks), Windows reliz workflow, dependabot, pre-commit hook.
- **Hujjatlar:** README, ISHGA_TUSHIRISH, YORIQNOMA, INSTRUCTIONS, ARCHITECTURE, GENETIC_CODE, SECURITY.
- 51 ta avtomatik test.
