# 🔑 Obuna tizimi: ishga tushirish, sinash va boshqarish yo'riqnomasi

Bu yo'riqnoma **amaliy qadamlar** haqida: `YIGISH_VA_SINASH.bat` bilan hammasini yig'ib sinash, **admin panel** va **Telegram bot** orqali obunani boshqarish, mijozda faollashtirish. Tizim qanday ishlashi (kalit formati, lease, xavfsizlik) [OBUNA_TIZIMI.md](OBUNA_TIZIMI.md) da yozilgan.

| Men nima qilmoqchiman? | Qayerga qarayman |
|---|---|
| Hammasini o'z kompyuterimda sinab ko'rish | [1-bo'lim](#1-sinov-muhiti-bir-bosishda) |
| Admin panel bilan kalit yaratish va boshqarish | [3-bo'lim](#3-admin-panel-orqali-boshqarish) |
| Telegram bot ochish va sinash | [4-bo'lim](#4-telegram-bot) |
| Mijozda obunani faollashtirish | [5-bo'lim](#5-mijozda-faollashtirish) |
| Haqiqiy mijozlarga tarqatish | [6-bo'lim](#6-production-haqiqiy-ishga-tushirish) |
| Biror narsa ishlamayapti | [8-bo'lim](#8-muammolar-va-yechimlar) |

---

## 0. Tayyorgarlik (bir marta)

1. **Rust** va **Visual Studio Build Tools** ("Desktop development with C++") o'rnatilgan bo'lishi kerak. Qadamlari: [ISHGA_TUSHIRISH.md](ISHGA_TUSHIRISH.md).
2. Loyiha papkasi (`Cargo.toml` turgan joy) ichida `YIGISH_VA_SINASH.bat` ni ikki marta bosing. Menyu ochiladi:

```text
   1  Muhitni tekshirish
   2  SINOV MUHITINI TAYYORLASH (yig'ish + sozlash + server + oynalar)
   3  Obuna zanjirini avtomatik sinash (server API)
   4  Sinov muhitini ishga tushirish (server + admin panel + mijoz)
   5  PRODUCTION yig'ish (tarqatish uchun, haqiqiy kalitlar bilan)
   6  Barcha testlar (cargo test)
   7  Sinov serverini to'xtatish
   8  Sinov ma'lumotlarini tozalash
   9  Brauzer integratsiyasini o'rnatish (Chrome/Edge yuklashlarini ushlash)
   0  Chiqish
```

3. Avval **1** ni tanlang: Rust, C++ Build Tools va WebView2 mavjudligini tekshiradi. `[!!]` bilan boshlangan qatorlar bo'lsa, ularni bajaring.

> Menyu **9** brauzer ko'prigini o'rnatadi (Chrome'dagi yuklashlarni dasturga yo'naltirish uchun): [ISHLATISH_YORIQNOMASI.md](ISHLATISH_YORIQNOMASI.md#3-brauzerdan-avtomatik-yuklash-chrome-edge-brave).

> Menyusiz ishga tushirish ham mumkin: `YIGISH_VA_SINASH.bat 2`, `YIGISH_VA_SINASH.bat 3` va hokazo. Qo'shimcha kalitlar: `-NoGui` (oynalarni ochmaydi), `-SkipTests` (production'da testlarni o'tkazib yuboradi), `-Yes` (savollarsiz). Tezroq (lekin sekin ishlaydigan) debug build uchun: `set MJFG_PROFILE=debug`.

---

## 1. Sinov muhiti: bir bosishda

**2** ni tanlang. Skript o'zi bajaradi (birinchi marta 10–25 daqiqa, asosan kompilyatsiya):

| # | Nima bo'ladi |
|---|---|
| 1–2 | Litsenziya serveri va admin yadrosi (`admin_cli`) yig'iladi |
| 3 | Admin **vault** yaratiladi: tasodifiy master parol va imzolash kaliti |
| 4 | Telegram bot tokenini so'raydi. **Ixtiyoriy**, Enter bossangiz bot o'chiq turadi |
| 5 | Server o'z kalitini yaratadi, ikkala ochiq kalit "ishonchli kalitlar" ro'yxatiga olinadi |
| 6 | **Mijoz dasturi shu kalitlar bilan yig'iladi**, admin panel ham yig'iladi |
| 7 | Server alohida oynada ishga tushadi (`http://127.0.0.1:8090`) |
| 8 | Admin panel serverga ulanadi, demo mijoz va **demo kalit** yaratiladi |
| 9 | Admin panel va mijoz oynalari ochiladi |

Oxirida skript **master parol** va **demo kalitni** ekranga chiqaradi. Ular `.devdata\SINOV_MALUMOTLARI.txt` fayliga ham yoziladi.

**Nimalar qayerda:**

| Papka | Mazmuni | Git'ga |
|---|---|---|
| `dist\test\` | Sinov EXE'lari: `MJ_Fast_Get_DM.exe`, `MJ_Fast_Get_Admin.exe`, server, `admin_cli` | tushmaydi |
| `.devdata\` | Sinov vaulti, bazasi, parol va tokenlar | tushmaydi |
| `config\license-trust.json` | **O'zgarmaydi.** Skript uni vaqtincha almashtirib, yig'ishdan keyin aynan asl holiga qaytaradi | o'zgarmaydi |

> ⚠️ `dist\test\` dagi mijoz faqat **sinov** kalitlariga ishonadi. Uni boshqa odamlarga tarqatmang. Tarqatish uchun 5-menyu (6-bo'lim).

### Sinov muhitini qo'lda tekshirish (5 daqiqa)

1. **Mijoz** (`MJ Fast Get DM`) yuqori o'ngda `Obuna  BEPUL` tugmasini bosing → oynaga **demo kalitni** joylang → **Faollashtirish**.
   ✅ Nishon `BEPUL` dan `PRO — 1 OY` ga o'zgaradi.
2. **Admin panel**: skript chiqargan master parolni kiriting → **🔑 Kalitlar**. Demo kalit qatorida `💻 1` (bitta qurilma) ko'rinadi.
3. Admin panelda shu qatorda **Bekor** → pastdagi **⟳ Sinxronlash**.
4. Mijozda **Obuna → ⟳ Tekshirish**. ✅ Nishon `BEKOR` ga o'tadi va brauzer integratsiyasi yopiladi.
5. Admin panelda **Tiklash** → **⟳ Sinxronlash** → mijozda **⟳ Tekshirish**. ✅ Yana `PRO — 1 OY`.

Admin parolini unutsangiz, `.devdata\SINOV_MALUMOTLARI.txt` ni oching.

---

## 2. Avtomatik sinov (menyu 3)

Oyna ochmasdan, server API va admin yadrosini tekshiradi. Har safar yangi mijoz va yangi kalit yaratadi, shuning uchun istalgancha takrorlash mumkin:

| # | Tekshiruv | Kutilgan natija |
|---|---|---|
| 1 | Admin yadrosi `MJFG1-…` kalit yaratdi | ✓ |
| 2 | Server `health` | 200 |
| 3 | Qurilma A aktivatsiyasi | lease qaytadi |
| 4 | Shu qurilma qayta aktivatsiyasi | ruxsat |
| 5 | Qurilma B (1 qurilmali tarif) | rad: `device_limit` |
| 6 | Heartbeat (`validate`) | yangi lease |
| 7 | Bitta belgisi o'zgartirilgan **soxta kalit** | rad: `bad_key` |
| 8 | Admin API tokensiz | 401 |
| 9 | Admin API token bilan | 200 |
| 10 | Server/bot kaliti chiqarish (`issue`) | ✓ |
| 11 | Shu kalit bilan aktivatsiya | lease qaytadi |
| 12 | Admin bekor qildi + sinxron → mijoz | `revoked` |
| 13 | Bekor qilingan kalit yangi qurilmada | rad: `revoked` |

Oxirida `[OK] Hammasi o'tdi: 13/13` chiqishi kerak. Biror tekshiruv `[FAIL]` bo'lsa, server oynasidagi loglarni ko'ring.

---

## 3. Admin panel orqali boshqarish

Admin panel **oflayn** ishlaydi: internet kerak emas, kalitlar lokal imzolanadi. Internet kerak bo'lgandagina (**⟳ Sinxronlash**) serverga ulanadi.

> Sinov muhitida panel `.devdata\admin\` dagi vaultni ochadi. Haqiqiy ishda `MJ_Fast_Get_Admin.exe` ni oddiy ishga tushirasiz: u `%APPDATA%\MJ_Fast_Get_Admin\` ni ishlatadi va **sinov bilan aralashmaydi**.

### 3.1. Chap menyu

| Bo'lim | Vazifasi |
|---|---|
| 📊 **Boshqaruv** | Faol/jami kalitlar, qurilmalar, sinxronlanmaganlar; tezkor tugmalar |
| 👥 **Mijozlar** | Mijozlar ro'yxati: ism, telefon, Telegram ID, kalitlar soni |
| 🔑 **Kalitlar** | Barcha kalitlar, filtrlar, bekor qilish, qurilmalar |
| 📦 **Tariflar** | Obuna turlari va ularning cheklovlari |
| 🌐 **Server** | Server manzili va admin token |
| ⚙ **Sozlamalar** | Ochiq kalit, parolni almashtirish, CSV eksport, zaxira nusxa |
| ⟳ **Sinxronlash** | Serverga yuborish va undan olish |
| 🔒 **Qulflash** | Panelni qulflaydi (qayta ochish uchun master parol kerak) |

### 3.2. Yangi mijozga kalit berish

1. **👥 Mijozlar → ＋ Mijoz**: ism (majburiy), telefon, **Telegram ID** (ixtiyoriy), izoh → **Saqlash**.
   Telegram ID kiritilsa, mijoz kalitlarini botda `/kalitlarim` bilan ko'ra oladi.
2. **🔑 Kalitlar → ＋ Kalit** (yoki Boshqaruv → **＋ Kalit yaratish**).
3. Oynada **mijoz** va **tarifni** tanlang. Kerak bo'lsa **muddat (kun)** va **sonini** kiriting.
   Muddat bo'sh qolsa, tarif muddati olinadi. **Izoh** maydoniga to'lov raqamini yozish qulay (masalan `Click #1234`).
4. **🔑 Yaratish** → "Kalitlar tayyor" oynasi → **Hammasini nusxalash**.
5. Kalitni mijozga yuboring (Telegram, SMS va h.k.).

**Har bir mijoz va tarif uchun alohida kalit** yaratiladi. Bitta mijozga bir nechta kalit kerak bo'lsa (masalan 3 kompyuter uchun), **Soni** maydoniga raqam yozing.

### 3.3. Kalitlar bo'limi

Filtrlar: mijoz bo'yicha, holat bo'yicha (*Faol / Muddati tugagan / Bekor qilingan / Sinxronlanmagan*), qidiruv (`key_id` yoki izoh bo'yicha).

| Tugma | Vazifasi |
|---|---|
| 📋 | Kalitni nusxalaydi |
| 💻 N | Qurilmalar ro'yxati (N = faollashtirilgan qurilmalar soni). Oynada har qurilma yonida **Bo'shatish** tugmasi bor |
| **Bekor** | Kalitni bekor qiladi (qaytarilgan to'lov, qoidabuzarlik) |
| **Tiklash** | Bekor qilingan kalitni qaytaradi |

"Manba" ustunidagi belgilar: `✓` sinxronlangan, `⬆ yuborilmagan` serverga hali yuborilmagan, `⬆ o'zgargan` bekor/tiklash serverga hali yetmagan, `🤖 bot/server` kalit bot yoki server orqali chiqarilgan.

### 3.4. Tariflar

**📦 Tariflar → ＋ Tarif** yoki mavjudini tahrirlang: ID, kod (`a-z`, `0-9`, `_`), muddat (0 = umrbod), narx, maksimal qurilma, ulanishlar soni (1–32), parallel yuklash (1–16), brauzer integratsiyasi, **Sotuvda** (botda ko'rinadimi).

> Tarifni o'zgartirsangiz, **faqat yangi** kalitlarga ta'sir qiladi. Cheklovlar kalit ichiga imzo bilan yozilgan, shuning uchun eski kalitlar o'zgarmaydi. **⟳ Sinxronlash** tarif o'zgarishini serverga va botga yetkazadi.

### 3.4.1. Buyurtmalar

**🧾 Buyurtmalar** bot orqali kelgan buyurtmalar jadvali: mijoz, Telegram, tarif, narx, chek kelgan sana, holat. **✅ Tasdiqlash** faqat chek kelgan buyurtmada yoqiladi. Tasdiqlansa kalit yaratiladi va mijozga botda o'zi yuboriladi. **❌ Rad** mijozga xabar yuboradi. Bu bo'lim serverga ulanishni talab qiladi (3.5).

### 3.5. Serverga ulash

**🌐 Server**: manzilni (`https://license.sizning-domen.uz`) va admin tokenni (serverdagi `MJFG_ADMIN_TOKEN`) kiriting → **Saqlash** → **Ulanishni tekshirish**. Token master parol bilan shifrlanib saqlanadi. Sinov muhitida bu avtomatik sozlangan.

**🤖 Bot sozlamalari** (shu sahifaning pastida). Quyidagi jadvallardagi har bir amal (qo'shish, tahrirlash, ko'rinishni o'zgartirish, o'chirish) **darhol** serverga yoziladi va bot keyingi xabarda ishlatadi (qayta ishga tushirish kerak emas):
- **💳 To'lov kartalari**: karta raqami, egasi, nomi (Uzcard/Humo). Jadvalda: **Mijozga ko'rinadi** belgisi (o'chirmasdan vaqtincha yashirish), **Tahrirlash** (forma to'ladi, o'zgartirib saqlang), **O'chirish**. Raqam 13–19 raqamdan iborat bo'lishi va nazorat raqami (Luhn) to'g'ri bo'lishi shart: xato yozilgan raqamga mijoz pul yuborib qo'ymasligi uchun. Bir xil karta ikki marta qo'shilmaydi (eng ko'pi 10 ta). Mijoz buyurtma berganda **faqat ko'rinadigan** kartalar chiqadi.
- **📞 Admin bilan aloqa**: Telegram (`@foydalanuvchi`, `t.me/...` yoki `https://t.me/...`) yoki telefon (`+998 90 123 45 67`, `90 123 45 67`). Server o'zi to'g'ri ko'rinishga keltiradi (`https://t.me/…`, `+998901234567`). Mijoz botda `/aloqa` yozsa, buyurtma xabarida ("Savol bo'lsa") va `/yordam` da shu aloqalarni ko'radi. Tahrirlash, yashirish va o'chirish kartalardagidek.
- **Qo'shimcha izoh**: kartalar ostida ko'rinadi (masalan "Izohga buyurtma raqamini yozing"). Faol karta bo'lmasa shu matn (yoki serverdagi `MJFG_PAYMENT_INFO`) to'liq to'lov ma'lumoti bo'ladi.
- **Qo'shimcha adminlar**: Telegram ID'lar (vergul bilan). ID ni odam botga `/id` yozib bilib oladi. `.env` dagi adminlar alohida ko'rsatiladi va bu yerdan o'chirilmaydi.

### 3.6. Sinxronlash nima qiladi

**⟳ Sinxronlash** bosilganda ketma-ket:

1. tariflar serverga yuboriladi;
2. serverga hali yuborilmagan (oflayn yaratilgan) kalitlar yuboriladi;
3. bekor qilish va tiklash o'zgarishlari yuboriladi;
4. serverdan kalitlar, **qurilmalar** va bot orqali chiqarilgan kalitlar olinadi.

Ziddiyat bo'lsa (ikkala tomonda ham o'zgargan), **admin paneldagi o'zgarish ustun**. Sinxronlash ixtiyoriy: oflayn yaratilgan kalitni server mijoz uni birinchi marta faollashtirganda ham taniydi. Ammo **bekor qilish** serverga faqat sinxronlash orqali yetadi.

### 3.7. Sozlamalar

| Bo'lim | Vazifasi |
|---|---|
| Imzolash kaliti (ochiq qismi) | `MJFG_ISSUER_PUBKEYS=…` satri. Serverning sozlamasiga va trust fayliga qo'yiladi. Bu sir emas |
| Master parolni o'zgartirish | Joriy va yangi parol (kamida 8 belgi) |
| ⬇ Kalitlarni CSV'ga eksport | Hisobot uchun |
| 💾 Bazaning zaxira nusxasi | `admin.sqlite` nusxasi |

> ⚠️ `vault.json` va `admin.sqlite` fayllarining nusxasini xavfsiz joyda saqlang. Master parolni unutsangiz, imzolash kalitini tiklab bo'lmaydi.

---

## 4. Telegram bot

Bot **sotuv va avtomatik kalit berish** uchun. Admin panelsiz ham ishlaydi, lekin ikkalasi bitta serverga ulangan va kalitlar sinxronlashda birlashadi.

### 4.1. Bot yaratish (3 daqiqa)

1. Telegram'da [@BotFather](https://t.me/BotFather) ni oching → `/newbot`.
2. Bot **nomini** kiriting (masalan `MJ Fast Get DM`), so'ng **username** (oxiri `bot` bilan tugashi shart, masalan `MJFastGetBot`).
3. BotFather **tokenni** beradi: `123456789:AAH…`. U **parol kabi** sir. Hech kimga ko'rsatmang va git'ga qo'ymang.
4. Ixtiyoriy: `/setdescription`, `/setuserpic` bilan bot tavsifi va rasmini qo'ying.

**Telegram ID'ingizni** bilish uchun [@userinfobot](https://t.me/userinfobot) ga `/start` yozing. U raqamli ID beradi. Bu ID sizga admin huquqini beradi.

### 4.2. Sinov muhitiga ulash

- **Birinchi marta:** menyu **2** da "Bot tokeni" so'ralganda tokenni, so'ng Telegram ID'ni kiriting. Token yozilganda ekranda ko'rinmaydi.
- **Keyinroq qo'shish:** menyu **2** ni qayta bajaring. "Tozalab, noldan boshlaymizmi?" savoliga **N** deb javob bering: mavjud vault, mijozlar va kalitlar saqlanadi, skript tokenni so'raydi, serverni qayta ishga tushiradi va mijozni bot havolasi bilan qayta yig'adi (bu safar tez, faqat o'zgargan qismlar).
- **Avtomatik:** `TELEGRAM_BOT_TOKEN` va `TELEGRAM_ADMIN_IDS` o'zgaruvchilarini o'rnatib `YIGISH_VA_SINASH.bat 2 -Yes` ni ishga tushiring.

Server oynasida `Telegram bot ishga tushdi` yozuvi chiqishi kerak. Botga `/start` yozing.

### 4.2.1. Mijoz botga qanday ulanadi

Mijoz dasturi botga **to'g'ridan-to'g'ri ulanmaydi**. Zanjir shunday:

```text
Telegram bot  ──┐
                ├──  litsenziya serveri (bitta baza)  ←──  mijoz dasturi (kalitni faollashtiradi)
Admin panel  ───┘
```

- **Bot server ichida ishlaydi** va kalitni xuddi admin panel kabi serverning bazasiga yozadi. Mijozga kalit botdan keladi, mijoz uni **🔑 Obuna** oynasiga kiritadi va dastur **serverga** murojaat qiladi. Shuning uchun mijozga bot tokeni kerak emas.
- Mijoz oynasidagi **🤖 Telegram bot orqali olish** tugmasi faqat botning `https://t.me/<bot>` sahifasini ochadi. Bu havola mijoz **yig'ilayotganda** joylanadi (`MJFG_BOT_URL`). Menyu **2** uni tokendan o'zi aniqlaydi (Telegram'dan bot nomini so'raydi). Aniqlanmasa, tugma umumiy `t.me` ga ochiladi. Bunday holda qo'lda bering:
  ```powershell
  $env:MJFG_BOT_URL = "https://t.me/MeningBotim_bot"
  .\YIGISH_VA_SINASH.bat 2     # "noldan boshlaymizmi?" ga N
  ```
- Production'da `MJFG_BOT_URL` menyu **5** da so'raladi ([6-bo'lim](#6-production-haqiqiy-ishga-tushirish)).

> Bot Telegram serveriga **o'zi** ulanadi (long polling). Shuning uchun uy kompyuterida ham, domen va ochiq port bo'lmasa ham ishlaydi. Faqat internet kerak.

### 4.3. Sinov: mijoz bo'lib sotib olish

| Qadam | Siz | Bot |
|---|---|---|
| 1 | `/start` | Salomlashadi, tariflar tugmalarini ko'rsatadi |
| 2 | `/tariflar` → **Pro — 1 oy** tugmasi | Buyurtma ochadi: `🧾 Buyurtma #N`, to'lov yo'riqnomasi (`MJFG_PAYMENT_INFO`) |
| 3 | **Chek rasmini** yuboring (istalgan rasm) | "Chek qabul qilindi" |
| 4 | — | Adminlarga chek nusxasi va **✅ Tasdiqlash / ❌ Rad etish** tugmalari faqat **chek kelgandan keyin** boradi (chekdan oldin "⏳ Chek kutilmoqda" xabari, tugmasiz) |
| 5 | Admin ✅ bosadi (botda yoki admin panelda) | Sizga `🎉 To'lov tasdiqlandi!` va **kalit** keladi |
| 6 | Dasturda kalitni faollashtiring | [5-bo'lim](#5-mijozda-faollashtirish) |

Admin sifatida shu botning o'zida tugmani bosasiz, shuning uchun bitta akkaunt bilan ham sinab ko'rish mumkin.

> **Chek majburiy.** Chek yuborilmagan buyurtmani tasdiqlab bo'lmaydi: bot ham, admin panel ham, server ham rad etadi ("chek hali yuborilmagan"). Rad etish chek bo'lmasa ham mumkin. Boshqa yo'l bilan (naqd) to'langan bo'lsa, `/issue` yoki admin paneldan kalit bering.

**Bepul sinov:** `/sinov` bepul sinov kalitini beradi (7 kun). Har bir Telegram akkauntga **bir marta**.

**Kalitlarim:** `/kalitlarim` kalitlar, muddat va qurilmalarni ko'rsatadi. Har qurilma **nomi va qisqa ID** bilan chiqadi (masalan `DESKTOP-DHQJG5B · faea9b56a784`). Bu ID mijoz dasturidagi **Obuna** oynasida ham, admin panelda **Kalitlar → 💻** da ham bir xil ko'rinadi.

**Avtomatik xabarlar** (bot o'zi yuboradi, buyruq shart emas):

| Voqea | Kimga | Xabar |
|---|---|---|
| Panelda buyurtma tasdiqlandi/rad etildi | Mijozga | Kalit yoki rad etish xabari (≤ 15 soniyada, bir marta) |
| Kalit yangi kompyuterda faollashtirildi | Egasiga va barcha adminlarga | `💻 Yangi qurilma ulandi` + nomi va ID |
| Tugashiga 3 kun qoldi | Mijozga | Eslatma + **📦 Tariflar** tugmasi (bir marta) |
| Muddat tugadi (7 kun ichida) | Mijozga | "Muddati tugadi" + tugma (bir marta) |

Eslatma faqat botdan foydalangan (`/start` yozgan) mijozga boradi. Umrbod, bekor qilingan va 7 kundan ortiq oldin tugagan kalitlarga yuborilmaydi.

### 4.4. Bot buyruqlari

**Foydalanuvchi:**

| Buyruq | Vazifasi |
|---|---|
| `/start`, `/tariflar` | Tariflar va sotib olish tugmalari |
| `/sinov` | Bepul sinov kaliti |
| `/kalitlarim` | Kalitlar, muddat, qurilmalar |
| `/id` | Telegram ID'ni ko'rish |
| `/aloqa` | Admin bilan aloqa (Telegram havola, telefon) |
| `/yordam` | Yordam (aloqa ham chiqadi) |

**Admin** (faqat `TELEGRAM_ADMIN_IDS` dagilar):

| Buyruq | Vazifasi |
|---|---|
| `/admin` | Admin buyruqlari ro'yxati |
| `/issue <tg_id> <tarif> [kun]` | Kalit chiqarish. Masalan `/issue 123456789 pro_year`. Kalit mijozga **avtomatik yuboriladi** (mijoz botga bir marta `/start` yozgan bo'lishi kerak) |
| `/revoke <key_id> [sabab]` | Kalitni bekor qilish. Darhol kuchga kiradi |
| `/unrevoke <key_id>` | Kalitni tiklash |
| `/info <key_id>` | Kalit va qurilmalar |
| `/reset <key_id>` | Kalitga bog'langan barcha qurilmalarni bo'shatish |
| `/unbind <key_id> <qurilma_id>` | Bitta qurilmani bo'shatish. ID ning boshi (kamida 6 belgi) yetarli, `/info` da ko'rinadi |
| `/orders` | Kutilayotgan buyurtmalar. Chek bor: ✅ va ❌. Chek yo'q: faqat ❌ |
| `/pay` | Mijozlarga ko'rsatilayotgan to'lov ma'lumotini ko'rish |
| `/cards` | Kartalar ro'yxati (ID, raqam, ega, ko'rinadimi) |
| `/addcard <raqam> <ega> [\| nomi]` | Karta qo'shish. Masalan `/addcard 8600 1234 5678 9012 Ali Valiyev \| Uzcard` |
| `/editcard <id> <ega> [\| nomi]` | Karta egasi/nomini o'zgartirish (raqam o'zgarmaydi; raqamni almashtirish: `/delcard` + `/addcard`) |
| `/hidecard <id>` / `/usecard <id>` | Kartani mijozlarga yashirish / ko'rsatish |
| `/delcard <id>` | Kartani o'chirish |
| `/contacts` | Aloqalar ro'yxati |
| `/addcontact <@username \| t.me/havola \| telefon> [\| nomi]` | Aloqa qo'shish. Masalan `/addcontact @madaminjon \| Admin` |
| `/editcontact <id> <qiymat> [\| nomi]` | Aloqani o'zgartirish |
| `/hidecontact <id>` / `/usecontact <id>` / `/delcontact <id>` | Yashirish / ko'rsatish / o'chirish |
| `/setpay <matn>` | Kartalar ostidagi qo'shimcha izoh (bir necha qator mumkin). `/setpay reset` serverdagi standartga qaytaradi |
| `/admins` | Adminlar ro'yxati |
| `/addadmin <tg_id>` / `/deladmin <tg_id>` | Admin qo'shish / olib tashlash. `.env` dagi adminni olib tashlab bo'lmaydi |
| `/stats` | Statistika |
| `/plans` | Tarif kodlari (`/issue` uchun kerak) |

`key_id` 16 belgili kod: admin panelda **Kalitlar** jadvalida yoki botda `/kalitlarim`, `/info` da ko'rinadi.

### 4.5. Bot xavfsizligi

- Bot **faqat shaxsiy chatda** ishlaydi (guruhda kalit boshqalarga ko'rinib qolmasligi uchun).
- Admin buyruqlari faqat adminlarga ruxsat etilgan: `TELEGRAM_ADMIN_IDS` (`.env`) va `/addadmin` yoki admin paneldan qo'shilganlar. Yangi admin ham buyurtma xabarlarini oladi.
- Buyurtmani ikki marta tasdiqlab bo'lmaydi va chek yubormagan buyurtma tasdiqlanmaydi.
- To'lov ma'lumoti, kartalar, aloqalar va admin qo'shish/olib tashlash audit jurnaliga yoziladi. Jurnalga karta raqamining faqat oxirgi 4 raqami yoziladi.
- Admin buyurtma xabarida mijoz ismi `tg://user?id=…` havolasi: bir bosishda mijoz bilan chat ochiladi.
- To'lov matni HTML'dan tozalanadi (≤ 1000 belgi).
- Token sizib ketsa: BotFather → `/revoke` yoki `/token` bilan yangisini oling va serverda almashtiring.

---

## 5. Mijozda faollashtirish

1. `MJ Fast Get DM` → yuqori o'ngdagi **🔑 Obuna** tugmasi.
2. Kalitni joylang (`MJFG1-…`). Bo'shliq yoki qator uzilishi bo'lsa ham dastur tozalaydi.
3. **Faollashtirish**. Dastur **serverga ulanadi**, server kalitni tekshirib qurilmaga bog'laydi va imzolangan **lease** (ruxsatnoma) beradi.

| Nishon | Ma'nosi | Nima qilish kerak |
|---|---|---|
| `BEPUL` | Kalit yo'q: 2 ulanish, 1 parallel yuklash, brauzer integratsiyasi yo'q | Kalit kiriting |
| `PRO — 1 OY` va h.k. | Faol, tarif cheklovlari amalda | — |
| `OFLAYN` | Lease muddati tugagan yoki soat noto'g'ri | Internetga ulanib **⟳ Tekshirish** |
| `TUGAGAN` | Obuna muddati o'tgan | Yangi kalit sotib olish |
| `BEKOR` | Admin kalitni bekor qilgan | Admin bilan bog'lanish |

- Dastur **har 6 soatda** obunani avtomatik tekshiradi. Internet bo'lmasa, lease muddatigacha (odatda 7 kun) ishlayveradi.
- **Kompyuter almashtirilsa:** eski kompyuterda **Qurilmani bo'shatish** tugmasini bosing. Eski kompyuter yo'q bo'lsa, admin botda `/reset <key_id>` yuboradi yoki admin panelda **💻 → Bo'shatish** ni bosadi.
- Muddatni **uzaytirish** uchun yangi kalit chiqariladi (admin panel yoki `/issue`) va mijoz uni **Obuna** oynasiga joylaydi.

---

## 6. Production: haqiqiy ishga tushirish

Sinov tugagach, haqiqiy mijozlarga tarqatiladigan versiya **boshqa kalitlar** bilan yig'iladi. Sinov kalitlari ishlatilmaydi.

| # | Qadam | Qayerda |
|---|---|---|
| 1 | **Haqiqiy admin vault:** `MJ_Fast_Get_Admin.exe` ni oddiy ishga tushiring (muhit o'zgaruvchilarisiz) → **kuchli master parol** o'rnating → **⚙ Sozlamalar** dan `MJFG_ISSUER_PUBKEYS=…` ni nusxalang | Windows |
| 2 | **Server:** Linux VPS + domen. `server/.env` ga `MJFG_ADMIN_TOKEN`, `MJFG_ISSUER_PUBKEYS`, `TELEGRAM_ADMIN_IDS`, `MJFG_PAYMENT_INFO` ni yozing, `docker compose up -d --build`. **Bot tokenini `.env` ga yozish shart emas**: 5-qadamdan keyin paneldan kiritiladi | VPS. **To'liq qadamlar: [server/deploy/DEPLOY_VPS.md](server/deploy/DEPLOY_VPS.md)** |
| 3 | **Trust:** serverda `docker compose exec license mjfg-license-server trust` → chiqqan JSON ni **`config\license-trust.json`** ga qo'ying | Windows |
| 4 | **Mijozni yig'ish:** `YIGISH_VA_SINASH.bat` → **5**. Server manzili (`https://…`) va bot havolasi (`https://t.me/MeningBot`) so'raladi | Windows |
| 5 | **Admin panelni serverga ulash:** 🌐 Server bo'limi (manzil + `MJFG_ADMIN_TOKEN`) → **⟳ Sinxronlash**. Keyin shu bo'limda **Telegram bot — ishga tushirish**: tokenni joylab **💾 Saqlash va botni ishga tushirish** | Windows |
| 6 | **Tarqatish:** `dist\release\` dagi fayllar va `SHA256SUMS.txt` | — |

**5-menyu nima qiladi:** trust faylini tekshiradi (bo'sh bo'lsa ogohlantiradi va to'xtatadi), server manzili va bot havolasini formatini tekshiradi, testlarni yurgizadi, `--release` yig'adi va `dist\release\` ga nusxalab SHA-256 yozadi. `tauri-cli` o'rnatilgan bo'lsa, MSI/NSIS o'rnatuvchilarni ham yig'ishni taklif qiladi.

**GitHub orqali yig'ish:** repoda **Settings → Secrets and variables → Actions → Variables** bo'limida `MJFG_LICENSE_SERVER` va `MJFG_BOT_URL` o'zgaruvchilarini yarating. `config/license-trust.json` ni commit qilib, `git tag v0.2.0 && git push origin v0.2.0` bajaring. Reliz avtomatik yig'iladi.

> `config/license-trust.json` ichida **faqat ochiq kalitlar** bor. Uni commit qilish xavfsiz. Shaxsiy kalitlar (`vault.json`, `server_key.b64`) hech qachon repoga tushmasligi kerak (`.gitignore` ularni to'sadi).

---

## 6.1. Oflayn kalit (`MJFG2`): oylik / 3 oylik / yillik / umrbod

Bitta kompyuterga bog'langan kalit; **internet va server shart emas**. Tariflar: `Oflayn — 1 oy / 3 oy / 1 yil / umrbod` (narxlarini **Tariflar** bo'limida o'zgartiring).

| # | Qadam | Kim |
|---|---|---|
| 1 | Dasturda **🔑 Obuna** → **Qurilma ID** (`MJ-XXXX-XXXX-XXXX-XXXX-CC`) → **📋 Qurilma ID** tugmasi nusxalaydi. Yoki "🤖 Telegram bot orqali olish": ID botga o'zi uzatiladi | Mijoz |
| 2a | **Bot orqali:** oflayn tarifni tanlaydi → ID so'raladi (yoki saqlangan) → to'lov, chek → admin tasdiqlaydi → kalit botda keladi | Mijoz + admin |
| 2b | **Qo'lda:** admin panel → **💻 Oflayn kalit** → mijoz, oflayn tarif, Qurilma ID (xato bo'lsa qizil ogohlantiradi) → **Yaratish** → kalitni mijozga yuboring | Admin |
| 3 | Kalitni **Obuna** oynasiga joylab **Faollashtirish**. Internet kerak emas | Mijoz |

**Bilish kerak:**
- Kalit **faqat o'sha kompyuterda** ishlaydi. Boshqasida "Kalit yaroqsiz".
- Windows qayta o'rnatilsa yoki kompyuter almashsa Qurilma ID o'zgaradi: yangi ID bilan **yangi kalit** chiqariladi.
- Oflayn kalitni **serversiz bekor qilib bo'lmaydi** (to'lov qaytarilsa ham u muddati tugaguncha ishlaydi). Shuning uchun umrbod tarifni ehtiyotkorlik bilan bering.
- Soat orqaga surilsa, muddatli kalit "yaroqsiz" bo'ladi; umrbodga ta'sir qilmaydi.

## 6.2. Faqat oflayn versiya (server va domensiz)

Onlayn tizim tayyor bo'lmaguncha oflayn kalitni sinash yoki sotish uchun:

| # | Qadam | Qayerda |
|---|---|---|
| 1 | **Haqiqiy admin vault** yarating (`MJ_Fast_Get_Admin.exe`, yangi kuchli master parol), **Sozlamalar** dan `MJFG_ISSUER_PUBKEYS` qiymatini nusxalang. Vault va parolni **zaxiralang** | Windows |
| 2 | `config\license-trust.json`: `issuer_public_keys` = o'sha kalit, `server_public_keys` = `[]` | Windows |
| 3 | `YIGISH_VA_SINASH.bat` -> **5**: "Faqat oflayn versiyani yig'amizmi?" -> **h**. Server manzili va bot so'ralmaydi | Windows |
| 4 | `dist\release\MJ_Fast_Get_DM.exe` ni mijozga bering. U **Obuna** oynasidan Qurilma ID ni nusxalab sizga yuboradi | Mijoz |
| 5 | Admin panel -> mijoz qo'shing -> **Oflayn kalit** -> ID va tarif (sinov uchun 1 oylik) -> **Yaratish** -> kalitni mijozga yuboring | Admin |
| 6 | Mijoz kalitni **Obuna** oynasiga joylab **Faollashtirish** ni bosadi. Internet kerak emas | Mijoz |

Keyin onlayn obunaga o'tish: VPS da serverni ishga tushirib, `trust` natijasidagi server kalitini `server_public_keys` ga qo'shing va 5-menyuni qayta bajaring. Mijoz yangi EXE ni eskisining o'rniga qo'yadi: `license.json` saqlanadi, oflayn kalit qayta kiritilmaydi. Shart: **admin vaulti (issuer kaliti) o'zgarmagan** bo'lishi kerak, aks holda oldin berilgan oflayn kalitlar yaroqsiz bo'ladi.

Bu versiyada onlayn kalit (`MJFG1`) rad etiladi va Telegram bot tugmasi ko'rinmaydi.

---

## 7. Kundalik ish: qaysi holatda nima qilinadi

| Holat | Yechim |
|---|---|
| Mijoz botdan sotib oldi | Chek kelgach botda yoki panelda (**🧾 Buyurtmalar**) **✅ Tasdiqlash**. Kalit mijozga o'zi keladi |
| Karta raqami o'zgardi | **🌐 Server → 🤖 Bot sozlamalari → 💳** (yangisini qo'shing, eskisini yashiring yoki o'chiring) yoki botda `/addcard`, `/delcard` |
| Telefon yoki Telegram havola o'zgardi | **🌐 Server → 🤖 Bot sozlamalari → 📞** yoki botda `/addcontact`, `/editcontact` |
| Yangi admin qo'shish | Botda `/addadmin <tg_id>` yoki panelda **Qo'shimcha adminlar** |
| Mijoz naqd/boshqa yo'l bilan to'ladi | Admin panel → **＋ Mijoz** → **＋ Kalit** → kalitni mijozga yuboring |
| Bot orqali tez kalit berish | `/issue <tg_id> <tarif>` |
| Mijoz kalitni yo'qotdi | `/kalitlarim` (mijoz o'zi) yoki admin panelda 📋 |
| Kompyuter almashtirildi | Mijoz: **Qurilmani bo'shatish** (internet kerak). Admin: `/unbind <key_id> <qurilma_id>`, `/reset <key_id>` yoki 💻 → **Bo'shatish** |
| Pulni qaytarish / qoidabuzarlik | `/revoke <key_id> sabab` yoki **Bekor** + **⟳ Sinxronlash**. Mijoz ≤ 6 soatda bepul rejimga tushadi |
| Muddatni uzaytirish | Yangi kalit chiqaring, mijoz uni kiritadi |
| Yangi tarif qo'shish | **📦 Tariflar → ＋ Tarif** → **⟳ Sinxronlash** |
| Qancha mijoz bor | `/stats` yoki **📊 Boshqaruv** |
| Hisobot | **⚙ Sozlamalar → ⬇ CSV** |

---

## 8. Muammolar va yechimlar

**Skript (`YIGISH_VA_SINASH.bat`):**

| Belgi | Sabab va yechim |
|---|---|
| `cargo topilmadi` | Rust o'rnatilmagan yoki terminal/PyCharm qayta ochilmagan |
| `link.exe not found` (yig'ishda) | Visual Studio Build Tools ("Desktop development with C++") o'rnatilmagan |
| `Xato: parol noto'g'ri` (2- yoki 3-menyuda) | Admin vault paroli `state.json` dagidan farq qiladi. Odatda admin panelda **Sozlamalar → Master parolni o'zgartirish** bosilgan. Skript hozirgi parolni so'raydi va `state.json` ni yangilaydi. Bilmasangiz: **8** (tozalash, sinov kalitlari o'chadi), so'ng **2**. Sinov muhitida master parolni o'zgartirmang |
| `config\license-trust.json: issuer=0, server=0` va "Baribir davom etamizmi?" (5-menyu) | Bu production yig'ishi uchun ishonchli kalitlar hali kiritilmagan. Bunday mijoz hech qanday kalitni qabul qilmaydi. **N** deng va [6-bo'lim](#6-production-haqiqiy-ishga-tushirish) bo'yicha to'ldiring. Sinov uchun 2-menyu yetarli |
| `output filename collision … mjfg_admin.pdb` | Cargo ogohlantirishi (admin paketida bir xil nomli lib va bin). Zararsiz: faqat disk ma'lumotlari fayli, EXE ishiga ta'sir qilmaydi |
| `Nusxalab bo'lmadi: …exe (fayl band)` | Sinov mijozi yoki admin paneli ochiq turibdi. Yoping va qayta urining |
| Yangi mijoz oynasi ochilmadi | Eski `MJ Fast Get DM` oynasi ochiq (dastur bitta nusxada ishlaydi). Uni yoping va menyu **4** ni bajaring |
| `Server ishga tushmadi` | Server oynasidagi xabarni o'qing. Odatda 8090-port band |
| `Sinov muhiti yo'q` | Avval menyu **2** ni bajaring |
| Birinchi yig'ish juda uzoq | Normal: 10–25 daqiqa. Keyingilari ancha tez |
| Boshidan boshlamoqchiman | Menyu **8** (tozalash) → **2** |

**Obuna:**

| Belgi | Yechim |
|---|---|
| Mijozda "Obuna tizimi sozlanmagan" | Mijoz trust'siz yig'ilgan. Sinovda menyu **2** dan, haqiqiyda 3–4-qadamdan (6-bo'lim) foydalaning |
| "kalit noto'g'ri yoki soxta" | Kalit to'liq nusxalanmagan. Yoki serverdagi `MJFG_ISSUER_PUBKEYS` da admin panelning ochiq kaliti yo'q |
| "qurilmalar limiti tugagan" | Eski qurilmani bo'shating (`/reset` yoki 💻 → **Bo'shatish**) |
| "serverga ulanib bo'lmadi" | Server ishlayaptimi? Brauzerda `http://127.0.0.1:8090/api/v1/health` (sinovda) yoki `https://sizning-domen/api/v1/health` |
| Admin panel: "401" | Admin token noto'g'ri yoki serverda `MJFG_ADMIN_TOKEN` yo'q |
| Bekor qilindi, lekin mijozda hali `PRO` | Admin panelda **⟳ Sinxronlash** bosilganmi? Mijozda **⟳ Tekshirish** bosing |
| Sinovdan keyin production mijozda "OFLAYN/noto'g'ri" | `%APPDATA%\MJ_Fast_Get_DM\license.json` da eski sinov obunasi qolgan. Menyu **8** o'chirishni taklif qiladi |

**Bot:**

| Belgi | Yechim |
|---|---|
| Bot javob bermayapti | Server oynasida `Telegram bot ishga tushdi` bormi? Token to'g'rimi? Serverni qayta ishga tushiring (**7** → **4**) |
| Admin buyruqlari ishlamayapti | Sizning Telegram ID'ingiz `TELEGRAM_ADMIN_IDS` da bormi? `/id` bilan tekshiring |
| `/issue` kalitni yubormadi | Mijoz botga hali `/start` yozmagan. Kalit baribir yaratiladi: admin javobidan nusxalab o'zingiz yuboring |
| Guruhda ishlamayapti | Qasddan: bot faqat shaxsiy chatda ishlaydi |

---

## 9. Xavfsizlik qoidalari

- `.devdata\` va `dist\` papkalari `.gitignore` da. Ularni **hech qachon** repoga qo'shmang.
- Sinov master paroli va tokeni faqat sinov uchun. **Haqiqiy** vault va tokenlar uchun boshqa, kuchli qiymatlar ishlating.
- `vault.json`, `admin.sqlite` (admin) va `server_key.b64`, `data/` (server) fayllarining zaxira nusxasini alohida joyda saqlang.
- Bot tokenini chatga, skrinshotga va repoga tashlamang.
- Yuborishdan oldin: `git status` ro'yxatida `.env`, `vault.json`, `server_key`, `*.sqlite` bo'lmasligi kerak.
