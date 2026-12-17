# 🏗 Arxitektura va ishlash mexanizmlari

## 1. Tizim diagrammasi

```text
┌──────────────────── Brauzer (Chrome / Edge / Brave) ────────────────────┐
│  extension/background.js (MV3)                                          │
│   • downloads.onCreated → yuklashni bekor qiladi, URL + cookie + referer│
│   • contextMenus → "MJ Fast Get bilan yuklash"                          │
└───────────────┬─────────────────────────────────────────────────────────┘
                │ Native Messaging: [u32 uzunlik][JSON]  (stdin/stdout)
┌───────────────▼───────────────┐
│ crates/native_host            │  mjfg-native-host(.exe)
│  • xabarni tekshiradi         │  • dastur ishlamasa — ishga tushiradi
└───────────────┬───────────────┘
                │ TCP 127.0.0.1:<port>, 1 qator JSON + token  (ipc.json)
┌───────────────▼──────────────────────────────────────────────────────────┐
│ app/src-tauri  (orkestratsiya qatlami)                                    │
│  ipc_server.rs ── commands.rs ── tray.rs ── lib.rs (setup, forward_events)│
│         │              │                         │                        │
│         └──────────────┴──────► DownloadManager ◄┘                        │
│                                       │  broadcast<ManagerEvent>          │
│  app/ui (HTML/JS) ◄── "job-event" ────┤──────────► mjfg-storage (SQLite)  │
└───────────────────────────────────────┼──────────────────────────────────┘
                                        │
┌───────────────────────────────────────▼──────────────────────────────────┐
│ crates/engine                                                            │
│  manager ─► downloader ─┬─► probe          (server ma'lumotlari)          │
│                         ├─► segmenter      (sof mantiq, IO yo'q)          │
│                         ├─► worker × N     (GET Range → reserve/write/adv)│
│                         ├─► rate_limiter   (token bucket, umumiy)         │
│                         ├─► writer         (preallocate, write_at)        │
│                         └─► meta           (.mjfg.meta, atomik)           │
└──────────────────────────────────────────────────────────────────────────┘
```

## 2. Modullar

| Modul | Fayl | Yagona vazifasi |
|---|---|---|
| Konfiguratsiya | `crates/engine/src/config.rs` | `EngineConfig`, `RequestContext`, HTTP mijoz yaratish |
| Probe | `crates/engine/src/probe.rs` | Hajm, Range, ETag va fayl nomini aniqlash; URL'ni tekshirish |
| Fayl nomi | `crates/engine/src/filename.rs` | Content-Disposition yoki URL'dan nom olish, tozalash, `unique_path` |
| Segmenter | `crates/engine/src/segmenter.rs` | Segmentlar jadvali: `assign`, `reserve`, `advance`, `release` |
| Tezlik cheklovi | `crates/engine/src/rate_limiter.rs` | Token bucket |
| Meta | `crates/engine/src/meta.rs` | Resume holatini atomik saqlash va tiklash |
| Yozuvchi | `crates/engine/src/writer.rs` | Oldindan joy ajratish, offset bo'yicha yozish |
| Orkestrator | `crates/engine/src/downloader.rs` | `run()`: probe → worker'lar → progress → yakunlash |
| Menejer | `crates/engine/src/manager.rs` | Navbat, holatlar mashinasi, hodisalar |
| CLI | `crates/engine/src/bin/mjfg-cli.rs` | Dvigatelni UI'siz ishlatish |
| Saqlash | `crates/storage/src/lib.rs` | SQLite: `jobs` va `settings` jadvallari |
| IPC protokoli | `crates/native_host/src/lib.rs` | Xabar turlari, Native Messaging o'qish/yozish, validatsiya |
| Native host | `crates/native_host/src/main.rs` | Brauzer ↔ dastur ko'prigi |
| Ko'prikni ulash | `app/src-tauri/src/bridge.rs` | Hostni topadi, manifest yozadi, Chrome/Edge/Brave HKCU registriga ulaydi (`Registry` interfeysi, Windows'da `reg.exe`); faqat obuna bilan (G-35) |
| Ilova | `app/src-tauri/src/*.rs` | Tauri buyruqlari, IPC server, tray, hodisalarni uzatish |
| UI | `app/ui/*` | Jadval, filtrlar, segmentlar xaritasi, oynalar |
| Kengaytma | `extension/*` | Yuklashlarni ushlash va uzatish |

