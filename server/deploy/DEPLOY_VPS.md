# Serverni VPS ga ko'chirish (24/7 + `https://` domen)

> **Holat:** bu qo'llanma yozilgan, lekin **haqiqiy VPS da sinalmagan**. Mantiq (server, bot,
> token shifrlash) testlardan o'tgan; VPS, DNS va sertifikat bosqichlarini birinchi
> o'rnatishda o'zingiz tekshirasiz (3-bo'limdagi tekshiruv ro'yxati).

## 0. Nima qayerga qo'yiladi

| Nima | Qayerda ishlaydi | Fayl |
|---|---|---|
| **Litsenziya serveri + Telegram bot** | **Linux VPS** (24/7) | `mjfg-license-server` (Linux binar) + `.env` |
| HTTPS (domen) | VPS da Caddy | `Caddyfile` / `Caddyfile.systemd` |
| **Admin panel** (`.exe`) | **Sizning Windows kompyuteringiz** (VPS ga qo'yilmaydi) | `MJ_Fast_Get_Admin.exe` |
| **Mijoz dasturi** (`.exe`) | Mijozning kompyuteri | `dist\release\...` |

Windows `.exe` Linux VPS da **ishlamaydi**. VPS uchun Linux binar kerak: reliz
(`mjfg-license-server-linux-x64.tar.gz`) yoki VPS da `cargo build --release -p mjfg-license-server`.
AWS/boshqa VPS farqi yo'q: Ubuntu 22.04/24.04, 1 vCPU, 512 MB–1 GB RAM yetadi.

## 1. Oldindan tayyorlang

1. **Domen** va DNS `A` yozuvi → VPS ning IP si (masalan `license.sizning-domen.uz`).
2. VPS da **80 va 443** portlari ochiq (AWS: Security Group; boshqa joylarda: firewall).
3. `MJFG_ADMIN_TOKEN` yarating (kamida 24 belgi): `openssl rand -hex 32`
4. Admin panel ochiq kaliti: Admin panel → Sozlamalar → "Ochiq kalitni nusxalash" (`MJFG_ISSUER_PUBKEYS`).
5. Bot tokeni — **`.env` ga yozish shart emas**: uni admin paneldan kiritasiz (5-bo'lim).

## 2-variant A: Docker (eng oson)

```bash
# VPS da (Ubuntu):
curl -fsSL https://get.docker.com | sudo sh
git clone https://github.com/DasturchiMadaminjon/MJ_FAST_GET_DM.git
cd MJ_FAST_GET_DM/server
cp .env.example .env && nano .env        # MJFG_ADMIN_TOKEN, MJFG_ISSUER_PUBKEYS, TELEGRAM_ADMIN_IDS
cd deploy && nano Caddyfile              # license.example.uz -> sizning domen
sudo docker compose up -d --build        # birinchi build 10-20 daqiqa olishi mumkin
sudo docker compose logs -f license
```

## 2-variant B: systemd + tayyor Linux binar

```bash
# VPS da:
sudo apt update && sudo apt install -y caddy
mkdir /tmp/mjfg && cd /tmp/mjfg
# GitHub Releases dan mjfg-license-server-linux-x64.tar.gz ni yuklab oling, so'ng:
tar -xzf mjfg-license-server-linux-x64.tar.gz
sudo useradd --system --home /opt/mjfg mjfg
sudo mkdir -p /opt/mjfg/data
sudo cp mjfg-license-server /opt/mjfg/ && sudo chmod 755 /opt/mjfg/mjfg-license-server
cp .env.example .env && nano .env
#   MJFG_BIND=127.0.0.1:8080      <- Caddy ortida
#   MJFG_TRUST_PROXY=true
#   MJFG_ADMIN_TOKEN=...  MJFG_ISSUER_PUBKEYS=...  TELEGRAM_ADMIN_IDS=...
sudo cp .env /opt/mjfg/.env && sudo chmod 600 /opt/mjfg/.env
sudo chown -R mjfg /opt/mjfg
sudo cp mjfg-license.service /etc/systemd/system/
sudo cp Caddyfile.systemd /etc/caddy/Caddyfile && sudo nano /etc/caddy/Caddyfile   # domen
sudo systemctl daemon-reload
sudo systemctl enable --now mjfg-license
sudo systemctl reload caddy
journalctl -u mjfg-license -f
```

Reliz hali yo'q bo'lsa: VPS da `curl https://sh.rustup.rs -sSf | sh`, repo ni klonlang,
`cargo build --release -p mjfg-license-server` va `target/release/mjfg-license-server` ni
`/opt/mjfg/` ga ko'chiring.

## 3. Tekshiruv ro'yxati (birinchi marta)

```bash
curl https://license.sizning-domen.uz/api/v1/health      # {"ok":true,...}
curl -s -o /dev/null -w "%{http_code}\n" https://license.sizning-domen.uz/admin/v1/stats   # 401 bo'lishi kerak (tokensiz)
curl https://license.sizning-domen.uz/api/v1/trust       # server ochiq kaliti
```

- `health` ishlamasa: DNS hali yetib kelmagan, 80/443 yopiq yoki Caddy xatosi (`journalctl -u caddy`).
- `stats` 401 bermasa — admin API himoyasi o'chiq: `MJFG_ADMIN_TOKEN` ni tekshiring.

## 4. Admin panel va mijoz dasturini yangi serverga ulash

1. **Admin panel → 🌐 Server:** manzil `https://license.sizning-domen.uz`, token = `MJFG_ADMIN_TOKEN`
   → "Ulanishni tekshirish".
2. **Mijoz dasturini qayta yig'ing** (server manzili EXE ichiga yoziladi):
   `config/license-trust.json` ni production kalitlar bilan to'ldiring (issuer = admin panel ochiq kaliti,
   server = `/api/v1/trust` dagi kalit), so'ng `YIGISH_VA_SINASH.bat` → **5 (production yig'ish)**
   va `MJFG_LICENSE_SERVER=https://license.sizning-domen.uz`, `MJFG_BOT_URL=https://t.me/<bot_nomi>`.
