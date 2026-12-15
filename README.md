<p align="center">
  <img src="assets/logo/logo-full.png" alt="MJ Fast Get DM" width="620" />
</p>

<p align="center">
  <b>Tezkor, segmentli va davom ettiriladigan yuklab olish menejeri</b><br/>
  Rust + Tauri 2 · Windows / Linux / macOS · MIT
</p>

---

## ✨ Xususiyatlar

| | |
|---|---|
| ⚡ **Dinamik segmentatsiya** | Fayl 8 tagacha (sozlanadi: 1–32) ulanish bilan parallel yuklanadi. Bo'sh qolgan ulanish eng katta qolgan bo'lakni teng ikkiga bo'lib oladi, shuning uchun sekin ulanish butun yuklashni ushlab turmaydi. |
| ⏯ **Pauza / davom ettirish** | Holat `.mjfg.meta` faylda saqlanadi. Dastur yopilsa yoki kompyuter o'chsa ham yuklash qolgan joyidan davom etadi. |
| 🛡 **Fayl yaxlitligi** | Server faylni o'zgartirgan bo'lsa (ETag yoki Last-Modified boshqacha), yuklash boshidan boshlanadi va buzilgan "aralash" fayl hosil bo'lmaydi. |
| 🔁 **Avtomatik qayta urinish** | Ulanish uzilsa, 250 ms dan 8 s gacha o'sib boruvchi kutish bilan qayta uladi. Oldinga siljish bo'lsa, urinishlar hisobi nollanadi. |
| 🚦 **Tezlik cheklovi** | Token bucket usulida, barcha yuklashlar uchun umumiy limit. Ish davomida ham o'zgartirish mumkin. |
| 📋 **Navbat** | Bir vaqtda nechta yuklash ishlashini belgilash (1–16) va kategoriyalar: Video, Audio, Arxiv, Dastur, Hujjat. |
| 🌐 **Brauzer integratsiyasi** | Chrome, Edge va Brave uchun MV3 kengaytmasi: yuklashni ushlab oladi, cookie va referer'ni dasturga uzatadi, o'ng tugma menyusiga "MJ Fast Get bilan yuklash" qo'shadi. |
| 🗺 **Segmentlar xaritasi** | Har bir ulanish qayerni yuklayotganini jonli ko'rsatadi. |
| 🧰 **CLI** | `mjfg-cli` orqali dvigatelni UI'siz ishlatish mumkin. |
| 🔑 **Obuna tizimi** | Ed25519 imzoli kalitlar (har bir mijoz va tarif uchun alohida), serverda real aktivatsiya va qurilma limiti, 7 kunlik oflayn ishlash. Sotish Telegram bot orqali ham, oflayn admin panel (EXE) orqali ham mumkin. Batafsil: [OBUNA_TIZIMI.md](OBUNA_TIZIMI.md) |
| 🔐 **Xavfsizlik** | Faqat `http`/`https`. Fayl nomlari tozalanadi (`..`, `CON`, `\/:*?` va h.k.). IPC faqat `127.0.0.1` va tasodifiy token orqali ishlaydi. Kodda hech qanday sir saqlanmaydi. |

<p align="center">
  <img src="docs/screenshots/main-downloading.png" alt="Yuklash jarayoni" width="860" />
</p>
<p align="center">
  <img src="docs/screenshots/admin-dashboard.png" alt="Admin panel" width="420" />
  <img src="docs/screenshots/client-license-active.png" alt="Obuna faol" width="420" />
</p>

## 🚀 Tezkor boshlash

```bash
git clone https://github.com/DasturchiMadaminjon/MJ_Fast_Get_DM.git
cd MJ_Fast_Get_DM
cargo test --workspace                         # 115 ta test
cargo install tauri-cli --version "^2" --locked
cd app/src-tauri && cargo tauri dev            # dasturni ishga tushirish
```

Windows o'rnatuvchisini (`.exe` va `.msi`) yig'ish:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-windows.ps1
```

Noldan bosqichma-bosqich qo'llanma: **[ISHGA_TUSHIRISH.md](ISHGA_TUSHIRISH.md)**

## 📚 Hujjatlar

| Fayl | Mazmuni |
|---|---|
| [OBUNA_TIZIMI.md](OBUNA_TIZIMI.md) | **Obuna tizimi:** server, Telegram bot, admin panel, kalitlar, sozlash |
| [ISHGA_TUSHIRISH.md](ISHGA_TUSHIRISH.md) | Noldan ishga tushirish, yig'ish va GitHub'ga xavfsiz yuklash |
| [YORIQNOMA.md](YORIQNOMA.md) | Foydalanuvchi qo'llanmasi (dastur va kengaytma) |
| [INSTRUCTIONS.md](INSTRUCTIONS.md) | Developer instructions (English) |
| [ARCHITECTURE.md](ARCHITECTURE.md) | Tuzilma va ishlash mexanizmlari |
| [GENETIC_CODE.md](GENETIC_CODE.md) | Loyihaning "genetik kodi": o'zgarmas qoidalar, invariantlar, protokollar |
| [REQUIREMENTS.txt](REQUIREMENTS.txt) | Tizim talablari va bog'liqliklar |
| [SECURITY.md](SECURITY.md) | Xavfsizlik siyosati |
| [CHANGELOG.md](CHANGELOG.md) | O'zgarishlar tarixi |

## 🗂 Tuzilma

```
MJ_Fast_Get_DM/
├── crates/
│   ├── engine/        # Yuklash dvigateli (probe, segmenter, worker, rate limiter, meta, manager) + CLI
│   ├── storage/       # SQLite: tarix va sozlamalar
│   ├── native_host/   # Brauzer ↔ dastur ko'prigi (Native Messaging) + IPC protokoli
│   └── license/       # Obuna yadrosi: imzoli kalitlar, lease, tariflar, vault
├── server/            # Litsenziya serveri + Telegram bot (+ Docker, Caddy, systemd)
├── admin/             # Oflayn admin panel (Tauri EXE)
├── config/            # license-trust.json — mijozga joylanadigan ochiq kalitlar
├── app/
│   ├── src-tauri/     # Tauri desktop ilova (buyruqlar, IPC server, tray)
│   └── ui/            # Interfeys (HTML/CSS/JS, build talab qilmaydi)
├── extension/         # Chrome/Edge MV3 kengaytmasi
├── installer/         # Native host o'rnatish skriptlari, NSIS hook'lari
├── scripts/           # build, dev, check, sirlar skaneri
├── assets/logo/       # Logotip (SVG + PNG)
└── .github/workflows/ # CI (test, lint, gitleaks) va Release (Windows installer)
```

## 🧪 Testlar

```bash
cargo test --workspace          # unit + integratsion (lokal HTTP server bilan)
./scripts/check.sh              # format + clippy + test + sirlar skani
```

Integratsion testlar quyidagilarni tekshiradi: SHA-256 mosligi, Range'siz server, uzilgan ulanishlar, pauza va davom ettirish (qayta yuklamasdan), server faylni o'zgartirganda qayta boshlash, menejer navbati.

## ⚖️ Huquqiy eslatma

MJ Fast Get DM mustaqil loyiha. Unda boshqa dasturlarning kodi, nomi yoki dizayni ishlatilmagan. DRM bilan himoyalangan kontentni yuklashni qo'llab-quvvatlamaydi. Faqat yuklash huquqingiz bor fayllarni yuklang.

## 📄 Litsenziya

[MIT](LICENSE) © 2026 Madaminjon (MJ)
