# O'zgarishlar tarixi

Format: [Keep a Changelog](https://keepachangelog.com/) · Versiyalash: [SemVer](https://semver.org/)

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
