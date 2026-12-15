# 🔑 Obuna tizimi

MJ Fast Get DM obuna tizimi to'rt qismdan iborat:

| Qism | Fayl / dastur | Vazifasi |
|---|---|---|
| **Yadro kutubxonasi** | `crates/license` | Kalit formati, Ed25519 imzolar, lease, tariflar, qurilma ID, vault |
| **Litsenziya serveri + Telegram bot** | `server/` → `mjfg-license-server` | Aktivatsiya, heartbeat, qurilma limiti, bekor qilish, sotuv boti |
| **Oflayn admin panel** | `admin/` → `MJ_Fast_Get_Admin.exe` | Mijozlar, tariflar, kalit yaratish (internetsiz), sinxronlash |
| **Mijoz dasturi** | `app/` → `MJ_Fast_Get_DM.exe` | Kalitni kiritish, serverda real aktivatsiya, cheklovlarni qo'llash |

<p align="center"><img src="docs/screenshots/admin-keys.png" width="800" alt="Admin panel — kalitlar"/></p>

---

## 1. Qanday ishlaydi

```text
 ┌──────────────── ADMIN PANEL (oflayn EXE) ────────────────┐
 │ Master parol → vault.json (shifrlangan ISSUER kaliti)     │
 │ Mijoz + Tarif → [imzo] → MJFG1-XXXXXXXX-… (alohida kalit) │
 └───────────────┬──────────────────────────────────────────┘
                 │ (ixtiyoriy) Sinxronlash: kalitlar, bekor qilishlar ⇄ qurilmalar, holat
 ┌───────────────▼──────────── SERVER ─────────────────────────┐
 │ SQLite: keys, devices, users, orders, plans, audit          │
 │ SERVER kaliti (server_key.b64) → lease'larni imzolaydi      │
 │ Telegram bot: /tariflar → buyurtma → chek → admin ✅ → kalit │
 └───────────────▲─────────────────────────────────────────────┘
                 │ POST /activate (kalit + qurilma)  →  imzolangan LEASE
                 │ POST /validate (har 6 soatda)     →  yangi LEASE yoki "revoked"
 ┌───────────────┴──────── MIJOZ (MJ Fast Get DM) ─────────────┐
 │ license.json: kalit + lease (faqat SHU qurilmada amal qiladi) │
 │ Internet yo'q → lease muddatigacha (7 kun) ishlaydi           │
 └──────────────────────────────────────────────────────────────┘
```

### Kalit nima?

`MJFG1-AEAYGZHL-753FTVAE-…` — **32 bayt ma'lumot + 64 bayt Ed25519 imzo** (Base32):