3. Sinov (`127.0.0.1:8090`) EXE larini mijozlarga bermang.

## 5. Botni ishga tushirish (token paneldan)

1. Telegram → `@BotFather` → `/newbot` (yoki mavjud bot → `/mybots` → API Token).
2. **Admin panel → 🌐 Server → "Telegram bot — ishga tushirish"** → tokenni joylang →
   **💾 Saqlash va botni ishga tushirish**.
3. Server tokenni `getMe` bilan tekshiradi, **shifrlab** saqlaydi va botni qayta ishga tushirmasdan yoqadi.
   Holat: `ISHLAYAPTI @bot_nomi`. Token qayta ko'rsatilmaydi.
4. Token almashtirish uchun yangisini joylab, o'sha tugmani bosing. To'xtatish va o'chirish tugmalari bor.

Qoidalar:
- **Bitta token — bitta server.** Lokal kompyuterdagi sinov serveri va VPS bir xil token bilan
  bir vaqtda ishlasa, Telegram `409 Conflict` beradi. VPS ga o'tgach kompyuterdagi serverni to'xtating.
- Token chatga/ekranga tushib qolsa: BotFather → `/revoke`, so'ng yangisini panelga kiriting.
- Ustuvorlik: panelda saqlangan token → `.env` dagi `TELEGRAM_BOT_TOKEN`.
- Shifrlash kaliti `data/server_key.b64` dan hosil bo'ladi: **`data/` ni to'liq zaxiralang** (baza
  yolg'iz o'zi tokenni ochmaydi, lekin kalit fayli yo'qolsa token ham, mijozlar lease'lari ham yo'qoladi).

## 6. Zaxira va yangilash

```bash
# zaxira (Docker'siz):
sudo tar -czf mjfg-backup-$(date +%F).tar.gz -C /opt/mjfg data
# yangilash: yangi binarni /opt/mjfg/ ga qo'yib
sudo systemctl restart mjfg-license
```
Docker: `docker compose pull && docker compose up -d --build`; ma'lumotlar `license-data` volume da qoladi.

**Hech qachon** `data/` yoki `.env` ni git ga qo'shmang va sirlarni chatga yubormang.
