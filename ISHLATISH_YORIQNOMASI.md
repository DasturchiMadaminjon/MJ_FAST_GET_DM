# 🧭 Ishlatish yo'riqnomasi: birinchi yuklashdan brauzer integratsiyasigacha

Bu yo'riqnoma **dasturni amalda ishlatish** haqida. To'liq interfeys tavsifi: [YORIQNOMA.md](YORIQNOMA.md). Obuna va kalitlar: [OBUNA_YORIQNOMASI.md](OBUNA_YORIQNOMASI.md).

## Qisqa javoblar

**1. Google'da (Chrome'da) yuklash havolasini bossam, dastur o'zi yuklaydimi?**
**Hozircha yo'q.** Chrome faylni o'zi yuklayveradi. Dastur brauzerdagi yuklashni ushlashi uchun **uchta shart** bir vaqtda bajarilgan bo'lishi kerak:

| # | Shart | Qanday qilinadi |
|---|---|---|
| 1 | **Brauzer ko'prigi** ro'yxatdan o'tgan | `YIGISH_VA_SINASH.bat` → **9** |
| 2 | **Kengaytma** Chrome'ga qo'shilgan | Chrome → `chrome://extensions` → **Load unpacked** → `extension` papkasi ([3.2-bo'lim](#32-yoqish-bir-martalik)) |
| 3 | **Obuna faol** (sinov, Pro va h.k.) | Dastur → **🔑 Obuna** → kalit. **`BEPUL` rejimda brauzer integratsiyasi yopiq**: bu tarif cheklovi |

Uchalasi bajarilgach, kengaytma ro'yxatdagi fayllarni (`zip`, `rar`, `exe`, `mp4`, `pdf`, …) yoki 2 MB dan katta fayllarni o'zi ushlab dasturga uzatadi. Dastur yopiq bo'lsa, o'zi ochiladi.

**2. Dasturga havolani yozsam, nomini kiritmasam, nimani yuklaydi?**
**Havoladagi faylni yuklaydi**, nomini esa o'zi aniqlaydi: avval serverning `Content-Disposition` sarlavhasidan, bo'lmasa havolaning oxirgi bo'lagidan, u ham bo'lmasa `download.bin` deb nomlaydi. Papka kiritilmasa, Windows'ning **Yuklashlar** (Downloads) papkasiga saqlaydi. Aniq qoidalar: [2-bo'lim](#2-fayl-nomi-bosh-qolsa-nima-boladi).

> ⚠️ Havola faylga emas, **veb-sahifaga** olib borsa (masalan `https://google.com/search?q=...` yoki YouTube sahifasi), dastur o'sha sahifaning HTML kodini yuklab, fayl qilib saqlaydi. Dastur YouTube kabi saytlardan video "ajratib olmaydi": u faqat **to'g'ridan-to'g'ri fayl havolalari** bilan ishlaydi.

---

## 1. Birinchi yuklash (qo'lda)

1. Dasturni oching. Eng oson yo'l: `YIGISH_VA_SINASH.bat` → **4**, yoki `dist\test\MJ_Fast_Get_DM.exe`, yoki `dist\release\MJ_Fast_Get_DM.exe`.
2. Yuqoridagi **＋ Qo'shish** tugmasini bosing (yoki `Ctrl+N`). Buferda havola bo'lsa, u avtomatik qo'yiladi.
3. **URL manzil** maydoniga to'g'ridan-to'g'ri fayl havolasini joylang, masalan `https://example.com/fayl.zip`.
4. **Fayl nomi** (ixtiyoriy) va **Saqlash papkasi** (bo'sh qoldirsangiz, standart papka) ni o'zgartirish mumkin.
5. **Yuklashni boshlash** → jadvalda yuklash paydo bo'ladi, pastda **segmentlar xaritasi** ko'rinadi.

Dastur havola faylni qismlarga bo'lib, bir necha ulanish bilan parallel yuklaydi. Pauza, davom ettirish va o'chirish tugmalari yuqorida. Dastur yoki kompyuter o'chib qolsa, yuklash qolgan joyidan davom etadi (server buni qo'llasa).

Faqat `http://` va `https://` havolalar qabul qilinadi.

> 💡 **Tezlik:** havolaga qarab 8–16 ulanishgacha oshiring (⚙ Sozlamalar → *Ulanishlar (har bir fayl)*). **BEPUL** rejimda cheklov 2 ulanish va 1 parallel yuklash. Pro tarifda 32 ulanish va 16 parallel yuklash.

---

## 2. Fayl nomi bo'sh qolsa nima bo'ladi

Nom quyidagi **tartibda** aniqlanadi (birinchi topilgani olinadi):

| Tartib | Manba |
|---|---|
| 1 | Siz **qo'lda yozgan nom** (server nomi e'tiborga olinmaydi) |
| 2 | Serverning `Content-Disposition: attachment; filename=…` sarlavhasi |
| 3 | **Yakuniy** havolaning oxirgi bo'lagi (yo'naltirishlardan keyin; `?…` va `#…` tashlanadi) |
| 4 | Hech biri bo'lmasa: **`download.bin`** |

