//! Server sozlamalari: to'lov ma'lumoti va bot adminlari.
//!
//! Qiymatlar bazada (`kv`) saqlanadi va **serverni qayta ishga tushirmasdan** admin panel
//! yoki Telegram bot orqali o'zgartiriladi. `.env` qiymatlari standart (zaxira) sifatida qoladi:
//! `.env` dagi adminlarni bot orqali o'chirib bo'lmaydi (o'zingizni bloklab qo'ymaslik uchun).

use std::sync::Arc;

use mjfg_license::api::{Contact, PaymentCard};

use crate::db::Db;
use crate::service::{ServiceError, SvcResult};

const KEY_PAYMENT: &str = "payment_info";
const KEY_ADMINS: &str = "admin_ids";
const KEY_CARDS: &str = "cards";
const KEY_CONTACTS: &str = "contacts";

/// To'lov matnining eng uzun hajmi (belgi).
pub const MAX_PAYMENT_LEN: usize = 1000;
/// Qo'shimcha adminlar soni chegarasi.
pub const MAX_EXTRA_ADMINS: usize = 20;
/// Kartalar soni chegarasi.
pub const MAX_CARDS: usize = 10;
/// Karta egasi va nomi uzunligi chegarasi (belgi).
pub const MAX_HOLDER_LEN: usize = 60;
pub const MAX_LABEL_LEN: usize = 30;
/// Aloqa ma'lumotlari soni chegarasi.
pub const MAX_CONTACTS: usize = 10;

pub struct Settings {
    db: Arc<Db>,
    env_admins: Vec<i64>,
    env_payment: String,
}

impl Settings {
    pub fn new(db: Arc<Db>, env_admins: Vec<i64>, env_payment: String) -> Self {
        Self {
            db,
            env_admins,
            env_payment,
        }
    }

    // ── to'lov ma'lumoti ──