| Maydon | Ma'nosi |
|---|---|
| `key_id` | 16 belgili tasodifiy ochiq ID (bot, admin panel va loglarda ko'rinadi) |
| `user_id` | Mijozning Telegram ID'si (yoki admin paneldagi lokal ID) |
| `plan_id` | Tarif |
| `issued_at`, `expires_at` | Berilgan va tugash vaqti (0 = umrbod) |
| `max_devices`, `max_connections`, `max_concurrent`, `browser_integration` | Tarif cheklovlari, **imzo bilan himoyalangan** |

**Har bir mijoz va har bir tarif uchun alohida kalit** yaratiladi: `key_id` tasodifiy, mijoz va tarif kalit ichiga yozilgan. Bitta mijozga bir nechta kalit (masalan, 3 ta kompyuter uchun 3 ta 1-qurilmali kalit) yoki bitta ko'p qurilmali kalit berish mumkin.

Kalitni ikki manba imzolaydi:
- **Admin panel** (issuer kaliti) — oflayn, internetsiz;
- **Server / Telegram bot** (server kaliti) — onlayn sotuvda.

Soxta kalit yasash uchun shaxsiy kalit kerak. Kalitdagi bitta belgi o'zgartirilsa ham imzo buziladi.

### Lease nima?

Kalitning o'zi dasturni ochmaydi. Mijoz kalitni kiritganda dastur **serverga ulanadi**. Server quyidagilarni tekshiradi:
- imzo haqiqiymi;
- kalit bekor qilinmaganmi, muddati tugamaganmi;
- qurilmalar limiti to'lmaganmi.

Hammasi joyida bo'lsa, server **shu qurilmaga bog'langan** imzolangan **lease** (ruxsatnoma) qaytaradi. Uning muddati odatda 7 kun.

- Lease boshqa kompyuterga ko'chirilsa ishlamaydi (qurilma xeshi mos kelmaydi).
- `license.json` tahrirlansa ishlamaydi (imzo buziladi).
- Tizim soati orqaga surilsa, dastur internetga ulanishni talab qiladi.
- Dastur har 6 soatda lease'ni yangilaydi. Internet bo'lmasa, lease muddatigacha ishlayveradi. Muddat tugagach, dastur bepul rejimga o'tadi.

### Tariflar bo'yicha cheklovlar

| | Bepul (kalitsiz) | Sinov | Pro 1 oy | Pro 1 yil | Umrbod |
|---|---|---|---|---|---|
| Ulanishlar | 2 | 8 | 32 | 32 | 32 |
| Parallel yuklash | 1 | 3 | 16 | 16 | 16 |
| Brauzer integratsiyasi | ✗ | ✓ | ✓ | ✓ | ✓ |
| Qurilmalar | — | 1 | 1 | 2 | 3 |
| Muddat | — | 7 kun | 30 kun | 365 kun | ∞ |

Tariflarni admin panelning **Tariflar** bo'limida o'zgartirish yoki yangisini qo'shish mumkin. Sinxronlashda ular serverga va botga ham yuboriladi.

---

## 2. Birinchi sozlash (bir martalik, ~20 daqiqa)

> Tartib muhim: kalitlar 1–3-qadamlarda yaratiladi, mijoz dasturi 4-qadamda ularga "ishonadigan" qilib yig'iladi.

### 1-qadam. Admin panel — imzolash kalitini yaratish

1. `MJ_Fast_Get_Admin.exe` ni o'rnating va oching. Uni `scripts\build-admin.ps1` bilan yoki GitHub Releases'dan olasiz.
2. **Master parol** o'rnating (kamida 8 belgi).
   > ⚠️ Parol issuer kalitini shifrlaydi. **Uni unutsangiz, kalitni tiklab bo'lmaydi.** Parolni xavfsiz joyda saqlang.
3. **⚙ Sozlamalar** bo'limida `MJFG_ISSUER_PUBKEYS=…` satrini nusxalang. Bu ochiq kalit, sir emas.

### 2-qadam. Serverni ishga tushirish (VPS, Ubuntu)

Sizga kerak: VPS (1 vCPU / 512 MB yetadi), domen (masalan `license.mening-saytim.uz`) va domenning A yozuvi VPS IP'siga yo'naltirilgan bo'lishi.

**Telegram bot yaratish:**
1. [@BotFather](https://t.me/BotFather) da `/newbot` buyrug'ini yuboring, so'ng tokenni oling.
2. O'z Telegram ID'ingizni bilish uchun server ishga tushgach botga `/id` yozing. Yoki [@userinfobot](https://t.me/userinfobot) dan foydalaning.

**Docker bilan (tavsiya etiladi):**

```bash
git clone https://github.com/DasturchiMadaminjon/MJ_Fast_Get_DM.git && cd MJ_Fast_Get_DM/server
cp .env.example .env && chmod 600 .env
nano .env
```

`.env` faylida to'ldiriladigan qiymatlar:

```ini
MJFG_ADMIN_TOKEN=<openssl rand -hex 32 natijasi>
MJFG_ISSUER_PUBKEYS=<1-qadamdagi ochiq kalit>
TELEGRAM_BOT_TOKEN=<BotFather tokeni>
TELEGRAM_ADMIN_IDS=<sizning Telegram ID>
MJFG_PAYMENT_INFO=Click/Payme: +998 90 123 45 67 (Ism Familiya). Izohga buyurtma raqamini yozing.
```

Keyin:

```bash
cd deploy
nano Caddyfile                       # license.example.uz → o'z domeningiz
docker compose up -d --build
docker compose logs -f license       # "HTTP server tinglamoqda" va "Telegram bot ishga tushdi"
curl https://license.mening-saytim.uz/api/v1/health
```

Caddy HTTPS sertifikatini avtomatik oladi. Docker'siz o'rnatish uchun `server/deploy/mjfg-license.service` (systemd) faylidan foydalaning.

### 3-qadam. Mijoz uchun ishonchli kalitlarni olish

```bash
docker compose exec license mjfg-license-server trust
```

Natija `config/license-trust.json` ga qo'yiladi:

```json
{
  "issuer_public_keys": ["yoeR0Bl3Cxni…"],
  "server_public_keys": ["aZX1QXDLrGT1…"]
}
```

> ⚠️ `data/server_key.b64` (server shaxsiy kaliti) va admin panelning `vault.json` faylining **zaxira nusxasini** xavfsiz joyda saqlang. Ular yo'qolsa, yangi kalit yaratish kerak bo'ladi va mijoz dasturini qayta tarqatishga to'g'ri keladi.

### 4-qadam. Mijoz dasturini yig'ish

```powershell
$env:MJFG_LICENSE_SERVER = "https://license.mening-saytim.uz"
$env:MJFG_BOT_URL = "https://t.me/MeningBotim_bot"
powershell -ExecutionPolicy Bypass -File scripts\build-windows.ps1
```

GitHub Actions orqali yig'ish uchun repo **Settings → Secrets and variables → Actions → Variables** bo'limida `MJFG_LICENSE_SERVER` va `MJFG_BOT_URL` ni kiriting. So'ng `git tag v0.2.0 && git push origin v0.2.0`. Reliz mijoz dasturi, admin panel va Linux server arxivini o'z ichiga oladi.

### 5-qadam. Admin panelni serverga ulash

Admin panelning **🌐 Server** bo'limiga kiring:
1. Manzilni kiriting: `https://license.mening-saytim.uz`.
2. Tokenni kiriting: `.env` dagi `MJFG_ADMIN_TOKEN`. U master parol bilan shifrlanib saqlanadi.
3. **Ulanishni tekshirish** → **⟳ Sinxronlash**.

---

## 3. Kundalik ish

### A. Admin panel orqali sotish (oflayn)

1. **👥 Mijozlar** → **＋ Mijoz**: ism, telefon va Telegram ID (ixtiyoriy). Telegram ID kiritilsa, mijoz o'z kalitlarini botda `/kalitlarim` orqali ko'ra oladi.
2. **🔑 Kalit** → tarifni tanlang, kerak bo'lsa muddat va kalitlar sonini kiriting → **Yaratish**.
3. Kalitni nusxalab, mijozga yuboring.
4. Internet bo'lganda **⟳ Sinxronlash** ni bosing. Sinxronlash ixtiyoriy: server oflayn kalitni mijoz uni birinchi faollashtirganda avtomatik taniydi.

### B. Telegram bot orqali sotish (avtomatik)

```text
Mijoz: /start → 📦 Tariflar → 🛒 "Pro — 1 oy"
Bot:   🧾 Buyurtma #12 … To'lov: Click/Payme … Chekni yuboring
Mijoz: [chek rasmi]
Bot →  Admin: 🧾 Buyurtma #12 cheki — Ali (@ali, 123456789)  [✅ Tasdiqlash] [❌ Rad etish]
Admin: ✅
Bot →  Mijoz: 🎉 To'lov tasdiqlandi! Kalitingiz: MJFG1-…
```

| Foydalanuvchi buyrug'i | Vazifasi |
|---|---|
| `/start`, `/tariflar` | Tariflar va sotib olish tugmalari |
| `/sinov` | Bepul sinov kaliti (har bir Telegram akkauntga bir marta) |
| `/kalitlarim` | Kalitlar, muddat va qurilmalar |
| `/id` | Telegram ID'ni ko'rish |
| `/yordam` | Yordam |

| Admin buyrug'i | Vazifasi |
|---|---|
| `/admin` | Admin buyruqlari ro'yxati |
| `/issue <tg_id> <tarif> [kun]` | Kalit chiqarish (mijozga avtomatik yuboriladi) |
| `/revoke <key_id> [sabab]` | Kalitni bekor qilish |
| `/unrevoke <key_id>` | Kalitni tiklash |
| `/info <key_id>` | Kalit va uning qurilmalari |
| `/reset <key_id>` | Kalitga bog'langan barcha qurilmalarni bo'shatish |
| `/orders` | Kutilayotgan buyurtmalar (tugmalar bilan) |
| `/stats` | Statistika |
| `/plans` | Tarif kodlari |

Bot faqat **shaxsiy chatda** ishlaydi, chunki guruhda kalit boshqalarga ko'rinib qolishi mumkin. Admin amallari faqat `TELEGRAM_ADMIN_IDS` dagilarga ruxsat etilgan. Bitta buyurtmani ikki marta tasdiqlab bo'lmaydi.

### C. Mijoz tomonida

**MJ Fast Get DM → 🔑 Obuna** → kalitni joylang → **Faollashtirish**.

<p align="center"><img src="docs/screenshots/client-license-active.png" width="640" alt="Obuna faol"/></p>

| Holat | Belgi | Ma'nosi |
|---|---|---|
| Bepul rejim | `BEPUL` | Kalit yo'q: 2 ulanish, 1 parallel yuklash, brauzer integratsiyasi yo'q |
| Faol | `PRO — 1 OY` | Tarif cheklovlari amalda |
| Internetga ulanish kerak | `OFLAYN` | Lease muddati tugagan yoki soat noto'g'ri — internetga ulanib **⟳ Tekshirish** ni bosing |
| Muddati tugagan | `TUGAGAN` | Obunani yangilash kerak |
| Bekor qilingan | `BEKOR` | Admin kalitni bekor qilgan |

**Kompyuter almashtirildi:** eski kompyuterda **Qurilmani bo'shatish** ni bosing. Eski kompyuter yo'q bo'lsa, admin `/reset <key_id>` yuboradi yoki admin panelda 💻 → **Bo'shatish** ni bosadi.

### D. Bekor qilish (qaytarilgan to'lov, qoidabuzarlik)

- **Bot orqali:** `/revoke <key_id> sabab` — darhol kuchga kiradi.
- **Admin panel orqali:** **Bekor** → **⟳ Sinxronlash**.

Mijoz dasturi keyingi heartbeat'da (6 soat ichida yoki qayta ochilganda) bekor qilinganini bilib, bepul rejimga o'tadi. Kalitni qayta tiklash ham shu yo'l bilan ishlaydi.

---

## 4. Xavfsizlik

| Tahdid | Himoya |
|---|---|
| Soxta kalit yasash | Ed25519 imzo. Shaxsiy kalitlar faqat admin panelda (shifrlangan) va serverda saqlanadi. |
| Kalitni ko'p kompyuterda ishlatish | Server qurilmalarni sanaydi. Lease qurilma xeshiga bog'langan. |
| `license.json` ni nusxalash yoki tahrirlash | Lease imzosi va qurilma xeshi tekshiriladi |
| Soxta server ko'tarish | Mijoz faqat **o'ziga joylangan** server kaliti imzolagan lease'ga ishonadi. Reliz build'da trust faylini almashtirib bo'lmaydi. |
| Soatni orqaga surish | `last_seen` va `server_time` tekshiriladi |
| Admin panel boshqa odam qo'liga tushsa | Issuer kaliti va server tokeni Argon2id + ChaCha20-Poly1305 bilan shifrlangan. Parolsiz panel ochilmaydi. |
| Admin API'ga hujum | Bearer token (≥24 belgi) doimiy vaqtda solishtiriladi. HTTPS (Caddy) ishlatiladi. Rate limit: IP uchun daqiqasiga 30 so'rov. |
| Bot orqali kalit o'g'irlash | Bot faqat shaxsiy chatda ishlaydi, admin ID'lari ro'yxat bilan tekshiriladi, buyurtmani ikki marta tasdiqlab bo'lmaydi |
| Maxfiylik | Serverga faqat qurilma xeshi (SHA-256 + tuz) va kompyuter nomi yuboriladi. Asl mashina ID'si yuborilmaydi. |

> **Halol eslatma.** Har qanday desktop dasturni yetarli bilimga ega odam binary'ni o'zgartirib (patch) "buzishi" mumkin. Imzolar kalit yasash, kalitni ulashish va kalitni nusxalashni samarali to'xtatadi. Ammo bu tizim mahalliy kodni o'zgartirishdan **to'liq** himoya qilmaydi. Asosiy himoya: halol mijozlar uchun qulay sotuv va bekor qilish imkoniyati.

---

## 5. API (qisqacha)

```text
POST /api/v1/activate   {key, device_hash, device_name, app_version}  → {lease}
POST /api/v1/validate   {key_id, device_hash, app_version}            → {lease}
POST /api/v1/deactivate {key_id, device_hash}                         → 204
GET  /api/v1/trust | /api/v1/health

Authorization: Bearer <MJFG_ADMIN_TOKEN>
GET  /admin/v1/stats | /admin/v1/keys[?user_id=] | /admin/v1/keys/{id}
POST /admin/v1/keys/issue {user_id, plan_code, days?, note?}
POST /admin/v1/keys/import {keys:[{key, note, plan_name}]}
POST /admin/v1/keys/{id}/revoke {reason} | /unrevoke
DELETE /admin/v1/keys/{id}/devices/{device_hash}
GET|PUT /admin/v1/plans
```

Xato javobi: `{"code": "device_limit", "message": "…"}`. Kodlar: `bad_key`, `expired`, `revoked`, `device_limit`, `not_activated`, `not_found`, `rate_limited`, `unauthorized`, `bad_request`, `internal`.

---

## 6. Muammolar va yechimlar

| Belgi | Yechim |
|---|---|
| "Obuna tizimi sozlanmagan" | `config/license-trust.json` bo'sh. 3-qadamni bajarib, dasturni qayta yig'ing. |
| "kalit noto'g'ri yoki soxta" | Kalit to'liq nusxalanmagan, yoki admin panel ochiq kaliti serverning `MJFG_ISSUER_PUBKEYS` qiymatida yo'q |
| "qurilmalar limiti tugagan" | Eski qurilmani bo'shating (`/reset` yoki admin panel → 💻) |
| "serverga ulanib bo'lmadi" | Internetni, `MJFG_LICENSE_SERVER` manzilini va `curl …/api/v1/health` javobini tekshiring |
| Admin panel: "server xatosi 401" | Admin token noto'g'ri yoki serverda `MJFG_ADMIN_TOKEN` o'rnatilmagan |
| Bot javob bermayapti | `docker compose logs license` → "Telegram bot ishga tushdi" yozuvi bormi? Token to'g'rimi? |
| Master parol unutildi | Uni tiklab bo'lmaydi. Yangi vault yarating: `vault.json` ni o'chiring, yangi ochiq kalitni serverning `MJFG_ISSUER_PUBKEYS` ro'yxatiga **qo'shing** (eskisini ham qoldiring) va trust faylini yangilang. Eski kalitlar ishlashda davom etadi. |

---

## 7. Avtomatlashtirish (CLI)

Admin panel yadrosini buyruq qatoridan ham ishlatish mumkin:

```bash
cargo run -p mjfg-admin --example admin_cli -- <papka> <parol> customer "Ali Valiyev" 123456789
cargo run -p mjfg-admin --example admin_cli -- <papka> <parol> keygen 1 2 5        # mijoz 1, tarif 2, 5 ta kalit
cargo run -p mjfg-admin --example admin_cli -- <papka> <parol> sync
```

Papka Windows'da `%APPDATA%\MJ_Fast_Get_Admin`, Linux'da `~/.local/share/MJ_Fast_Get_Admin`.