**Misollar** (nom maydoni bo'sh):

| Havola | Server sarlavhasi | Natija |
|---|---|---|
| `https://site.uz/files/setup.zip` | yo'q | `setup.zip` |
| `https://site.uz/get?id=5` | `filename="hisobot.pdf"` | `hisobot.pdf` |
| `https://cdn.uz/a/My%20Video.mp4?token=abc` | yo'q | `My Video.mp4` |
| `https://site.uz/download` | yo'q | `download` (kengaytmasiz) |
| `https://site.uz/` yoki `https://site.uz` | yo'q | `download.bin` |

**Qo'shimcha qoidalar:**
- Nom **xavfsiz holga keltiriladi**: `\ / : * ? " < > |` belgilari `_` ga almashtiriladi, Windows'ning band nomlari (`CON`, `NUL`, …) oldiga `_` qo'shiladi, uzunlik 200 belgigacha qisqartiriladi. Qo'lda yozgan nomga ham shu qoida qo'llanadi.
- Papkada **shunday nomli fayl bor bo'lsa**, mavjudi ustiga yozilmaydi: yangisi `fayl (1).zip`, `fayl (2).zip` … bo'lib saqlanadi.
- Yuklash vaqtida fayl `….mjfg.part` nomi bilan turadi va tugagach asl nomga o'zgaradi.
- Kengaytmasiz nom (`download`) chiqsa, faylni yuklab bo'lgach turini bilgan holda **qo'lda** qayta nomlang (masalan `.pdf`) yoki keyingi safar **Fayl nomi** maydoniga to'liq nom yozing.

**Papka:** **Saqlash papkasi** bo'sh qolsa, ⚙ Sozlamalardagi *Standart yuklash papkasi* ishlatiladi. Standart qiymat: Windows'ning **Yuklashlar** papkasi.

---

## 3. Brauzerdan avtomatik yuklash (Chrome, Edge, Brave)

### 3.1. Qanday ishlaydi

```text
Chrome'da havolani bosasiz
   └─> kengaytma yuklashni ushlaydi (Chrome'nikini bekor qiladi)
         └─> ko'prik (mjfg-native-host.exe) ──> MJ Fast Get DM  ──> yuklaydi
               (dastur yopiq bo'lsa, ko'prik uni o'zi ochadi)
```

Cookie va `Referer` ham uzatiladi, shuning uchun saytga kirgan holda beriladigan havolalar ham ishlaydi. Dastur javob bermasa, kengaytma yuklashni **Chrome'ning o'ziga qaytaradi**, hech narsa yo'qolmaydi (ikonkada qizil `!` chiqadi).

### 3.2. Yoqish (bir martalik)

1. **Ko'prikni ro'yxatdan o'tkazing.** Eng oson yo'l: dasturda **🔑 Obuna → 🌐 Brauzerni ulash** (tugma obuna faol bo'lganda yonadi; dastur ko'prikni o'z yonidan topadi; papkani ko'chirsangiz, qayta bosing).
   Dasturchi uchun muqobil: `YIGISH_VA_SINASH.bat` → **9**. Skript `mjfg-native-host.exe` ni Chrome, Edge va Brave uchun ro'yxatdan o'tkazadi (administrator huquqi shart emas) va 2-qadamga o'tishni so'raydi.
2. **Kengaytmani qo'shing:**
   1. Chrome manzil qatoriga `chrome://extensions` yozing.
   2. O'ng yuqorida **Developer mode** (Dasturchi rejimi) ni yoqing.
   3. **Load unpacked** (Paketsiz yuklash) → loyihadagi **`extension`** papkasini tanlang.
   4. Kengaytma ro'yxatda **MJ Fast Get DM** nomi bilan paydo bo'ladi.
3. **Obunani faollashtiring:** dasturda **🔑 Obuna** → kalit → **Faollashtirish** (sinov muhitida demo kalit `.devdata\SINOV_MALUMOTLARI.txt` da). Nishon `BEPUL` dan `PRO …` ga o'zgargach, brauzer integratsiyasi yoqiladi.
4. **Tekshiring:** Chrome toolbar'idagi kengaytma ikonkasini bosing. Yuqorida **"✓ Dastur bilan aloqa bor"** yozuvi chiqishi kerak. **"✗ Dastur topilmadi"** chiqsa, 1-qadamni (ko'prik) takrorlang.
5. Chrome'ni **bir marta to'liq yoping va qayta oching**.