Bog'liqlik yo'nalishi faqat **bir tomonga**: `app → storage → engine` va `app → native_host(lib)`. Dvigatel UI, Tauri yoki SQLite haqida hech narsa bilmaydi.

## 3. Ma'lumot oqimi: brauzerdan yuklash

1. Foydalanuvchi brauzerda havolani bosadi va `downloads.onCreated` ishga tushadi.
2. Kengaytma faylni tekshiradi (kengaytma ro'yxatda yoki hajm ≥ minimal). Mos kelsa, brauzer yuklashini bekor qilib (`cancel` + `erase`), cookie'larni yig'adi.
3. `sendNativeMessage("uz.mjfastget.dm", {cmd:"add", url, referrer, cookies, user_agent})` yuboriladi.
4. `mjfg-native-host` xabarni tekshiradi (≤1 MB, faqat http/https, ma'lum buyruq), `ipc.json` dan port va tokenni o'qib, TCP orqali yuboradi.
5. `ipc_server.rs` tokenni doimiy vaqtda solishtiradi, so'ng `manager.add(...)` chaqiradi.
6. `DownloadManager::pump()` bo'sh o'rin bo'lsa vazifani ishga tushiradi va `Downloader::run()` ni chaqiradi.
7. Progress har 500 ms da `ManagerEvent::Updated` sifatida chiqadi va `forward_events` orqali UI'ga (`job-event`) hamda SQLite'ga yetadi. Bazaga har 3 sekundda yoki holat o'zgarganda yoziladi.
8. Yakunda `.part` fayl asl nomga o'zgartiriladi, `.meta` o'chiriladi va `Completed` hodisasi chiqadi.

## 4. Dinamik segmentatsiya

```text
Boshlanish (8 ulanish, 300 MB):
|== w0 ==|== w1 ==|== w2 ==|== w3 ==|== w4 ==|== w5 ==|== w6 ==|== w7 ==|

w3 o'z bo'lagini tugatdi → eng katta qolgan bo'lak (masalan w5) bo'linadi:
                                   cursor     mid
|########|########|########|########|####·····|·····|========|...
                                    └─ w5 ──┘ └ w3 ┘
```

**Algoritm** (`SegmentTable::assign`):
1. Egasiz va tugamagan segment bo'lsa, o'shani beradi. Bu pauzadan keyin yoki ulanish xato bergandan keyin bo'ladi.
2. Aks holda **qolgan hajmi eng katta** segment tanlanadi. Agar `remaining ≥ min_split` (standart 1 MB) bo'lsa, `mid = cursor + remaining/2` nuqtada bo'linadi. Eski segment `[cursor, mid-1]` bo'lib qoladi, yangisi `[mid, end]` bo'lib, so'ragan worker'ga beriladi.
3. Bo'lish uchun yetarli joy qolmasa, worker ishini tugatadi.

**Yozish protokoli** (har bir ≤256 KB bo'lak uchun):

```text
lock → n = reserve(seg, pos, len) → unlock      // n = min(len, end+1-pos)
write_at(pos, buf[..n])                          // lock'siz, disk IO
lock → advance(seg, n) → unlock
n < len  ⇒  segment qisqargan, so'rov to'xtatiladi
```

Bu protokol to'g'ri ishlashi uchun **invariant** kerak: `min_split ≥ 4 × MAX_WRITE`. Bo'linish `mid ≥ cursor + 2·MAX_WRITE` nuqtada bo'ladi, yozilayotgan bo'lak esa `≤ MAX_WRITE`. Demak yozilayotgan bayt hech qachon yangi segment hududiga tushmaydi (GENETIC_CODE.md, G-03).

## 5. Davom ettirish (resume)

- `.mjfg.meta` ichida: `url`, `final_url`, `size`, `etag`, `last_modified` va segmentlar jadvali (`start`, `end`, `cursor`) saqlanadi.
- Fayl har ~1 sekundda va yakunda **atomik** yoziladi (`.tmp` → `rename`).
- Qayta ishga tushganda yangi probe qilinadi va `MetaFile::matches` tekshiriladi:
  - hajm, ETag va Last-Modified mos bo'lsa → jadval tiklanadi va egalari tozalanadi;
  - mos kelmasa → `.part` o'chirilib, yuklash boshidan boshlanadi.
- Server Range'ni qo'llamasa, bitta oqim rejimi ishlatiladi va resume imkonsiz bo'ladi.

## 6. Xatolar va qayta urinish

| Holat | Xatti-harakat |
|---|---|
| Ulanish uzildi yoki timeout | O'sib boruvchi kutish: 500 ms, 1 s, 2 s, 4 s, 8 s (maksimal). Oldinga siljish bo'lsa hisoblagich nollanadi. |
| `max_retries` tugadi | Segment bo'shatiladi, worker xato qaytaradi, meta saqlanadi va yuklash `Failed` bo'ladi. ▶ bosilsa davom etadi. |
| HTTP ≠ 206 (Range so'rovida) | `BadStatus`, so'ng qayta urinish |
| Pauza (`CancellationToken`) | Barcha worker'lar to'xtaydi, meta saqlanadi, holat `Paused` bo'ladi |

## 7. Holatlar mashinasi

```text
 Queued ──pump──► Downloading ──ok──► Completed
   ▲                 │  │
   │ resume          │  └──err──► Failed ──resume──► Queued
   └──── Paused ◄────┘ pause
Dastur qayta ochilganda: Downloading/Queued → Paused
```

## 8. Saqlash

```sql
jobs(id TEXT PK, created_at INTEGER, data TEXT /* JobInfo JSON */)
settings(key TEXT PK, value TEXT /* JSON */)
PRAGMA user_version = 1;  -- sxema versiyasi
```

Ma'lumotlar bazasi `%APPDATA%\MJ_Fast_Get_DM\mjfg.sqlite` faylida, WAL rejimida ishlaydi.

## 9. Xavfsizlik modeli

| Tahdid | Himoya |
|---|---|
| Boshqa sayt yoki dastur yuklash qo'shishga urinadi | Native host faqat `allowed_origins` dagi kengaytma ID'sini qabul qiladi. IPC faqat `127.0.0.1` da va 256-bit tasodifiy token bilan ishlaydi. |
| `file://` yoki `javascript:` URL | Kengaytma, host va dvigatel — uchala qatlamda ham faqat http/https qabul qilinadi |
| Path traversal (`../../x`) | `filename::sanitize`: ajratuvchilar `_` ga almashadi, `..` taqiqlanadi, Windows band nomlari tuzatiladi |
| Katta xabar orqali DoS | Native xabar ≤ 1 MB, IPC qatori ≤ 64 KB |
| XSS (zararli fayl nomi) | UI faqat `textContent` ishlatadi, qat'iy CSP o'rnatilgan |
| Sirlar repoda | `.gitignore`, `scripts/check-secrets.sh`, gitleaks (CI), pre-commit hook |
| Ortiqcha ruxsatlar | Tauri capability faqat `core:default`. Plaginlar JS'ga ochilmagan, Rust orqali chaqiriladi. |

## 10. Obuna tizimi (v0.2)

```text
admin/ (Tauri)          server/ (axum + bot)              app/ (mijoz)
  core.rs ──────────┐     http.rs ─┐                        license.rs
  store.rs (SQLite) │     bot.rs ──┼─► service.rs ─► db.rs   ├─ evaluate() — sof holat mantig'i
  sync.rs ──HTTP────┼────► admin API│   (yagona qoidalar)    ├─ activate/refresh/deactivate
                    │     telegram.rs (Bot API)              └─ state.apply_limits() → dvigatel
                    └──── crates/license (key, lease, plan, trust, vault, device) ◄─ hammasi
```

| Modul | Fayl | Vazifasi |
|---|---|---|
| Kalit | `crates/license/src/key.rs` | 32 baytli payload + Ed25519, Base32 matn, toleranslik bilan o'qish |
| Lease | `crates/license/src/lease.rs` | Server imzolagan, qurilmaga bog'langan ruxsatnoma |
| Tariflar | `crates/license/src/plan.rs` | `Limits`, `PlanTemplate`, `FREE_LIMITS`, standart tariflar |
| Ishonch | `crates/license/src/trust.rs` | Ishonchli ochiq kalitlar (bir nechtasi — rotation uchun) |
| Vault | `crates/license/src/vault.rs` | Argon2id → ChaCha20-Poly1305 |
| Qurilma | `crates/license/src/device.rs` | SHA-256(tuz + mashina ID) |
| Oflayn kalit | `crates/license/src/devkey.rs` | `MJFG2`: 40 bayt payload (+ qurilma izi) + Ed25519, alohida imzo domeni; `DeviceId` (`MJ-XXXX-XXXX-XXXX-XXXX-CC`) |
| Bot boshqaruvchisi | `server/src/botctl.rs` | Bot tokenini shifrlab saqlash, `getMe` bilan tekshirish, botni issiq ishga tushirish/almashtirish/to'xtatish, server yoqilganda qayta urinish |
| Xizmat | `server/src/service.rs` | activate, validate, issue, import, revoke — HTTP va bot uchun **bir xil** |
| HTTP | `server/src/http.rs` | Marshrutlar, xato kodlari, rate limit, admin auth |
| Bot | `server/src/bot.rs` | Buyruqlar, buyurtmalar, tasdiqlash; `TelegramApi` trait (testda mock); `run_jobs` fon vazifalari |
| Sozlamalar | `server/src/settings.rs` | To'lov kartalari, admin aloqalari (Telegram/telefon), izoh va qo'shimcha adminlar (bazada, `kv`), `.env` standart. Bot va HTTP **bir xil** nusxani ishlatadi. Ro'yxatlar saqlashdan oldin to'liq tekshiriladi |
| Admin yadrosi | `admin/src-tauri/src/core.rs` | Vault sessiyasi, kalit generatsiyasi, sinxronlash |
| Mijoz | `app/src-tauri/src/license.rs` | Aktivatsiya, heartbeat, holatni hisoblash |

**Aktivatsiya oqimi:**
1. Mijoz kalitni kiritadi. `LicenseKey::canonical` matnni tozalaydi, so'ng `POST /activate` yuboriladi.
2. Server imzoni `issuer_keys` yoki `server_keys` bilan tekshiradi. Kalit bazada bo'lmasa, uni avtomatik ro'yxatga oladi (oflayn kalit).
3. Revoked va expired holatlari tekshiriladi. Keyin `register_device` **bitta tranzaksiyada** limitni tekshiradi va qurilmani yozadi.
4. Server `Lease { device_hash, limits, lease_expires = min(now+7d, license_expires) }` ni imzolaydi.
5. Mijoz lease'ni o'zining trust store'i va qurilma xeshi bilan tekshiradi, so'ng `license.json` ga yozadi va `apply_limits()` ni chaqiradi.

**Cheklovlarni qo'llash:**
- `AppState::apply_limits()` `min(foydalanuvchi sozlamasi, tarif limiti)` ni dvigatelga beradi. Foydalanuvchi sozlamasi o'zgarmaydi.
- IPC server brauzerdan kelgan yuklashni `browser_integration` bo'lmasa rad etadi.

**Sinxronlash (admin → server):**
1. Tariflar yuboriladi (`PUT /plans`).
2. Yuborilmagan oflayn kalitlar import qilinadi.
3. `dirty` bekor qilish/tiklashlar yuboriladi.
4. `GET /keys` → `apply_remote` orqali qurilmalar va server holati olinadi, bot chiqargan kalitlar ham qo'shiladi.

Qarama-qarshilik bo'lsa, yuborilmagan lokal o'zgarish (`dirty`) ustun turadi.

**Oflayn kalit (`MJFG2`, tariflar `off_month`, `off_3month`, `off_year`, `off_lifetime`):**
1. Mijoz dasturda 🔑 Obuna → **Qurilma ID** ni ko'radi (yoki "Telegram bot orqali olish" havolasi `?start=d_<ID>` uni botga o'zi uzatadi).
2. Admin panel → **💻 Oflayn kalit** (yoki bot: buyurtma → chek → tasdiq; `/issue <tg_id> <tarif> <qurilma_ID>`): ID CRC bilan tekshiriladi, kalit issuer kaliti bilan imzolanadi.
3. Mijoz kalitni joylaydi. `evaluate_device`: imzo (`trust.issuer_keys` yoki `server_keys`) → qurilma → muddat. Server ham, lease ham kerak emas.
   Faqat oflayn build: trust'da faqat `issuer_public_keys` bo'lsa yetadi (`TrustStore::offline_ready`); onlayn faollashtirish (`is_configured`) server kalitini talab qiladi (G-34).
4. Cheklov: serversiz bekor qilib bo'lmaydi (serverda `revoked` belgisi saqlanadi, mijoz uni tekshirmaydi); Windows qayta o'rnatilsa Qurilma ID o'zgaradi va yangi kalit kerak.

**Bot tokeni (admin panel → Server):** `POST /admin/v1/bot/start {token}` → `BotController::apply_token`: shakl tekshiruvi → `getMe` → shifrlab `kv` ga yozish → eski pollingni to'xtatib yangisini ishga tushirish. `GET /admin/v1/bot` holat (tokensiz), `POST /admin/v1/bot/stop`, `DELETE /admin/v1/bot/token`. Ustuvorlik: panel tokeni → `TELEGRAM_BOT_TOKEN`.

**Buyurtma oqimi (bot va admin panel uchun yagona):**
1. Mijoz botda tarif tanlaydi → `orders` da `pending`, `receipt_at = NULL`. Adminlarga tugmasiz xabar ("chek kutilmoqda").
2. Mijoz rasm yuboradi → `set_order_receipt`; adminlarga chek va ✅/❌ tugmalari.
3. Qaror (bot tugmasi yoki `POST /admin/v1/orders/{id}/approve|reject`) → `LicenseService::decide_order`: chek bo'lmasa tasdiqlash rad etiladi; tasdiqlansa kalit chiqariladi va buyurtmaga bog'lanadi (xato bo'lsa `reopen_order`).
4. Mijozga xabar `Bot::deliver_order_notice` orqali yuboriladi. `mark_order_notified` faqat birinchi chaqiruvda `true` qaytaradi, shuning uchun qaror botda ham, panelda ham qabul qilinsa xabar **bir marta** boradi. Panel qarorini `run_jobs` (≤ 15 s) yetkazadi.

**Fon vazifalari (`bot::run_jobs` → `Bot::tick`):** yetkazilmagan qarorlar; yangi qurilmalar (`devices_since` + `kv` watermark va `devn:` belgisi); muddat eslatmalari (`rem3:`, `rem0:` belgilari). Birinchi ishga tushishda watermark hozirgi vaqtga qo'yiladi, shuning uchun mavjud qurilmalar haqida xabar bormaydi.

### Yig'ish va sinash avtomatlashtirilishi

`YIGISH_VA_SINASH.bat` → `scripts/mjfg-setup.ps1` (PowerShell 5.1+, faqat ASCII, CRLF).

| Menyu | Vazifasi |
|---|---|
| 2 sinov muhiti | server + `admin_cli` yig'ish → vault (`init`) → `server trust` → trust bilan mijoz yig'ish → server ishga tushirish → demo mijoz/kalit → oynalar |
| 3 sinov | 13 ta API tekshiruvi (aktivatsiya, `device_limit`, `bad_key`, admin 401/200, `issue`, `revoked`) |
| 5 production | haqiqiy `config/license-trust.json` va `https://` server manzili bilan `--release`, `dist/release/` + SHA-256 |
| 9 brauzer | `installer/install-native-host.ps1` ni build qilingan `mjfg-native-host.exe` yo'li bilan chaqiradi |

**Invariantlar:**
- Sinov sirlari (parol, token, vault, baza) faqat `.devdata/` da; sinov EXE'lari `dist/test/` da. Ikkalasi `.gitignore` da.
- Sinov build'ida `config/license-trust.json` vaqtincha almashtiriladi va `finally` blokida **asl baytlariga** qaytariladi (sinov kalitlari commit'ga tushmasligi uchun).
- Sinov paneli `MJFG_ADMIN_DATA_DIR=.devdata/admin` bilan ishga tushadi; haqiqiy `%APPDATA%\MJ_Fast_Get_Admin` ga tegmaydi.
- Server `dist/test/` dan ishga tushadi (cargo `target/` dagi faylni qulflab qo'ymasligi uchun).
- Muhit o'zgaruvchilari (token, parol) faqat kerakli jarayon uchun o'rnatiladi va keyin tiklanadi.

## 11. Kengaytirish nuqtalari (roadmap)

| Imkoniyat | Qayerga qo'shiladi |
|---|---|
| Rejalashtiruvchi ("tunda yukla") | `manager.rs`: `JobInfo.scheduled_at` va `pump()` dagi shart |
| HLS/DASH (m3u8) | Yangi `engine/src/hls.rs`: playlist tahlili, segmentlarni ketma-ket yuklash, ffmpeg bilan birlashtirish |
| Clipboard monitor | `app`: `tauri-plugin-clipboard-manager` |
| Firefox | `extension/manifest.firefox.json` va `browser_specific_settings` |
| Avto-yangilanish | `tauri-plugin-updater` (.env.example'dagi imzo kalitlari) |
| To'lov tizimi (Click/Payme API) | `server/src/payments.rs`: webhook → `decide_order` + `issue` (hozir admin chekni qo'lda tasdiqlaydi) |
| Muddat tugashidan oldin eslatma | `bot.rs`: kunlik vazifa, `expires_at - 3 kun` bo'lgan kalitlar egalariga xabar |
| Hash tekshiruvi | `Downloader::run` yakunida SHA-256 va foydalanuvchi bergan qiymat bilan solishtirish |

## 12. O'zgarishlar tarixi

| Sana | O'zgarish | Muallif |
|---|---|---|
| 2026-12-11 | v0.1.0: dvigatel, ilova, kengaytma, CI | MJ |
| 2026-12-15 | v0.2.0: obuna tizimi (license crate, server + bot, admin panel, mijoz integratsiyasi) | MJ |
| 2026-12-16 | Oflayn kalit `MJFG2` (oy / 3 oy / yil / umrbod), bot tokenini paneldan shifrlab saqlash va issiq ishga tushirish, `server/deploy/DEPLOY_VPS.md` | MJ |
| 2026-12-15 | Yig'ish va sinash vositasi (`YIGISH_VA_SINASH.bat`), `MJFG_ADMIN_DATA_DIR`, amaliy yo'riqnomalar | MJ |