    /// Hozirgi to'lov matni: bazadagi, bo'sh bo'lsa `.env` dagi.
    pub fn payment_info(&self) -> String {
        self.db
            .kv_get(KEY_PAYMENT)
            .ok()
            .flatten()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| self.env_payment.clone())
    }

    /// Yangi to'lov matnini saqlaydi. Bo'sh matn — `.env` dagi standartga qaytish.
    /// Boshqaruv belgilari olib tashlanadi (qator uzilishi qoladi).
    pub fn set_payment_info(&self, text: &str) -> SvcResult<String> {
        let cleaned = Self::validate_payment_info(text)?;
        self.db.kv_set(KEY_PAYMENT, &cleaned)?;
        Ok(cleaned)
    }

    /// Hech narsa yozmasdan tekshiradi va tozalaydi (bir nechta sozlamani birga
    /// atomik saqlash uchun).
    pub fn validate_payment_info(text: &str) -> SvcResult<String> {
        let cleaned: String = text
            .replace("\r\n", "\n")
            .chars()
            .filter(|c| *c == '\n' || !c.is_control())
            .collect();
        let cleaned = cleaned.trim().to_string();
        if cleaned.chars().count() > MAX_PAYMENT_LEN {
            return Err(ServiceError::BadRequest(format!(
                "to'lov matni juda uzun (eng ko'pi bilan {MAX_PAYMENT_LEN} belgi)"
            )));
        }
        Ok(cleaned)
    }

    /// Qo'lda yozilgan izoh (`.env` standartisiz); bo'sh bo'lishi mumkin.
    fn note(&self) -> String {
        self.db
            .kv_get(KEY_PAYMENT)
            .ok()
            .flatten()
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    }

    // ── to'lov kartalari ──

    pub fn cards(&self) -> Vec<PaymentCard> {
        self.db
            .kv_get(KEY_CARDS)
            .ok()
            .flatten()
            .and_then(|j| serde_json::from_str(&j).ok())
            .unwrap_or_default()
    }

    fn store_cards(&self, cards: &[PaymentCard]) -> SvcResult<()> {
        let json = serde_json::to_string(cards)
            .map_err(|e| ServiceError::BadRequest(format!("kartalarni saqlab bo'lmadi: {e}")))?;
        self.db.kv_set(KEY_CARDS, &json)?;
        Ok(())
    }

    /// Yangi karta qo'shadi (faol holatda). Raqam Luhn bilan tekshiriladi: xato yozilgan
    /// raqamga mijoz pul yuborib qo'ymasligi uchun.
    pub fn add_card(&self, number: &str, holder: &str, label: &str) -> SvcResult<PaymentCard> {
        let mut all = self.cards();
        let next = all
            .iter()
            .map(|c| c.id)
            .max()
            .unwrap_or(0)
            .max(self.card_counter())
            + 1;
        let card = Self::clean_card(&PaymentCard {
            id: next,
            label: label.into(),
            number: number.into(),
            holder: holder.into(),
            active: true,
        })?;
        all.push(card.clone());
        let all = Self::check_cards(all)?;
        self.store_cards(&all)?;
        self.db.kv_set("card_counter", &next.to_string())?;
        Ok(card)
    }

    /// Eng katta ishlatilgan karta ID'si (o'chirilgan ID qayta berilmasin).
    fn card_counter(&self) -> u32 {
        self.db
            .kv_get("card_counter")
            .ok()
            .flatten()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
    }

    /// Karta egasi va nomini o'zgartiradi (ID va raqam o'zgarmaydi; raqamni o'zgartirish
    /// uchun kartani o'chirib qayta qo'shing). Topilmasa `None`.
    pub fn update_card(
        &self,
        id: u32,
        holder: &str,
        label: &str,
    ) -> SvcResult<Option<PaymentCard>> {
        let mut all = self.cards();
        let Some(c) = all.iter_mut().find(|c| c.id == id) else {
            return Ok(None);
        };
        let upd = Self::clean_card(&PaymentCard {
            holder: holder.into(),
            label: label.into(),
            ..c.clone()
        })?;
        *c = upd.clone();
        self.store_cards(&all)?;
        Ok(Some(upd))
    }

    /// Kartani o'chiradi. Topilmasa `false`.
    pub fn remove_card(&self, id: u32) -> SvcResult<bool> {
        let mut all = self.cards();
        let before = all.len();
        all.retain(|c| c.id != id);
        if all.len() == before {
            return Ok(false);
        }
        self.store_cards(&all)?;
        Ok(true)
    }

    /// Kartani mijozga ko'rsatish/yashirish. Topilmasa `false`.
    pub fn set_card_active(&self, id: u32, active: bool) -> SvcResult<bool> {
        let mut all = self.cards();
        let Some(c) = all.iter_mut().find(|c| c.id == id) else {
            return Ok(false);
        };
        c.active = active;
        self.store_cards(&all)?;
        Ok(true)
    }

    /// Ro'yxatni to'liq almashtiradi (admin panel). `id == 0` — yangi karta. Xato bo'lsa
    /// hech narsa o'zgarmaydi.
    pub fn set_cards(&self, cards: &[PaymentCard]) -> SvcResult<Vec<PaymentCard>> {
        let valid = self.validate_cards(cards)?;
        self.store_cards(&valid)?;
        if let Some(m) = valid.iter().map(|c| c.id).max() {
            self.db
                .kv_set("card_counter", &m.max(self.card_counter()).to_string())?;
        }
        Ok(valid)
    }

    /// Yozmasdan tekshiradi; yangi kartalarga ID beradi.
    pub fn validate_cards(&self, cards: &[PaymentCard]) -> SvcResult<Vec<PaymentCard>> {
        let mut next = cards
            .iter()
            .map(|c| c.id)
            .max()
            .unwrap_or(0)
            .max(self.card_counter());
        let mut out = Vec::with_capacity(cards.len());
        for c in cards {
            let mut c = Self::clean_card(c)?;
            if c.id == 0 {
                next += 1;
                c.id = next;
            }
            out.push(c);
        }
        Self::check_cards(out)
    }

    fn clean_card(c: &PaymentCard) -> SvcResult<PaymentCard> {
        let clean = |s: &str| -> String {
            s.chars()
                .filter(|ch| !ch.is_control())
                .collect::<String>()
                .trim()
                .to_string()
        };
        let number: String = c
            .number
            .chars()
            .filter(|ch| !matches!(ch, ' ' | '-'))
            .collect();
        if !(13..=19).contains(&number.len()) || !number.chars().all(|ch| ch.is_ascii_digit()) {
            return Err(ServiceError::BadRequest(format!(
                "karta raqami 13–19 ta raqamdan iborat bo'lishi kerak: {:?}",
                c.number
            )));
        }
        if !luhn_ok(&number) {
            return Err(ServiceError::BadRequest(format!(
                "karta raqamida xato bor (nazorat raqami mos kelmadi): {}",
                format_number(&number)
            )));
        }
        let (holder, label) = (clean(&c.holder), clean(&c.label));
        if holder.chars().count() > MAX_HOLDER_LEN || label.chars().count() > MAX_LABEL_LEN {
            return Err(ServiceError::BadRequest(format!(
                "karta egasi {MAX_HOLDER_LEN} va nomi {MAX_LABEL_LEN} belgidan oshmasin"
            )));
        }
        Ok(PaymentCard {
            id: c.id,
            label,
            number,
            holder,
            active: c.active,
        })
    }

    fn check_cards(cards: Vec<PaymentCard>) -> SvcResult<Vec<PaymentCard>> {
        if cards.len() > MAX_CARDS {
            return Err(ServiceError::BadRequest(format!(
                "kartalar soni {MAX_CARDS} tadan oshmasin"
            )));
        }
        for (i, c) in cards.iter().enumerate() {
            if cards[..i].iter().any(|o| o.number == c.number) {
                return Err(ServiceError::BadRequest(format!(
                    "bu karta ikki marta kiritilgan: {}",
                    format_number(&c.number)
                )));
            }
            if cards[..i].iter().any(|o| o.id == c.id) {
                return Err(ServiceError::BadRequest(format!(
                    "karta ID takrorlangan: {}",
                    c.id
                )));
            }
        }
        Ok(cards)
    }

    /// Mijozga ko'rsatiladigan to'lov matni: faol kartalar, so'ng qo'lda yozilgan izoh.
    /// Faol karta ham, izoh ham yo'q bo'lsa — `.env` dagi standart.
    pub fn payment_text(&self) -> String {
        let active: Vec<PaymentCard> = self.cards().into_iter().filter(|c| c.active).collect();
        if active.is_empty() {
            return self.payment_info();
        }
        let mut parts: Vec<String> = active.iter().map(card_line).collect();
        let note = self.note();
        if !note.is_empty() {
            parts.push(note);
        }
        parts.join("\n\n")
    }

    // ── aloqa (admin bilan bog'lanish) ──

    pub fn contacts(&self) -> Vec<Contact> {
        self.db
            .kv_get(KEY_CONTACTS)
            .ok()
            .flatten()
            .and_then(|j| serde_json::from_str(&j).ok())
            .unwrap_or_default()
    }

    fn store_contacts(&self, all: &[Contact]) -> SvcResult<()> {
        let json = serde_json::to_string(all)
            .map_err(|e| ServiceError::BadRequest(format!("aloqani saqlab bo'lmadi: {e}")))?;
        self.db.kv_set(KEY_CONTACTS, &json)?;
        Ok(())
    }

    fn contact_counter(&self) -> u32 {
        self.db
            .kv_get("contact_counter")
            .ok()
            .flatten()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
    }

    /// Telegram havola yoki telefon raqamini qo'shadi (faol holatda).
    pub fn add_contact(&self, value: &str, label: &str) -> SvcResult<Contact> {
        let mut all = self.contacts();
        let next = all
            .iter()
            .map(|c| c.id)
            .max()
            .unwrap_or(0)
            .max(self.contact_counter())
            + 1;
        let c = Self::clean_contact(&Contact {
            id: next,
            label: label.into(),
            kind: String::new(),
            value: value.into(),
            active: true,
        })?;
        all.push(c.clone());
        let all = Self::check_contacts(all)?;
        self.store_contacts(&all)?;
        self.db.kv_set("contact_counter", &next.to_string())?;
        Ok(c)
    }

    /// Aloqaning qiymati va nomini o'zgartiradi. Topilmasa `None`.
    pub fn update_contact(&self, id: u32, value: &str, label: &str) -> SvcResult<Option<Contact>> {
        let mut all = self.contacts();
        let Some(pos) = all.iter().position(|c| c.id == id) else {
            return Ok(None);
        };
        let upd = Self::clean_contact(&Contact {
            id,
            label: label.into(),
            kind: String::new(),
            value: value.into(),
            active: all[pos].active,
        })?;
        all[pos] = upd.clone();
        let all = Self::check_contacts(all)?;
        self.store_contacts(&all)?;
        Ok(Some(upd))
    }

    pub fn remove_contact(&self, id: u32) -> SvcResult<bool> {
        let mut all = self.contacts();
        let before = all.len();
        all.retain(|c| c.id != id);
        if all.len() == before {
            return Ok(false);
        }
        self.store_contacts(&all)?;
        Ok(true)
    }

    pub fn set_contact_active(&self, id: u32, active: bool) -> SvcResult<bool> {
        let mut all = self.contacts();
        let Some(c) = all.iter_mut().find(|c| c.id == id) else {
            return Ok(false);
        };
        c.active = active;
        self.store_contacts(&all)?;
        Ok(true)
    }

    /// Ro'yxatni to'liq almashtiradi (admin panel). `id == 0` — yangi. Xato bo'lsa hech narsa o'zgarmaydi.
    pub fn set_contacts(&self, contacts: &[Contact]) -> SvcResult<Vec<Contact>> {
        let valid = self.validate_contacts(contacts)?;
        self.store_contacts(&valid)?;
        if let Some(m) = valid.iter().map(|c| c.id).max() {
            self.db.kv_set(
                "contact_counter",
                &m.max(self.contact_counter()).to_string(),
            )?;
        }
        Ok(valid)
    }

    pub fn validate_contacts(&self, contacts: &[Contact]) -> SvcResult<Vec<Contact>> {
        let mut next = contacts
            .iter()
            .map(|c| c.id)
            .max()
            .unwrap_or(0)
            .max(self.contact_counter());
        let mut out = Vec::with_capacity(contacts.len());
        for c in contacts {
            let mut c = Self::clean_contact(c)?;
            if c.id == 0 {
                next += 1;
                c.id = next;
            }
            out.push(c);
        }
        Self::check_contacts(out)
    }

    fn clean_contact(c: &Contact) -> SvcResult<Contact> {
        let label: String = c
            .label
            .chars()
            .filter(|ch| !ch.is_control())
            .collect::<String>()
            .trim()
            .to_string();
        if label.chars().count() > MAX_LABEL_LEN {
            return Err(ServiceError::BadRequest(format!(
                "aloqa nomi {MAX_LABEL_LEN} belgidan oshmasin"
            )));
        }
        let raw: String = c.value.chars().filter(|ch| !ch.is_control()).collect();
        let raw = raw.trim();
        let compact: String = raw
            .chars()
            .filter(|ch| !matches!(ch, ' ' | '-' | '(' | ')' | '+'))
            .collect();
        let (kind, value) = if !compact.is_empty() && compact.chars().all(|ch| ch.is_ascii_digit())
        {
            ("phone", normalize_phone(&compact, raw)?)
        } else {
            ("telegram", normalize_telegram(raw)?)
        };
        Ok(Contact {
            id: c.id,
            label,
            kind: kind.into(),
            value,
            active: c.active,
        })
    }

    fn check_contacts(all: Vec<Contact>) -> SvcResult<Vec<Contact>> {
        if all.len() > MAX_CONTACTS {
            return Err(ServiceError::BadRequest(format!(
                "aloqalar soni {MAX_CONTACTS} tadan oshmasin"
            )));
        }
        for (i, c) in all.iter().enumerate() {
            if all[..i]
                .iter()
                .any(|o| o.value.eq_ignore_ascii_case(&c.value))
            {
                return Err(ServiceError::BadRequest(format!(
                    "bu aloqa ikki marta kiritilgan: {}",
                    c.value
                )));
            }
            if all[..i].iter().any(|o| o.id == c.id) {
                return Err(ServiceError::BadRequest(format!(
                    "aloqa ID takrorlangan: {}",
                    c.id
                )));
            }
        }
        Ok(all)
    }

    /// Mijozga ko'rsatiladigan aloqa matni (faol aloqalar, har biri alohida qatorda).
    /// Faol aloqa bo'lmasa bo'sh.
    pub fn contact_text(&self) -> String {
        self.contacts()
            .iter()
            .filter(|c| c.active)
            .map(contact_line)
            .collect::<Vec<_>>()
            .join("\n")
    }

    // ── adminlar ──

    /// `.env` dagi adminlar (o'zgarmaydi).
    pub fn env_admin_ids(&self) -> Vec<i64> {
        self.env_admins.clone()
    }

    /// Panel yoki bot orqali qo'shilgan adminlar.
    pub fn extra_admin_ids(&self) -> Vec<i64> {
        self.db
            .kv_get(KEY_ADMINS)
            .ok()
            .flatten()
            .map(|v| {
                v.split(',')
                    .filter_map(|p| p.trim().parse::<i64>().ok())
                    .filter(|id| *id > 0)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Barcha adminlar: `.env` + qo'shimcha (takrorlarsiz).
    pub fn admin_ids(&self) -> Vec<i64> {
        let mut all = self.env_admins.clone();
        for id in self.extra_admin_ids() {
            if !all.contains(&id) {
                all.push(id);
            }
        }
        all
    }

    pub fn is_admin(&self, id: i64) -> bool {
        self.env_admins.contains(&id) || self.extra_admin_ids().contains(&id)
    }

    /// Qo'shimcha adminlar ro'yxatini to'liq almashtiradi (admin panel uchun).
    pub fn set_extra_admin_ids(&self, ids: &[i64]) -> SvcResult<Vec<i64>> {
        let clean = self.validate_admin_ids(ids)?;
        let joined = clean
            .iter()
            .map(i64::to_string)
            .collect::<Vec<_>>()
            .join(",");
        self.db.kv_set(KEY_ADMINS, &joined)?;
        Ok(clean)
    }

    /// Yozmasdan tekshiradi (takrorlar va `.env` adminlari olib tashlanadi).
    pub fn validate_admin_ids(&self, ids: &[i64]) -> SvcResult<Vec<i64>> {
        let mut clean: Vec<i64> = Vec::new();
        for id in ids {
            if *id <= 0 {
                return Err(ServiceError::BadRequest(format!(
                    "Telegram ID musbat son bo'lishi kerak: {id}"
                )));
            }
            if !clean.contains(id) && !self.env_admins.contains(id) {
                clean.push(*id);
            }
        }
        if clean.len() > MAX_EXTRA_ADMINS {
            return Err(ServiceError::BadRequest(format!(
                "adminlar soni {MAX_EXTRA_ADMINS} tadan oshmasin"
            )));
        }
        Ok(clean)
    }

    /// Admin qo'shadi. Yangi qo'shilgan bo'lsa `true`.
    pub fn add_admin(&self, id: i64) -> SvcResult<bool> {
        if self.is_admin(id) {
            return Ok(false);
        }
        let mut ids = self.extra_admin_ids();
        ids.push(id);
        self.set_extra_admin_ids(&ids)?;
        Ok(true)
    }

    /// Qo'shimcha adminni o'chiradi. `.env` dagi admin yoki topilmasa `false`.
    pub fn remove_admin(&self, id: i64) -> SvcResult<bool> {
        let mut ids = self.extra_admin_ids();
        let before = ids.len();
        ids.retain(|x| *x != id);
        if ids.len() == before {
            return Ok(false);
        }
        self.set_extra_admin_ids(&ids)?;
        Ok(true)
    }
}

/// Karta raqamini 4 tadan guruhlaydi: `8600 1252 9630 7418`.
pub fn format_number(digits: &str) -> String {
    digits
        .as_bytes()
        .chunks(4)
        .map(|c| String::from_utf8_lossy(c).into_owned())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Luhn nazorat yig'indisi (Uzcard, Humo, Visa, Mastercard shunga mos).
fn luhn_ok(digits: &str) -> bool {
    let sum: u32 = digits
        .chars()
        .rev()
        .enumerate()
        .map(|(i, c)| {
            let d = c.to_digit(10).unwrap_or(0);
            if i % 2 == 1 {
                let x = d * 2;
                if x > 9 {
                    x - 9
                } else {
                    x
                }
            } else {
                d
            }
        })
        .sum();
    sum % 10 == 0
}

/// Telefonni `+<raqamlar>` ko'rinishiga keltiradi. 9 xonali raqam — O'zbekiston (+998).
fn normalize_phone(digits: &str, original: &str) -> SvcResult<String> {
    let full = if digits.len() == 9 {
        format!("998{digits}")
    } else {
        digits.to_string()
    };
    if !(10..=15).contains(&full.len()) || full.starts_with('0') {
        return Err(ServiceError::BadRequest(format!(
            "telefon raqami noto'g'ri: {original:?} (masalan +998 90 123 45 67)"
        )));
    }
    Ok(format!("+{full}"))
}

/// `@nom`, `nom`, `t.me/nom`, `https://t.me/nom?...` → `https://t.me/nom`.
fn normalize_telegram(raw: &str) -> SvcResult<String> {
    let bad = || {
        ServiceError::BadRequest(format!(
            "Telegram manzili noto'g'ri: {raw:?} (masalan @foydalanuvchi yoki https://t.me/foydalanuvchi)"
        ))
    };
    let lower = raw.to_ascii_lowercase();
    let mut rest = raw;
    let mut had_scheme = false;
    for p in ["https://", "http://"] {
        if lower.starts_with(p) {
            rest = &raw[p.len()..];
            had_scheme = true;
        }
    }
    let rest_lower = rest.to_ascii_lowercase();
    let mut had_host = false;
    for h in ["www.t.me/", "t.me/", "telegram.me/"] {
        if rest_lower.starts_with(h) {
            rest = &rest[h.len()..];
            had_host = true;
            break;
        }
    }
    if had_scheme && !had_host {
        return Err(bad());
    }
    let rest = rest.trim_start_matches('@');
    let name = rest.split(['/', '?', '#']).next().unwrap_or("");
    let ok = (5..=32).contains(&name.len())
        && name.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !ok {
        return Err(bad());
    }
    Ok(format!("https://t.me/{name}"))
}

/// `+998901234567` → `+998 90 123 45 67`; boshqa raqamlar o'zgarishsiz.
pub fn format_phone(p: &str) -> String {
    let d = p.trim_start_matches('+');
    if d.len() == 12 && d.starts_with("998") {
        format!(
            "+998 {} {} {} {}",
            &d[3..5],
            &d[5..8],
            &d[8..10],
            &d[10..12]
        )
    } else {
        p.to_string()
    }
}

/// Mijozga ko'rsatiladigan bitta aloqa (oddiy matn).
pub fn contact_line(c: &Contact) -> String {
    let (default, shown) = if c.kind == "phone" {
        ("Telefon", format_phone(&c.value))
    } else {
        ("Telegram", c.value.clone())
    };
    let title = if c.label.is_empty() {
        default
    } else {
        &c.label
    };
    format!("{title}: {shown}")
}

/// Mijozga ko'rsatiladigan bitta karta (oddiy matn; bot uni HTML'dan tozalaydi).
pub fn card_line(c: &PaymentCard) -> String {
    let title = if c.label.is_empty() {
        "Karta"
    } else {
        &c.label
    };
    let mut s = format!("💳 {title}: {}", format_number(&c.number));
    if !c.holder.is_empty() {
        s.push_str(&format!("\nEga: {}", c.holder));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> Settings {
        Settings::new(
            Arc::new(Db::open_in_memory().unwrap()),
            vec![1000],
            "ENV: karta 8600 0000".into(),
        )
    }

    #[test]
    fn payment_defaults_to_env_then_db_overrides_and_empty_resets() {
        let s = settings();
        assert_eq!(s.payment_info(), "ENV: karta 8600 0000");
        s.set_payment_info("Karta: 8600 1111 2222 3333\nEga: M. Jorayev")
            .unwrap();
        assert_eq!(
            s.payment_info(),
            "Karta: 8600 1111 2222 3333\nEga: M. Jorayev"
        );
        s.set_payment_info("   ").unwrap();
        assert_eq!(s.payment_info(), "ENV: karta 8600 0000");
    }

    #[test]
    fn payment_text_is_cleaned_and_limited() {
        let s = settings();
        let out = s.set_payment_info("A\u{0007}B\r\nC").unwrap();
        assert_eq!(out, "AB\nC");
        let long = "x".repeat(MAX_PAYMENT_LEN + 1);
        assert!(matches!(
            s.set_payment_info(&long),
            Err(ServiceError::BadRequest(_))
        ));
        assert!(s.set_payment_info(&"x".repeat(MAX_PAYMENT_LEN)).is_ok());
    }

    #[test]
    fn admins_are_env_plus_extra_without_duplicates() {
        let s = settings();
        assert_eq!(s.admin_ids(), vec![1000]);
        assert!(s.add_admin(2000).unwrap());
        assert!(!s.add_admin(2000).unwrap(), "takroran qo'shilmaydi");
        assert!(!s.add_admin(1000).unwrap(), ".env admini allaqachon admin");
        assert_eq!(s.admin_ids(), vec![1000, 2000]);
        assert!(s.is_admin(2000) && s.is_admin(1000) && !s.is_admin(3000));
    }

    #[test]
    fn env_admin_cannot_be_removed_but_extra_can() {
        let s = settings();
        s.add_admin(2000).unwrap();
        assert!(!s.remove_admin(1000).unwrap());
        assert!(s.is_admin(1000));
        assert!(s.remove_admin(2000).unwrap());
        assert!(!s.is_admin(2000));
        assert!(
            !s.remove_admin(2000).unwrap(),
            "yo'q adminni o'chirib bo'lmaydi"
        );
    }

    #[test]
    fn invalid_admin_ids_are_rejected() {
        let s = settings();
        assert!(s.set_extra_admin_ids(&[-5]).is_err());
        assert!(s.set_extra_admin_ids(&[0]).is_err());
        let many: Vec<i64> = (1..=(MAX_EXTRA_ADMINS as i64 + 1))
            .map(|i| i + 5000)
            .collect();
        assert!(s.set_extra_admin_ids(&many).is_err());
    }

    #[test]
    fn set_extra_admins_replaces_list_and_drops_env_duplicates() {
        let s = settings();
        let out = s.set_extra_admin_ids(&[1000, 2000, 2000, 3000]).unwrap();
        assert_eq!(out, vec![2000, 3000]);
        assert_eq!(s.extra_admin_ids(), vec![2000, 3000]);
        assert_eq!(s.set_extra_admin_ids(&[]).unwrap(), Vec::<i64>::new());
        assert_eq!(s.admin_ids(), vec![1000]);
    }

    #[test]
    fn settings_persist_in_the_shared_db() {
        let db = Arc::new(Db::open_in_memory().unwrap());
        let a = Settings::new(db.clone(), vec![1], "x".into());
        a.add_admin(5).unwrap();
        a.set_payment_info("P").unwrap();
        let b = Settings::new(db, vec![1], "x".into());
        assert!(b.is_admin(5));
        assert_eq!(b.payment_info(), "P");
    }

    // ── to'lov kartalari ──

    const UZ: &str = "8600125296307418";
    const HUMO: &str = "9860345296307415";

    #[test]
    fn card_is_added_normalized_and_numbered() {
        let s = settings();
        let a = s
            .add_card("8600 1252-9630 7418", "  Ali Valiyev ", "Uzcard")
            .unwrap();
        assert_eq!((a.id, a.number.as_str(), a.active), (1, UZ, true));
        assert_eq!(a.holder, "Ali Valiyev");
        let b = s.add_card(HUMO, "Ali Valiyev", "").unwrap();
        assert_eq!(b.id, 2);
        assert_eq!(s.cards().len(), 2);
        assert_eq!(format_number(UZ), "8600 1252 9630 7418");
    }

    #[test]
    fn card_number_typos_are_rejected() {
        let s = settings();
        for bad in [
            "",
            "1234",
            "8600125296307419",
            "8600 1252 9630 74xx",
            "86001252963074189999",
        ] {
            assert!(
                matches!(s.add_card(bad, "A", ""), Err(ServiceError::BadRequest(_))),
                "{bad:?} rad etilishi kerak"
            );
        }
        assert!(s.cards().is_empty());
    }

    #[test]
    fn duplicate_cards_and_overlong_fields_are_rejected_and_count_is_limited() {
        let s = settings();
        s.add_card(UZ, "A", "").unwrap();
        assert!(s.add_card("8600 1252 9630 7418", "B", "").is_err());
        assert!(s
            .add_card(HUMO, &"x".repeat(MAX_HOLDER_LEN + 1), "")
            .is_err());
        assert!(s
            .add_card(HUMO, "A", &"x".repeat(MAX_LABEL_LEN + 1))
            .is_err());
        assert_eq!(s.cards().len(), 1);
        // chegara
        let s = settings();
        for i in 0..MAX_CARDS {
            s.add_card(&luhn_card(i), "A", "").unwrap();
        }
        assert!(s.add_card(&luhn_card(MAX_CARDS), "A", "").is_err());
    }

    /// Sinov uchun Luhn bo'yicha to'g'ri 16 xonali raqam.
    fn luhn_card(i: usize) -> String {
        let body = format!("86001{:010}", i);
        let sum: u32 = body
            .chars()
            .rev()
            .enumerate()
            .map(|(k, c)| {
                let d = c.to_digit(10).unwrap();
                if k % 2 == 0 {
                    let x = d * 2;
                    if x > 9 {
                        x - 9
                    } else {
                        x
                    }
                } else {
                    d
                }
            })
            .sum();
        format!("{body}{}", (10 - sum % 10) % 10)
    }

    #[test]
    fn cards_can_be_hidden_shown_and_removed_by_id() {
        let s = settings();
        let a = s.add_card(UZ, "A", "Uzcard").unwrap();
        let b = s.add_card(HUMO, "A", "Humo").unwrap();
        assert!(s.set_card_active(a.id, false).unwrap());
        assert!(!s.cards()[0].active && s.cards()[1].active);
        assert!(s.set_card_active(a.id, true).unwrap());
        assert!(s.remove_card(b.id).unwrap());
        assert_eq!(s.cards().len(), 1);
        assert!(!s.remove_card(99).unwrap(), "yo'q karta");
        assert!(!s.set_card_active(99, true).unwrap());
        // o'chirilgan raqam qayta ishlatilmaydi
        assert_eq!(s.add_card(HUMO, "A", "").unwrap().id, 3);
    }

    #[test]
    fn payment_text_lists_only_active_cards_then_note() {
        let s = settings();
        // kartasiz: eski xulq (env standart)
        assert_eq!(s.payment_text(), "ENV: karta 8600 0000");
        let a = s.add_card(UZ, "Ali V.", "Uzcard").unwrap();
        s.add_card(HUMO, "Ali V.", "").unwrap();
        let t = s.payment_text();
        assert!(t.contains("Uzcard: 8600 1252 9630 7418"), "{t}");
        assert!(
            t.contains("9860 3452 9630 7415") && t.contains("Ali V."),
            "{t}"
        );
        assert!(
            !t.contains("ENV: karta"),
            "faol karta bor: env matni chiqmasin"
        );
        s.set_card_active(a.id, false).unwrap();
        assert!(!s.payment_text().contains("8600 1252"));
        // izoh kartalar ostida
        s.set_payment_info("Izohga buyurtma raqamini yozing")
            .unwrap();
        let t = s.payment_text();
        assert!(t.ends_with("Izohga buyurtma raqamini yozing"), "{t}");
        // hammasi yashirilsa: faqat qo'lda yozilgan matn
        s.set_card_active(2, false).unwrap();
        assert_eq!(s.payment_text(), "Izohga buyurtma raqamini yozing");
    }

    #[test]
    fn set_cards_replaces_list_assigns_ids_and_is_atomic() {
        let s = settings();
        let keep = s.add_card(UZ, "A", "Uzcard").unwrap();
        let new = vec![
            PaymentCard {
                id: keep.id,
                label: "Uz".into(),
                number: UZ.into(),
                holder: "A".into(),
                active: false,
            },
            PaymentCard {
                id: 0,
                label: "".into(),
                number: HUMO.into(),
                holder: "B".into(),
                active: true,
            },
        ];
        let out = s.set_cards(&new).unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!(
            (out[0].id, out[0].active, out[0].label.as_str()),
            (1, false, "Uz")
        );
        assert_eq!(out[1].id, 2);
        // xato ro'yxat hech narsani o'zgartirmaydi
        let bad = vec![PaymentCard {
            number: "123".into(),
            ..Default::default()
        }];
        assert!(s.set_cards(&bad).is_err());
        assert_eq!(s.cards(), out);
        // takroriy raqam
        let dup = vec![
            out[0].clone(),
            PaymentCard {
                id: 0,
                number: UZ.into(),
                active: true,
                ..Default::default()
            },
        ];
        assert!(s.set_cards(&dup).is_err());
        // bo'sh ro'yxat hammasini o'chiradi
        assert!(s.set_cards(&[]).unwrap().is_empty());
    }

    #[test]
    fn card_text_cannot_inject_control_characters() {
        let s = settings();
        let c = s.add_card(UZ, "Ali\u{0007}\nV.", "Uz\ncard").unwrap();
        assert_eq!(c.holder, "AliV.");
        assert_eq!(c.label, "Uzcard");
    }

    #[test]
    fn cards_persist_in_shared_db() {
        let db = Arc::new(Db::open_in_memory().unwrap());
        let a = Settings::new(db.clone(), vec![], String::new());
        a.add_card(UZ, "A", "").unwrap();
        let b = Settings::new(db, vec![], String::new());
        assert_eq!(b.cards().len(), 1);
    }

    // ── karta tahriri ──

    #[test]
    fn card_holder_and_label_can_be_edited_keeping_id_and_number() {
        let s = settings();
        let a = s.add_card(UZ, "Ali", "Uzcard").unwrap();
        let b = s.update_card(a.id, "Vali Aliyev", "Humo").unwrap().unwrap();
        assert_eq!(
            (b.id, b.number.as_str(), b.holder.as_str(), b.label.as_str()),
            (1, UZ, "Vali Aliyev", "Humo")
        );
        assert_eq!(s.cards()[0], b);
        assert!(s.update_card(9, "X", "").unwrap().is_none());
        assert!(s
            .update_card(a.id, &"x".repeat(MAX_HOLDER_LEN + 1), "")
            .is_err());
        assert_eq!(s.cards()[0].holder, "Vali Aliyev");
    }

    // ── aloqa (admin bilan bog'lanish) ──

    #[test]
    fn telegram_contacts_are_normalized_to_links() {
        let s = settings();
        for (input, want) in [
            ("@madaminjon", "https://t.me/madaminjon"),
            ("madaminjon_1", "https://t.me/madaminjon_1"),
            ("t.me/madaminjon", "https://t.me/madaminjon"),
            ("https://t.me/MJ_Admin/", "https://t.me/MJ_Admin"),
            (
                "http://telegram.me/mj_admin?start=1",
                "https://t.me/mj_admin",
            ),
        ] {
            let s = settings();
            let c = s
                .add_contact(input, "Admin")
                .unwrap_or_else(|e| panic!("{input}: {e}"));
            assert_eq!(
                (c.kind.as_str(), c.value.as_str()),
                ("telegram", want),
                "{input}"
            );
        }
        assert!(s.cards().is_empty());
    }

    #[test]
    fn phone_contacts_are_normalized_to_international_format() {
        for (input, want) in [
            ("+998 90 123-45-67", "+998901234567"),
            ("998901234567", "+998901234567"),
            ("90 123 45 67", "+998901234567"),
            ("(90) 123-45-67", "+998901234567"),
            ("+1 (415) 555-0100", "+14155550100"),
        ] {
            let s = settings();
            let c = s
                .add_contact(input, "")
                .unwrap_or_else(|e| panic!("{input}: {e}"));
            assert_eq!(
                (c.kind.as_str(), c.value.as_str()),
                ("phone", want),
                "{input}"
            );
        }
    }

    #[test]
    fn invalid_contacts_are_rejected() {
        let s = settings();
        for bad in [
            "",
            "   ",
            "ab",
            "@ab",
            "bad name",
            "https://evil.example/x",
            "javascript:alert(1)",
            "12345",
            "+99890123",
            "@user<script>",
            "t.me/",
            "9989012345678901234",
        ] {
            assert!(
                matches!(s.add_contact(bad, ""), Err(ServiceError::BadRequest(_))),
                "{bad:?} rad etilishi kerak"
            );
        }
        assert!(s.contacts().is_empty());
        assert!(s
            .add_contact("@valid_user", &"x".repeat(MAX_LABEL_LEN + 1))
            .is_err());
    }

    #[test]
    fn contacts_have_ids_duplicates_limit_and_persist() {
        let db = Arc::new(Db::open_in_memory().unwrap());
        let s = Settings::new(db.clone(), vec![], String::new());
        let a = s.add_contact("@madaminjon", "Admin").unwrap();
        let b = s.add_contact("+998901234567", "Telefon").unwrap();
        assert_eq!((a.id, b.id), (1, 2));
        assert!(
            s.add_contact("t.me/Madaminjon", "").is_err(),
            "takror (katta-kichik harfsiz)"
        );
        assert!(s.add_contact("90 123 45 67", "").is_err(), "takror telefon");
        assert_eq!(Settings::new(db, vec![], String::new()).contacts().len(), 2);
        let s = settings();
        for i in 0..MAX_CONTACTS {
            s.add_contact(&format!("user_{i:03}"), "").unwrap();
        }
        assert!(s.add_contact("one_more", "").is_err());
    }

    #[test]
    fn contacts_can_be_edited_hidden_and_removed() {
        let s = settings();
        let a = s.add_contact("@madaminjon", "Admin").unwrap();
        let b = s.add_contact("+998901234567", "").unwrap();
        let e = s
            .update_contact(a.id, "t.me/new_admin", "Sotuv")
            .unwrap()
            .unwrap();
        assert_eq!(
            (e.id, e.value.as_str(), e.label.as_str()),
            (1, "https://t.me/new_admin", "Sotuv")
        );
        assert!(s.update_contact(a.id, "bad value!", "").is_err());
        assert_eq!(s.contacts()[0].value, "https://t.me/new_admin");
        assert!(s.update_contact(77, "@someone", "").unwrap().is_none());
        // tahrirda boshqasining qiymatini berib bo'lmaydi
        assert!(s.update_contact(a.id, "+998901234567", "").is_err());
        assert!(s.set_contact_active(b.id, false).unwrap());
        assert!(!s.contacts()[1].active);
        assert!(s.remove_contact(a.id).unwrap());
        assert!(!s.remove_contact(a.id).unwrap());
        assert_eq!(s.add_contact("@third_one", "").unwrap().id, 3);
    }

    #[test]
    fn contact_text_shows_only_active_contacts_with_links_and_formatted_phones() {
        let s = settings();
        assert_eq!(s.contact_text(), "");
        let a = s.add_contact("@madaminjon", "Admin").unwrap();
        s.add_contact("+998901234567", "Sotuv").unwrap();
        let t = s.contact_text();
        assert!(t.contains("Admin: https://t.me/madaminjon"), "{t}");
        assert!(t.contains("Sotuv: +998 90 123 45 67"), "{t}");
        s.set_contact_active(a.id, false).unwrap();
        assert!(!s.contact_text().contains("t.me"));
        s.set_contact_active(2, false).unwrap();
        assert_eq!(s.contact_text(), "");
    }

    #[test]
    fn set_contacts_replaces_list_atomically() {
        let s = settings();
        let a = s.add_contact("@madaminjon", "Admin").unwrap();
        let new = vec![
            Contact {
                id: a.id,
                label: "Bosh admin".into(),
                value: "@madaminjon".into(),
                active: false,
                ..Default::default()
            },
            Contact {
                id: 0,
                value: "90 123 45 67".into(),
                active: true,
                ..Default::default()
            },
        ];
        let out = s.set_contacts(&new).unwrap();
        assert_eq!(
            (out[0].id, out[0].active, out[0].label.as_str()),
            (1, false, "Bosh admin")
        );
        assert_eq!(
            (out[1].id, out[1].kind.as_str(), out[1].value.as_str()),
            (2, "phone", "+998901234567")
        );
        let bad = vec![Contact {
            value: "???".into(),
            ..Default::default()
        }];
        assert!(s.set_contacts(&bad).is_err());
        assert_eq!(s.contacts(), out);
        assert!(s.set_contacts(&[]).unwrap().is_empty());
    }
}