> Kengaytma ID'si loyihada **qat'iy** (`cikgjbnlmhfejcbaaapbhdcknmocfhba`), shuning uchun ko'prik uni avtomatik taniydi, hech narsani qo'lda kiritish shart emas.

### 3.3. Sinab ko'rish

1. Chrome'da biror faylni yuklab ko'ring, masalan 5 MB dan katta `.zip` yoki `.pdf` havolasi.
2. MJ Fast Get DM oynasida yuklash **o'zi paydo bo'ladi**, Chrome'ning pastki yuklash paneli esa chiqmaydi.
3. Oyna yopiq bo'lsa ham, u o'zi ochiladi (1–2 soniya).

### 3.4. Qaysi yuklashlar ushlanadi

Kengaytma yuklashni ushlaydi, agar:
- fayl kengaytmasi ro'yxatda bo'lsa: `zip rar 7z tar gz xz bz2 iso exe msi apk dmg deb rpm mp4 mkv avi mov webm flv wmv m4v mp3 flac wav aac m4a ogg pdf epub djvu torrent bin img`, **yoki**
- fayl hajmi **2 MB** dan katta bo'lsa (hajm ma'lum bo'lsa).

Sozlamalarni kengaytma ikonkasidagi oynada o'zgartirish mumkin: *Yuklashlarni ushlab olish* (yoqish/o'chirish) va *Minimal hajm (MB)*.

**Har qanday havola uchun:** havola yoki video ustida **o'ng tugma → "MJ Fast Get bilan yuklash"**. Bunda kengaytma va hajm tekshirilmaydi.

### 3.5. Nima ushlanmaydi

| Holat | Sabab |
|---|---|
| `blob:` va `data:` havolalar | Bular brauzer ichidagi vaqtinchalik havolalar; Chrome o'zi yuklaydi |
| Kichik (2 MB dan kam) va ro'yxatda yo'q kengaytmali fayllar | Ataylab: kichik fayllar uchun dasturni ochish shart emas |
| YouTube, Instagram kabi **oqim (stream) saytlari** | Dastur faqat to'g'ridan-to'g'ri fayl havolalarini yuklaydi. HLS/m3u8 kelgusi rejada |
| **Firefox** | Hozircha faqat Chrome, Edge, Brave |
| `BEPUL` rejim | Brauzer integratsiyasi yopiq. Chrome o'zi yuklaydi va kengaytmada `!` chiqadi |

