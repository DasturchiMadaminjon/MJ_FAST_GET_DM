# config/

## license-trust.json

Mijoz dasturi (MJ Fast Get DM) **kompilyatsiya paytida** shu fayldagi ochiq kalitlarni
o'z ichiga oladi va faqat ular bilan imzolangan kalit va lease'larga ishonadi.

```json
{
  "issuer_public_keys": ["<admin panel ochiq kaliti>"],
  "server_public_keys": ["<server ochiq kaliti>"]
}
```

To'ldirish tartibi (batafsil: `OBUNA_TIZIMI.md`):
1. Admin panel → **Sozlamalar** → ochiq kalitni nusxalang → `issuer_public_keys`.
2. Serverda `mjfg-license-server trust` → chiqgan JSON'ni shu faylga qo'ying.
3. Mijoz dasturini qayta yig'ing.

Bu faylda faqat **ochiq** kalitlar saqlanadi, sir emas — git'ga commit qilish mumkin.
