# 🔐 Xavfsizlik siyosati

## Zaiflik haqida xabar berish

Zaiflikni **ochiq issue sifatida yozmang**. GitHub'da **Security → Report a vulnerability**
(private advisory) orqali yuboring. 72 soat ichida javob beriladi.

## Qo'llab-quvvatlanadigan versiyalar

| Versiya | Xavfsizlik yangilanishlari |
|---|---|
| 0.1.x | ✅ |

## Loyihadagi himoya choralari

- Faqat `http`/`https`. `file:` va `javascript:` kabi sxemalar uch qatlamda bloklanadi.
- Fayl nomlari tozalanadi: path traversal yo'q, Windows band nomlari tuzatiladi, mavjud fayl ustidan yozilmaydi.
- IPC faqat `127.0.0.1` da ishlaydi. Har ishga tushishda 256-bit tasodifiy token yaratiladi va doimiy vaqtda solishtiriladi.
- Native host faqat `allowed_origins` dagi kengaytmani qabul qiladi. Xabar hajmi ≤ 1 MB.
- UI'da qat'iy CSP o'rnatilgan va faqat `textContent` ishlatiladi. Tauri ruxsatlari minimal (`core:default`).
- TLS `rustls` orqali (OpenSSL'ga bog'liqlik yo'q). Sertifikatlar tekshiruvi o'chirilmaydi.
- Telemetriya va analitika yo'q.

## Obuna tizimi kalitlari

| Fayl | Nima | Qayerda | Agar oshkor bo'lsa |
|---|---|---|---|
| `vault.json` | Admin panel issuer kaliti (master parol bilan **shifrlangan**) | `%APPDATA%\MJ_Fast_Get_Admin` | Parol ham ma'lum bo'lsa — soxta kalit yasash mumkin. Yangi vault yarating, eski ochiq kalitni `MJFG_ISSUER_PUBKEYS` dan olib tashlang. |
| `server_key.b64` | Server shaxsiy kaliti (**shifrlanmagan**, 0600 huquq bilan) | serverning `data/` papkasi | Soxta lease yasash mumkin. Yangi kalit yarating, trust faylini yangilang va mijozni qayta tarqating. |
| `MJFG_ADMIN_TOKEN` | Admin API tokeni | server `.env`, admin panel vault | Darhol almashtiring (`openssl rand -hex 32`) va serverni qayta ishga tushiring. |
| `TELEGRAM_BOT_TOKEN` | Bot tokeni | server `.env` | @BotFather → `/revoke` |

Bu fayllarning hech biri git'ga tushmaydi (`.gitignore`). Ularning **zaxira nusxasini** shifrlangan holda, alohida joyda saqlang.

## Sirlar bilan ishlash

1. Hech qanday sir (token, parol, `.pfx`, shaxsiy kalit) repoga **commit qilinmaydi**. `.gitignore` buni oldini oladi.
2. Lokal sirlar `.env` da saqlanadi (`.env.example` dan nusxa oling).
3. CI uchun sirlar faqat **GitHub → Settings → Secrets and variables → Actions** da saqlanadi.
4. Tekshiruv: `./scripts/check-secrets.sh` (lokal), gitleaks (CI), `git config core.hooksPath .githooks` (pre-commit).
5. Sir tasodifan push qilinsa: **darhol bekor qiling yoki almashtiring** (rotate), keyin tarixdan tozalang (`git filter-repo`). Faqat tarixni tozalashning o'zi yetarli emas.

`extension/manifest.json` dagi `key` maydoni **ochiq kalit** (public key) — u sir emas.

## Relizlarni imzolash (tavsiya)

Ommaga tarqatishdan oldin `.exe`/`.msi` ni kod imzosi sertifikati bilan imzolang
(OV yoki EV, masalan SignPath, Certum yoki DigiCert). Sertifikatni GitHub Secrets'ga
base64 ko'rinishida saqlang va `tauri.conf.json → bundle.windows.certificateThumbprint`
yoki `signCommand` orqali ulang.