### 3.6. Ishlamasa

| Belgi | Sabab va yechim |
|---|---|
| Chrome o'zi yuklayapti, kengaytma ikonkasida `!` | Obuna `BEPUL` yoki muddati tugagan: dasturda **🔑 Obuna** ni tekshiring |
| Kengaytma oynasida "✗ Dastur topilmadi" | Ko'prik ro'yxatdan o'tmagan: menyu **9** ni qayta bajaring, Chrome'ni qayta oching |
| Menyu **9** "topilmadi" deydi | Avval menyu **2** (sinov) yoki **5** (production) bilan yig'ing |
| Kengaytma qo'shilmadi (Load unpacked xato) | `extension` papkasini tanlayapsizmi (ichida `manifest.json` bor)? |
| Dastur ochiladi, lekin yuklash qo'shilmaydi | Dastur bitta nusxada ishlaydi: eski oyna ochiq turgan bo'lishi mumkin. Barcha oynalarni yoping va qayta urining |
| Ko'prik yo'li o'zgardi (papka ko'chirildi) | Menyu **9** ni qayta bajaring: yo'l yangilanadi |

---

## 4. Kundalik ish

| Nima qilmoqchisiz | Qanday |
|---|---|
| Yuklashni to'xtatish va davom ettirish | Jadvalda yuklashni tanlab, yuqoridagi ⏸ Pauza / ▶ Davom tugmalari |
| Hammasini to'xtatish yoki davom ettirish | Yuqori paneldagi ⏸⏸ / ▶▶ tugmalari yoki tray menyusi (*Hammasini pauza*, *Hammasini davom ettirish*) |
| Tezlikni cheklash | ⚙ Sozlamalar → *Tezlik limiti, KB/s* (0 = cheklovsiz) |
| Papkani o'zgartirish | ⚙ Sozlamalar → *Standart yuklash papkasi* |
| Dastur oynasini yopib yuklashni davom ettirish | ⚙ Sozlamalarda *Yopganda tray'ga yashirish* yoqilgan bo'lsa (standart: yoqilgan), oynani yopganda dastur **tray**ga (soat yonidagi ikonka) o'tadi va yuklash davom etadi. Butunlay chiqish: tray ikonkasi → *Chiqish* |
| Obunani tekshirish | **🔑 Obuna** → holat, muddat, tarif |
| Buyruq qatori | `mjfg-cli <URL> [-o PAPKA] [-c ULANISHLAR] [-l KB/s] [-n NOM]` |

Ma'lumotlar bazasi va sozlamalar `%APPDATA%\MJ_Fast_Get_DM\` papkasida. Yuklangan fayllar esa tanlangan papkada.

---

## 5. Ko'p beriladigan savollar

**Havola "HTTP 403" beryapti.**
Havola muddati tugagan yoki saytga kirishni talab qiladi. Faylni brauzer orqali yuklang (kengaytma cookie'larni uzatadi) yoki o'ng tugma → *MJ Fast Get bilan yuklash*.

**Nega yuklangan fayl `download.bin` deb nomlandi?**
Server nom bermagan va havolada ham nom yo'q edi. Keyingi safar **Fayl nomi** maydoniga to'liq nom yozing yoki yuklab bo'lgach qayta nomlang.

**Yuklash "Davom ettirish: yo'q" deb turibdi.**
Server qismlab yuklashni qo'llamaydi, shuning uchun fayl bitta oqimda yuklanadi va pauzadan keyin boshidan boshlanadi.

**Chrome yuklashlarini umuman ushlamasin.**
Kengaytma ikonkasi → *Yuklashlarni ushlab olish* belgisini o'chiring. O'ng tugma menyusi baribir ishlayveradi.

**Kengaytmani olib tashlamoqchiman.**
Chrome → `chrome://extensions` → kengaytma → **Remove**. Ko'prikni olib tashlash uchun `installer\uninstall-native-host.ps1` ni ishga tushiring.
