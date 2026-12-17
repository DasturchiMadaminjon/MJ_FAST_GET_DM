# 📖 Foydalanuvchi yo'riqnomasi

> Amaliy qadamlar (birinchi yuklash, fayl nomi qoidalari, brauzerdan avtomatik yuklash): [ISHLATISH_YORIQNOMASI.md](ISHLATISH_YORIQNOMASI.md). Obuna va kalitlar: [OBUNA_YORIQNOMASI.md](OBUNA_YORIQNOMASI.md).

## Asosiy oyna

<img src="docs/screenshots/main-downloading.png" alt="Asosiy oyna" width="820" />

| Joy | Vazifasi |
|---|---|
| **Yuqori panel** | ＋ Qo'shish · ▶ Davom · ⏸ Pauza · ✕ O'chirish · Hammasini davom ettirish yoki pauza qilish · ⚙ Sozlamalar |
| **Chap panel** | Holat (Hammasi, Yuklanmoqda, Tugallanmagan, Tugallangan) va fayl turi (Video, Audio, Arxiv, Dastur, Hujjat) bo'yicha filtr. Pastda umumiy tezlik. |
| **Jadval** | Fayl nomi, hajm, jarayon, tezlik, qolgan vaqt va holat |
| **Pastki panel** | Tanlangan yuklashning tafsilotlari va **segmentlar xaritasi** |

### Segmentlar xaritasini o'qish

- 🟦 **Ko'k-moviy** — faol ulanish shu joyni hozir yuklayapti.
- 🟧 **To'q sariq** — yuklangan, lekin hozir faol bo'lmagan qism (masalan, pauzadan keyin).
- ⬛ **To'q fon** — hali yuklanmagan joy.
- 🟩 **Yashil** — fayl to'liq tayyor.

Bir ulanish o'z bo'lagini tugatsa, eng katta qolgan bo'lakni ikkiga bo'lib oladi. Shuning uchun yuklash davomida segmentlar soni oshib boradi.

## Yuklash qo'shish

**1-usul. Qo'lda.** **＋ Qo'shish** tugmasini bosing yoki `Ctrl+N`. Agar buferda havola bo'lsa, u avtomatik qo'yiladi. Fayl nomi va papkani o'zgartirish ixtiyoriy.

**2-usul. Brauzerdan avtomatik.** Kengaytma o'rnatilgan bo'lsa, brauzerda istalgan faylni yuklang, MJ Fast Get uni o'zi ushlab oladi. Qaysi fayllar ushlanadi:
- kengaytmasi ro'yxatda bo'lsa (zip, rar, iso, exe, msi, mp4, mkv, mp3, pdf va h.k.), **yoki**
- hajmi belgilangan minimaldan katta bo'lsa (standart 2 MB).

**3-usul. O'ng tugma.** Havola, video yoki rasm ustida o'ng tugmani bosing → **"MJ Fast Get bilan yuklash"**.

> Dastur yopiq bo'lsa, kengaytma uni avtomatik ishga tushiradi. Dastur ishga tushmasa, yuklash brauzerning o'ziga qaytariladi va hech narsa yo'qolmaydi (kengaytma ikonkasida qizil `!` belgisi chiqadi).

## Boshqaruv

| Amal | Tugma | Klaviatura |
|---|---|---|
| Pauza yoki davom ettirish | ⏸ yoki ▶ | `Space` |
| O'chirish | ✕ | `Delete` |
| Tayyor faylni ochish | Satrni ikki marta bosish | — |
| Papkani ochish | "Papkani ochish" | — |
| Yangi yuklash | ＋ | `Ctrl+N` |

**O'chirishda** "Tugallanmagan faylni ham o'chirish" belgilansa, `.mjfg.part` va `.mjfg.meta` fayllari ham o'chiriladi. Belgilanmasa, keyinroq shu URL'ni qayta qo'shib, davom ettirish mumkin.

## Sozlamalar (⚙)

| Sozlama | Standart | Izoh |
|---|---|---|
| Yuklash papkasi | `Downloads\MJ_Fast_Get_DM` | |
| Bir vaqtda yuklashlar | 3 | 1–16. Qolganlari navbatda kutadi. |
| Ulanishlar (har bir fayl) | 8 | 1–32. Ko'p server 8–16 dan ortig'iga ruxsat bermaydi. |
| Tezlik limiti | 0 (cheklovsiz) | KB/s. Barcha yuklashlar uchun umumiy. Darhol kuchga kiradi. |
| Yopganda tray'ga yashirish | Yoqilgan | ✕ bosilganda dastur tray'da ishlashda davom etadi |

Ulanishlar soni o'zgarsa, u **keyingi** yuklashlarga ta'sir qiladi.

## Holatlar

| Holat | Ma'nosi |
|---|---|
| Navbatda | Bo'sh o'rin kutmoqda |
| Yuklanmoqda | Faol |
| Pauza | To'xtatilgan, davom ettirish mumkin |
| Tugadi | Fayl tayyor |
| Xato | Sababi pastki panelda yoziladi. ▶ bosilsa qayta uriniladi. |

## Tray menyusi

Tray'dagi ikonkani bosing: **Ochish**, **Hammasini pauza**, **Hammasini davom ettirish**, **Chiqish**.

## 🔑 Obuna

Yuqori o'ng burchakdagi **🔑 Obuna** tugmasi yonida joriy holat ko'rsatiladi: `BEPUL`, `PRO — 1 OY`, `OFLAYN`, `TUGAGAN` yoki `BEKOR`.

1. Kalitni Telegram botdan (**🤖 Telegram bot orqali olish**) yoki sotuvchidan oling.
2. **🔑 Obuna** → kalitni maydonga joylang → **Faollashtirish**. Bu bosqichda internet kerak.
3. Dastur har 6 soatda obunani avtomatik tekshiradi. Internetsiz **7 kun** ishlaydi.

| Imkoniyat | Bepul | Obuna |
|---|---|---|
| Ulanishlar (har bir fayl) | 2 | tarifga qarab, 32 tagacha |
| Bir vaqtda yuklashlar | 1 | 16 tagacha |
| Brauzer integratsiyasi | ✗ | ✓ |

**Yangi kompyuterga o'tish:** eski kompyuterda **Qurilmani bo'shatish** ni bosing, keyin kalitni yangi kompyuterda faollashtiring.

Batafsil: [OBUNA_TIZIMI.md](OBUNA_TIZIMI.md).

## Ko'p beriladigan savollar

**Yuklash davomida kompyuter o'chib qoldi. Nima bo'ladi?**
Dasturni qayta oching, yuklash "Pauza" holatida turadi. ▶ ni bosing, qolgan joyidan davom etadi.

**"Davom ettirish: Yo'q" deb yozilgan.**
Server Range'ni qo'llamaydi. Bunday fayl faqat bitta oqimda yuklanadi va pauzadan keyin boshidan boshlanadi.

**Fayl boshidan boshlandi, nega?**
Serverdagi fayl o'zgargan (ETag yoki Last-Modified boshqacha). Eski va yangi qismlar aralashib ketmasligi uchun yuklash boshidan boshlanadi.

**Tezlik past.**
Ulanishlar sonini oshirib ko'ring (16). Ba'zi serverlar bitta IP uchun tezlikni o'zi cheklaydi, bunda ulanish sonini oshirish yordam bermaydi.

**HTTP 403 xatosi.**
Havola muddati tugagan yoki brauzer sessiyasini talab qiladi. Faylni brauzer orqali yuklang: kengaytma cookie'larni ham uzatadi.

**Ma'lumotlar qayerda saqlanadi?**
`%APPDATA%\MJ_Fast_Get_DM\mjfg.sqlite`. Aniq yo'l Sozlamalar oynasining pastida ko'rsatiladi.

**CLI bilan ishlash**

```text
mjfg-cli <URL> [-o PAPKA] [-c ULANISHLAR] [-l KB/s] [-n NOM]
```
