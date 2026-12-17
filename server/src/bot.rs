//! Telegram bot: obuna sotish, kalitlarni ko'rish (foydalanuvchi) va boshqaruv (admin).
//!
//! Foydalanuvchi buyruqlari: `/start`, `/tariflar`, `/sinov`, `/kalitlarim`, `/id`, `/yordam`
//! Admin buyruqlari: `/admin`, `/issue <tg_id> <tarif> [kun]`, `/revoke <key_id> [sabab]`,
//! `/unrevoke <key_id>`, `/info <key_id>`, `/reset <key_id>`, `/unbind <key_id> <qurilma_id>`,
//! `/orders`, `/stats`, `/plans`, `/pay`, `/setpay <matn>`, `/admins`, `/addadmin <tg_id>`,
//! `/deladmin <tg_id>`
//!
//! Fon vazifalari (`run_jobs`): panel qarorlari haqida xabar, yangi qurilma xabari,
//! muddat tugashi eslatmasi.
//!
//! Xavfsizlik: faqat shaxsiy chatlar (guruhda kalit oshkor bo'lmasin), admin
//! amallari faqat adminlar (`TELEGRAM_ADMIN_IDS` + panel/bot orqali qo'shilganlar) uchun.
//! Buyurtmani **chek kelmaguncha** tasdiqlab bo'lmaydi.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use mjfg_license::api::{DeviceRecord, KeyRecord};
use mjfg_license::{now_secs, Binding, DeviceId, PlanTemplate};
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

use crate::db::{BotUser, Order};
use crate::service::{LicenseService, ServiceError};
use crate::settings::{contact_line, format_number, Settings};

// ───────────────────────── Telegram turlari ─────────────────────────

#[derive(Clone, Debug, Deserialize)]
pub struct Update {
    pub update_id: i64,
    pub message: Option<Message>,
    pub callback_query: Option<CallbackQuery>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Message {
    pub message_id: i64,
    pub from: Option<User>,
    pub chat: Chat,
    pub text: Option<String>,
    pub photo: Option<serde_json::Value>,
    pub document: Option<serde_json::Value>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct User {
    pub id: i64,
    pub username: Option<String>,
    #[serde(default)]
    pub first_name: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Chat {
    pub id: i64,
    #[serde(rename = "type")]
    pub kind: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct CallbackQuery {
    pub id: String,
    pub from: User,
    pub message: Option<Message>,
    pub data: Option<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Button {
    pub text: String,
    pub callback_data: String,
}

pub type Keyboard = Vec<Vec<Button>>;

fn btn(text: &str, data: &str) -> Button {
    Button {
        text: text.into(),
        callback_data: data.into(),
    }
}

/// Botning o'zi haqida ma'lumot (`getMe`): token to'g'riligini tekshirish uchun.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotIdentity {
    pub id: i64,
    pub username: String,
}

/// Telegram API abstraksiyasi (testlarda soxta implementatsiya).
#[async_trait]
pub trait TelegramApi: Send + Sync {
    /// `getMe`: token yaroqli bo'lsa bot identifikatori. Standart: qo'llab-quvvatlanmaydi.
    async fn get_me(&self) -> Result<BotIdentity, String> {
        Err("getMe qo'llab-quvvatlanmaydi".into())
    }
    async fn get_updates(&self, offset: i64, timeout_secs: u64) -> Result<Vec<Update>, String>;
    async fn send(
        &self,
        chat_id: i64,
        html: &str,
        keyboard: Option<Keyboard>,
    ) -> Result<(), String>;
    async fn answer_callback(&self, callback_id: &str, text: &str) -> Result<(), String>;
    async fn copy_message(
        &self,
        to_chat: i64,
        from_chat: i64,
        message_id: i64,
    ) -> Result<(), String>;
}

// ───────────────────────── yordamchilar ─────────────────────────

/// HTML maxsus belgilarini ekranlaydi.
pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Unix vaqt → `YYYY-MM-DD` (UTC). 0 → "umrbod".
pub fn fmt_date(ts: u64) -> String {
    if ts == 0 {
        return "umrbod".into();
    }
    // Howard Hinnant "civil_from_days" algoritmi
    let z = (ts / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

fn status_of(k: &KeyRecord) -> &'static str {
    if k.revoked {
        "⛔ Bekor qilingan"
    } else if k.expires_at != 0 && now_secs() >= k.expires_at {
        "⌛ Muddati tugagan"
    } else {
        "✅ Faol"
    }
}

/// Qurilma ID'si: to'liq xeshning birinchi 12 belgisi (mijoz dasturida ham shunday ko'rinadi).
pub fn short_dev(hash: &str) -> String {
    hash.chars().take(12).collect()
}

fn device_line(d: &DeviceRecord, detailed: bool) -> String {
    if detailed {
        format!(
            "\n💻 {} v{}\n     ID: <code>{}</code>\n     ulangan: {}, oxirgi: {}",
            esc(&d.device_name),
            esc(&d.app_version),
            esc(&d.device_hash),
            fmt_date(d.first_seen),
            fmt_date(d.last_seen)
        )
    } else {
        format!(
            "\n💻 {} · ID <code>{}</code> — oxirgi: {}",
            esc(&d.device_name),
            short_dev(&d.device_hash),
            fmt_date(d.last_seen)
        )
    }
}

fn key_card_with(k: &KeyRecord, with_key: bool, detailed_devices: bool) -> String {
    let mut s = format!(
        "<b>{}</b> — {}\nID: <code>{}</code>\nMuddat: {}",
        esc(&k.plan_name),
        status_of(k),
        k.key_id,
        fmt_date(k.expires_at),
    );
    if k.device_id.is_empty() {
        s.push_str(&format!(
            "\nQurilmalar: {}/{}",
            k.devices.len(),
            k.limits.max_devices
        ));
    } else {
        // oflayn kalit: qurilma kalitning o'zida, serverda qurilma ro'yxati yo'q
        s.push_str(&format!(
            "\n💻 Qurilma ID: <code>{}</code>\n🔒 Faqat shu kompyuterda ishlaydi, internet shart emas",
            esc(&k.device_id)
        ));
    }
    for d in &k.devices {
        s.push_str(&device_line(d, detailed_devices));
    }
    if with_key {
        s.push_str(&format!("\n\n<code>{}</code>", esc(&k.key)));
    }
    s
}

fn key_card(k: &KeyRecord, with_key: bool) -> String {
    key_card_with(k, with_key, false)
}

fn user_label(u: &BotUser) -> String {
    let at = u
        .username
        .as_deref()
        .map(|n| format!(" @{}", esc(n)))
        .unwrap_or_default();
    // tg://user havolasi: admin bir bosishda mijoz bilan chatni ochadi
    format!(
        "<a href=\"tg://user?id={}\">{}</a>{} (<code>{}</code>)",
        u.tg_id,
        esc(&u.first_name),
        at,
        u.tg_id
    )
}

const HELP: &str = "<b>MJ Fast Get DM — obuna boti</b>\n\n\
/tariflar — tariflar va sotib olish\n\
/sinov — bepul sinov kaliti\n\
/kalitlarim — kalitlarim va qurilmalarim\n\
/qurilma — Qurilma ID yuborish (oflayn kalit uchun)\n\
/id — Telegram ID'm\n\
/aloqa — admin bilan aloqa\n\
/yordam — yordam\n\n\
<b>Kalitni faollashtirish:</b> dasturda <i>🔑 Obuna</i> → kalitni joylang → <i>Faollashtirish</i>.";

const ADMIN_HELP: &str = "<b>Admin buyruqlari</b>\n\n\
<b>Kalitlar</b>\n\
/issue &lt;tg_id&gt; &lt;tarif&gt; [kun] — kalit chiqarish\n\
/issue &lt;tg_id&gt; &lt;oflayn_tarif&gt; &lt;qurilma_ID&gt; — oflayn kalit (qurilmaga bog'langan)\n\
/revoke &lt;key_id&gt; [sabab] — bekor qilish\n\
/unrevoke &lt;key_id&gt; — tiklash\n\
/info &lt;key_id&gt; — kalit va qurilmalar (to'liq ID bilan)\n\
/reset &lt;key_id&gt; — barcha qurilmalarni bo'shatish\n\
/unbind &lt;key_id&gt; &lt;qurilma_id&gt; — bitta qurilmani bo'shatish\n\n\
<b>Buyurtmalar va to'lov</b>\n\
/orders — kutilayotgan buyurtmalar (chek bo'lsa tasdiqlash tugmasi)\n\
/pay — mijoz ko'radigan to'lov ma'lumoti\n\
/cards — kartalar ro'yxati\n\
/addcard &lt;raqam&gt; &lt;ega&gt; [| nomi] — karta qo'shish\n\
/hidecard &lt;id&gt; · /usecard &lt;id&gt; — kartani yashirish / ko'rsatish\n\
/editcard &lt;id&gt; &lt;ega&gt; [| nomi] — karta egasi/nomini o'zgartirish\n\
/delcard &lt;id&gt; — kartani o'chirish\n\
/setpay &lt;matn&gt; — qo'shimcha izoh (<code>/setpay reset</code> — standart)\n\n\
<b>Aloqa (mijozlar /aloqa da ko'radi)</b>\n\
/contacts — aloqalar ro'yxati\n\
/addcontact &lt;@username | t.me/havola | telefon&gt; [| nomi]\n\
/editcontact &lt;id&gt; &lt;qiymat&gt; [| nomi]\n\
/hidecontact &lt;id&gt; · /usecontact &lt;id&gt; — yashirish / ko'rsatish\n\
/delcontact &lt;id&gt; — o'chirish\n\n\
<b>Boshqaruv</b>\n\
/stats — statistika\n\
/plans — tariflar kodlari\n\
/admins — adminlar ro'yxati\n\
/addadmin &lt;tg_id&gt; — admin qo'shish\n\
/deladmin &lt;tg_id&gt; — adminni olib tashlash";

/// `qiymat | nom` ni ikkiga ajratadi (ikkalasi ham kesilgan).
fn split_label(s: &str) -> (&str, &str) {
    let (a, b) = s.split_once('|').unwrap_or((s, ""));
    (a.trim(), b.trim())
}

/// `/addcard` argumentlari: `raqam (bo'sh joy/chiziqchali) ega [| nom]`.
/// Qaytadi: (raqam, ega, nom). Raqam yoki ega bo'lmasa `None`.
fn parse_card_args(rest: &str) -> Option<(String, String, String)> {
    let mut number = String::new();
    let mut tail_start = 0;
    for tok in rest.split_whitespace() {
        if tok.chars().all(|c| c.is_ascii_digit() || c == '-') {
            number.push_str(tok);
            tail_start = rest[tail_start..].find(tok)? + tail_start + tok.len();
        } else {
            break;
        }
    }
    let tail = rest[tail_start..].trim();
    if number.is_empty() || tail.is_empty() {
        return None;
    }
    let (holder, label) = tail.split_once('|').unwrap_or((tail, ""));
    Some((number, holder.trim().to_string(), label.trim().to_string()))
}

// ───────────────────────── bot mantiqi ─────────────────────────

pub struct Bot {
    api: Arc<dyn TelegramApi>,
    svc: Arc<LicenseService>,
    settings: Arc<Settings>,
}

impl Bot {
    /// `admins` va `payment_info` — `.env` dagi standartlar; ular bazadagi sozlamalar
    /// (panel yoki `/setpay`, `/addadmin` orqali) bilan birga ishlaydi.
    pub fn new(
        api: Arc<dyn TelegramApi>,
        svc: Arc<LicenseService>,
        admins: Vec<i64>,
        payment_info: String,
    ) -> Self {
        let settings = Arc::new(Settings::new(svc.db.clone(), admins, payment_info));
        Self { api, svc, settings }
    }

    fn is_admin(&self, id: i64) -> bool {
        self.settings.is_admin(id)
    }

    async fn say(&self, chat: i64, html: &str) {
        if let Err(e) = self.api.send(chat, html, None).await {
            warn!(error = %e, "xabar yuborilmadi");
        }
    }

    async fn say_kb(&self, chat: i64, html: &str, kb: Keyboard) {
        if let Err(e) = self.api.send(chat, html, Some(kb)).await {
            warn!(error = %e, "xabar yuborilmadi");
        }
    }

    async fn notify_admins(&self, html: &str, kb: Option<Keyboard>) {
        for a in self.settings.admin_ids() {
            let _ = self.api.send(a, html, kb.clone()).await;
        }
    }

    fn remember(&self, u: &User) -> BotUser {
        let bu = BotUser {
            tg_id: u.id,
            username: u.username.clone(),
            first_name: if u.first_name.is_empty() {
                "Foydalanuvchi".into()
            } else {
                u.first_name.clone()
            },
        };
        let _ = self.svc.db.upsert_user(&bu);
        bu
    }

    /// Bitta yangilanishni qayta ishlaydi (xatolar ichida yutiladi).
    pub async fn handle(&self, u: Update) {
        if let Some(cb) = u.callback_query {
            self.on_callback(cb).await;
        } else if let Some(m) = u.message {
            self.on_message(m).await;
        }
    }

    async fn on_message(&self, m: Message) {
        let Some(from) = m.from.clone() else { return };
        if m.chat.kind != "private" {
            return; // guruhlarda ishlamaymiz
        }
        let user = self.remember(&from);
        let chat = m.chat.id;

        if m.photo.is_some() || m.document.is_some() {
            return self.on_receipt(&user, chat, m.message_id).await;
        }
        let Some(text) = m.text.as_deref().map(str::trim) else {
            return;
        };
        if !text.starts_with('/') {
            // Eski botdagidek: mijoz Qurilma ID ni oddiy matn qilib yuborishi mumkin
            if DeviceId::parse(text).is_ok() {
                return self.set_device(&user, chat, text).await;
            }
            return self
                .say(
                    chat,
                    "Buyruqni tanlang: /tariflar, /sinov, /kalitlarim yoki /yordam. \
                     Oflayn kalit uchun Qurilma ID ni shu yerga yuboring.",
                )
                .await;
        }
        let mut parts = text.split_whitespace();
        let cmd = parts
            .next()
            .unwrap_or("")
            .split('@')
            .next()
            .unwrap_or("")
            .to_lowercase();
        let args: Vec<&str> = parts.collect();
        // buyruqdan keyingi matn (qator uzilishlari saqlanadi): `/setpay` uchun
        let rest = text
            .split_once(char::is_whitespace)
            .map(|(_, r)| r.trim())
            .unwrap_or("");

        match cmd.as_str() {
            "/start" => {
                self.say(
                    chat,
                    &format!(
                        "Assalomu alaykum, <b>{}</b>! 👋\n\n{HELP}",
                        esc(&user.first_name)
                    ),
                )
                .await;
                // Dasturdagi tugma `?start=d_<ID>` bilan ochadi: ID ni mijoz yozmaydi
                if let Some(payload) = args.first().and_then(|a| a.strip_prefix("d_")) {
                    self.set_device(&user, chat, payload).await;
                }
                self.show_plans(chat).await;
            }
            "/qurilma" | "/device" => {
                if rest.is_empty() {
                    let cur = self.svc.db.user_device(user.tg_id).ok().flatten();
                    let text = match cur {
                        Some(d) => format!("Saqlangan Qurilma ID: <code>{}</code>\nO'zgartirish: /qurilma &lt;yangi ID&gt;", esc(&d)),
                        None => "Foydalanish: /qurilma &lt;Qurilma ID&gt;\nID ni dasturdagi 🔑 Obuna oynasidan «Nusxalash» bilan oling.".into(),
                    };
                    self.say(chat, &text).await
                } else {
                    self.set_device(&user, chat, rest).await
                }
            }
            "/tariflar" | "/plans" if !self.is_admin(from.id) || cmd == "/tariflar" => {
                self.show_plans(chat).await
            }
            "/sinov" | "/trial" => self.trial(&user, chat).await,
            "/kalitlarim" | "/mykeys" => self.my_keys(&user, chat).await,
            "/id" => {
                self.say(
                    chat,
                    &format!("Sizning Telegram ID: <code>{}</code>", from.id),
                )
                .await
            }
            "/yordam" | "/help" => {
                let text = match self.contacts_html() {
                    Some(c) => format!("{HELP}\n\n<b>Admin bilan aloqa:</b>\n{c}"),
                    None => HELP.to_string(),
                };
                self.say(chat, &text).await
            }
            "/aloqa" | "/contact" => {
                let text = match self.contacts_html() {
                    Some(c) => format!("<b>📞 Admin bilan aloqa</b>\n{c}"),
                    None => "Hozircha aloqa ma'lumoti kiritilmagan.".into(),
                };
                self.say(chat, &text).await
            }
            c if self.is_admin(from.id) => self.admin_command(c, &args, rest, chat, from.id).await,
            _ => self.say(chat, "Noma'lum buyruq. /yordam").await,
        }
    }

    async fn on_callback(&self, cb: CallbackQuery) {
        let user = self.remember(&cb.from);
        let chat = cb.message.as_ref().map(|m| m.chat.id).unwrap_or(cb.from.id);
        let data = cb.data.clone().unwrap_or_default();
        let _ = self.api.answer_callback(&cb.id, "").await;

        if data == "plans" {
            self.show_plans(chat).await;
        } else if data == "trial" {
            self.trial(&user, chat).await;
        } else if data == "mykeys" {
            self.my_keys(&user, chat).await;
        } else if let Some(code) = data.strip_prefix("buy:") {
            self.buy(&user, chat, code).await;
        } else if let Some(id) = data.strip_prefix("ok:").and_then(|s| s.parse().ok()) {
            self.decide(cb.from.id, chat, id, true).await;
        } else if let Some(id) = data.strip_prefix("no:").and_then(|s| s.parse().ok()) {
            self.decide(cb.from.id, chat, id, false).await;
        }
    }

    async fn show_plans(&self, chat: i64) {
        let plans: Vec<PlanTemplate> = self
            .svc
            .plans()
            .unwrap_or_default()
            .into_iter()
            .filter(|p| p.active)
            .collect();
        if plans.is_empty() {
            return self.say(chat, "Hozircha tariflar yo'q.").await;
        }
        let mut text = String::from("<b>📦 Tariflar</b>\n");
        let mut kb: Keyboard = Vec::new();
        for p in &plans {
            let days = if p.days == 0 {
                "umrbod".to_string()
            } else {
                format!("{} kun", p.days)
            };
            let devices = if p.binding == Binding::Device {
                "1 ta kompyuter, oflayn (serversiz) kalit".to_string()
            } else {
                format!("{} ta qurilma", p.limits.max_devices)
            };
            text.push_str(&format!(
                "\n• <b>{}</b> — {}\n   {}, {}, {} ulanish{}",
                esc(&p.name),
                esc(&p.price),
                days,
                devices,
                p.limits.max_connections,
                if p.limits.browser_integration {
                    ", brauzer integratsiyasi"
                } else {
                    ""
                }
            ));
            if p.code == "trial" {
                kb.push(vec![btn("🎁 Bepul sinov", "trial")]);
            } else {
                kb.push(vec![btn(
                    &format!("🛒 {} — {}", p.name, p.price),
                    &format!("buy:{}", p.code),
                )]);
            }
        }
        kb.push(vec![btn("🔑 Kalitlarim", "mykeys")]);
        self.say_kb(chat, &text, kb).await;
    }

    async fn trial(&self, user: &BotUser, chat: i64) {
        let Ok(Some(plan)) = self.svc.db.plan_by_code("trial") else {
            return self.say(chat, "Sinov tarifi mavjud emas.").await;
        };
        if !plan.active {
            return self.say(chat, "Sinov hozircha o'chirilgan.").await;
        }
        let used = self
            .svc
            .keys(Some(user.tg_id as u64))
            .unwrap_or_default()
            .iter()
            .any(|k| k.plan_id == plan.id);
        if used {
            return self
                .say(chat, "Siz sinov muddatidan avval foydalangansiz. /tariflar")
                .await;
        }
        match self
            .svc
            .issue(user.tg_id as u64, "trial", None, "bot: sinov", "bot")
        {
            Ok(k) => {
                self.say(
                    chat,
                    &format!("🎁 Sinov kalitingiz tayyor:\n\n{}", key_card(&k, true)),
                )
                .await;
                info!(tg = user.tg_id, "sinov kaliti berildi");
            }
            Err(e) => {
                self.say(chat, &format!("Xato: {}", esc(&e.to_string())))
                    .await
            }
        }
    }

    async fn my_keys(&self, user: &BotUser, chat: i64) {
        let keys = self.svc.keys(Some(user.tg_id as u64)).unwrap_or_default();
        if keys.is_empty() {
            return self
                .say_kb(
                    chat,
                    "Sizda hali kalit yo'q.",
                    vec![vec![btn("📦 Tariflar", "plans"), btn("🎁 Sinov", "trial")]],
                )
                .await;
        }
        for k in keys.iter().take(10) {
            self.say(chat, &key_card(k, true)).await;
        }
    }

    async fn buy(&self, user: &BotUser, chat: i64, code: &str) {
        let Ok(Some(plan)) = self.svc.db.plan_by_code(code) else {
            return self.say(chat, "Tarif topilmadi.").await;
        };
        if !plan.active || plan.code == "trial" {
            return self.say(chat, "Bu tarif sotuvda emas.").await;
        }
        if let Ok(Some(o)) = self.svc.db.latest_pending_order(user.tg_id) {
            return self
                .say(chat, &format!("Sizda ko'rib chiqilayotgan buyurtma bor: <b>#{}</b>. Chekni shu yerga yuboring.", o.id))
                .await;
        }
        // Oflayn tarif kalitni bitta kompyuterga bog'laydi: Qurilma ID shart.
        let device = if plan.binding == Binding::Device {
            let Some(d) = self.svc.db.user_device(user.tg_id).ok().flatten() else {
                let _ = self
                    .svc
                    .db
                    .kv_set(&format!("want:{}", user.tg_id), &plan.code);
                return self
                    .say(
                        chat,
                        &format!(
                            "💻 <b>{}</b> — oflayn kalit bitta kompyuterga bog'lanadi.\n\n\
                             Dasturingizdagi <b>Qurilma ID</b> ni shu yerga yuboring \
                             (masalan <code>MJ-1DB1-B91C-22AA-0F3D-5E</code>).\n\
                             ID: dasturda 🔑 Obuna oynasi → «Nusxalash».",
                            esc(&plan.name)
                        ),
                    )
                    .await;
            };
            Some(d)
        } else {
            None
        };
        let Ok(id) = self
            .svc
            .db
            .create_order_for(user.tg_id, &plan.code, device.as_deref())
        else {
            return self
                .say(chat, "Buyurtma yaratilmadi, keyinroq urinib ko'ring.")
                .await;
        };
        let device_text = device
            .as_deref()
            .map(|d| {
                format!(
                    "\n💻 Qurilma ID: <code>{}</code>\n⚠️ Kalit <b>faqat shu kompyuterda</b> ishlaydi. ID dasturdagi bilan bir xil ekanini tekshiring.",
                    esc(d)
                )
            })
            .unwrap_or_default();
        self.say(
            chat,
            &format!(
                "🧾 <b>Buyurtma #{id}</b>\nTarif: {}\nNarx: {}{device_text}\n\n{}\n\nTo'lovdan so'ng <b>chek rasmini shu chatga yuboring</b>. Admin tasdiqlagach, kalit avtomatik keladi.{}",
                esc(&plan.name),
                esc(&plan.price),
                esc(&self.settings.payment_text()),
                self.contacts_html()
                    .map(|c| format!("\n\n📞 <b>Savol bo'lsa:</b>\n{c}"))
                    .unwrap_or_default()
            ),
        )
        .await;
        // Tugmasiz: tasdiqlash faqat chek kelgandan keyin (on_receipt) paydo bo'ladi.
        self.notify_admins(
            &format!(
                "🆕 <b>Buyurtma #{id}</b>\n{}\nTarif: {} — {}{device_text}\n⏳ Chek kutilmoqda (tasdiqlash tugmasi chek kelgach chiqadi)",
                user_label(user),
                esc(&plan.name),
                esc(&plan.price)
            ),
            None,
        )
        .await;
    }

    /// Mijoz Qurilma ID sini yuboradi (`/start d_…`, `/qurilma` yoki oddiy matn).
    /// ID nazorat belgisi bilan tekshiriladi. Mijoz oldin oflayn tarif tanlagan bo'lsa,
    /// buyurtma shu yerda davom ettiriladi.
    async fn set_device(&self, user: &BotUser, chat: i64, raw: &str) {
        let Ok(id) = DeviceId::parse(raw) else {
            return self
                .say(
                    chat,
                    "⚠️ Qurilma ID noto'g'ri. Dasturdagi ID ni «Nusxalash» bilan olib yuboring \
                     (<code>MJ-XXXX-XXXX-XXXX-XXXX-XX</code>, oxirgi 2 belgi nazorat belgisi).",
                )
                .await;
        };
        let id = id.to_string();
        let _ = self.svc.db.set_user_device(user.tg_id, &id);
        self.say(
            chat,
            &format!(
                "✅ <b>Qurilma ID qabul qilindi:</b> <code>{id}</code>\n\n\
                 Oflayn kalit faqat shu kompyuterda ishlaydi."
            ),
        )
        .await;
        // Ochiq buyurtma o'z ID siga bog'langan, uni jimgina almashtirmaymiz
        if let Ok(Some(o)) = self.svc.db.latest_pending_order(user.tg_id) {
            if o.device_id.as_deref().is_some_and(|d| d != id) {
                return self
                    .say(
                        chat,
                        &format!(
                            "ℹ️ Buyurtma <b>#{}</b> avvalgi ID ga bog'langan: <code>{}</code>. \
                             Boshqa ID kerak bo'lsa adminga yozing.",
                            o.id,
                            esc(o.device_id.as_deref().unwrap_or(""))
                        ),
                    )
                    .await;
            }
            return;
        }
        // Mijoz ID dan oldin oflayn tarif tanlagan edi: buyurtmani davom ettiramiz
        let key = format!("want:{}", user.tg_id);
        if let Ok(Some(code)) = self.svc.db.kv_get(&key) {
            if !code.is_empty() {
                let _ = self.svc.db.kv_set(&key, "");
                self.buy(user, chat, &code).await;
            }
        }
    }

    async fn on_receipt(&self, user: &BotUser, chat: i64, message_id: i64) {
        let Ok(Some(order)) = self.svc.db.latest_pending_order(user.tg_id) else {
            return self
                .say(chat, "Avval /tariflar orqali tarif tanlang.")
                .await;
        };
        let _ = self.svc.db.set_order_receipt(order.id, now_secs());
        for a in self.settings.admin_ids() {
            let _ = self.api.copy_message(a, chat, message_id).await;
        }
        self.notify_admins(
            &format!(
                "🧾 Buyurtma <b>#{}</b> cheki — {}\nTarif: <code>{}</code>",
                order.id,
                user_label(user),
                esc(&order.plan_code)
            ),
            Some(vec![vec![
                btn("✅ Tasdiqlash", &format!("ok:{}", order.id)),
                btn("❌ Rad etish", &format!("no:{}", order.id)),
            ]]),
        )
        .await;
        self.say(
            chat,
            "Chek adminga yuborildi. Tasdiqlangach kalit shu yerga keladi. ⏳",
        )
        .await;
    }

    /// Qaror haqida mijozga **bir marta** xabar beradi (bot ham, panel ham shu yo'ldan).
    async fn deliver_order_notice(&self, order: &Order) {
        if !self.svc.db.mark_order_notified(order.id).unwrap_or(false) {
            return;
        }
        if order.status == "approved" {
            let key = order.key_id.as_deref().and_then(|id| self.svc.key(id).ok());
            match key {
                Some(k) => {
                    self.say(
                        order.tg_id,
                        &format!(
                            "🎉 To'lov tasdiqlandi! Kalitingiz:\n\n{}",
                            key_card(&k, true)
                        ),
                    )
                    .await
                }
                None => {
                    self.say(
                        order.tg_id,
                        &format!(
                            "🎉 Buyurtma #{} tasdiqlandi. Kalitingizni /kalitlarim orqali oling.",
                            order.id
                        ),
                    )
                    .await
                }
            }
        } else {
            self.say(
                order.tg_id,
                &format!(
                    "❌ Buyurtma #{} rad etildi. Savollar bo'lsa admin bilan bog'laning.",
                    order.id
                ),
            )
            .await;
        }
    }

    async fn decide(&self, admin_id: i64, chat: i64, order_id: i64, approve: bool) {
        if !self.is_admin(admin_id) {
            return self.say(chat, "Ruxsat yo'q.").await;
        }
        match self
            .svc
            .decide_order(order_id, approve, admin_id, &format!("tg:{admin_id}"))
        {
            Ok(d) => {
                self.deliver_order_notice(&d.order).await;
                let text = match d.key {
                    Some(k) => format!(
                        "✅ #{order_id} tasdiqlandi. Kalit ID: <code>{}</code>",
                        k.key_id
                    ),
                    None => format!("Buyurtma #{order_id} rad etildi."),
                };
                self.say(chat, &text).await;
            }
            Err(e) => {
                self.say(chat, &format!("⚠️ {}", esc(&e.to_string()))).await;
            }
        }
    }

    async fn admin_command(&self, cmd: &str, args: &[&str], rest: &str, chat: i64, admin: i64) {
        let actor = format!("tg:{admin}");
        let reply = |r: Result<String, ServiceError>| match r {
            Ok(s) => s,
            Err(e) => format!("⚠️ {}", esc(&e.to_string())),
        };
        let text = match cmd {
            "/admin" => ADMIN_HELP.to_string(),
            "/stats" => reply(self.svc.stats().map(|s| {
                format!(
                    "<b>📊 Statistika</b>\nKalitlar: {} (faol {}, bekor {}, tugagan {})\nQurilmalar: {} (24 soatda {})\nFoydalanuvchilar: {}\nKutilayotgan buyurtmalar: {}",
                    s.keys_total, s.keys_active, s.keys_revoked, s.keys_expired, s.devices_total, s.devices_seen_24h, s.users_total, s.orders_pending
                )
            })),
            "/plans" | "/tariflar" => reply(self.svc.plans().map(|ps| {
                ps.iter()
                    .map(|p| format!("<code>{}</code> — {} ({} kun){}", p.code, esc(&p.name), p.days, if p.active { "" } else { " [o'chiq]" }))
                    .collect::<Vec<_>>()
                    .join("\n")
            })),
            "/issue" => {
                let (Some(uid), Some(code)) = (args.first().and_then(|s| s.parse::<u64>().ok()), args.get(1)) else {
                    return self.say(chat, "Foydalanish: /issue &lt;tg_id&gt; &lt;tarif_kodi&gt; [kun]").await;
                };
                let is_device_plan = self
                    .svc
                    .db
                    .plan_by_code(code)
                    .ok()
                    .flatten()
                    .is_some_and(|p| p.binding == Binding::Device);
                let note = format!("admin {admin}");
                let issued = if is_device_plan {
                    match args.get(2) {
                        Some(dev) => self.svc.issue_device(uid, code, dev, &note, &actor),
                        None => Err(ServiceError::BadRequest(
                            "oflayn tarif: qurilma ID kerak. Foydalanish: /issue <tg_id> <tarif> <qurilma_ID>".into(),
                        )),
                    }
                } else {
                    let days = args.get(2).and_then(|s| s.parse().ok());
                    self.svc.issue(uid, code, days, &note, &actor)
                };
                match issued {
                    Ok(k) => {
                        if self.svc.db.get_user(uid as i64).ok().flatten().is_some() {
                            self.say(uid as i64, &format!("🎉 Sizga yangi kalit berildi:\n\n{}", key_card(&k, true))).await;
                        }
                        format!("✅ Kalit chiqarildi:\n\n{}", key_card(&k, true))
                    }
                    Err(e) => format!("⚠️ {}", esc(&e.to_string())),
                }
            }
            "/revoke" => match args.first() {
                Some(id) => reply(self.svc.revoke(id, &args[1..].join(" "), &actor).map(|_| format!("⛔ <code>{id}</code> bekor qilindi"))),
                None => "Foydalanish: /revoke &lt;key_id&gt; [sabab]".into(),
            },
            "/unrevoke" => match args.first() {
                Some(id) => reply(self.svc.unrevoke(id, &actor).map(|_| format!("✅ <code>{id}</code> tiklandi"))),
                None => "Foydalanish: /unrevoke &lt;key_id&gt;".into(),
            },
            "/reset" => match args.first() {
                Some(id) => reply(self.svc.reset_devices(id, &actor).map(|n| format!("🧹 {n} ta qurilma o'chirildi"))),
                None => "Foydalanish: /reset &lt;key_id&gt;".into(),
            },
            "/info" => match args.first() {
                Some(id) => reply(self.svc.key(id).map(|k| {
                    let mut s = key_card_with(&k, false, true);
                    s.push_str(&format!("\nFoydalanuvchi: <code>{}</code>\nManba: {} / {}", k.user_id, k.issuer, k.created_via));
                    if let Some(r) = k.revoke_reason.as_deref().filter(|r| !r.is_empty()) {
                        s.push_str(&format!("\nSabab: {}", esc(r)));
                    }
                    s
                })),
                None => "Foydalanish: /info &lt;key_id&gt;".into(),
            },
            "/orders" => {
                let orders = self.svc.db.pending_orders().unwrap_or_default();
                if orders.is_empty() {
                    "Kutilayotgan buyurtmalar yo'q.".into()
                } else {
                    for o in orders.iter().take(20) {
                        let who = self
                            .svc
                            .db
                            .get_user(o.tg_id)
                            .ok()
                            .flatten()
                            .map(|u| user_label(&u))
                            .unwrap_or_else(|| o.tg_id.to_string());
                        let (state, row) = if o.receipt_at.is_some() {
                            ("🧾 chek bor", vec![btn("✅ Tasdiqlash", &format!("ok:{}", o.id)), btn("❌ Rad etish", &format!("no:{}", o.id))])
                        } else {
                            ("⏳ chek yo'q", vec![btn("❌ Rad etish", &format!("no:{}", o.id))])
                        };
                        self.say_kb(
                            chat,
                            &format!("#{} — {} — <code>{}</code> — {} — {}", o.id, who, esc(&o.plan_code), fmt_date(o.created_at), state),
                            vec![row],
                        )
                        .await;
                    }
                    return;
                }
            }
            "/unbind" => match (args.first(), args.get(1)) {
                (Some(key_id), Some(dev)) => reply(self.unbind(key_id, dev, &actor)),
                _ => "Foydalanish: /unbind &lt;key_id&gt; &lt;qurilma_id&gt;\nQurilma ID'si: /info &lt;key_id&gt; da.".into(),
            },
            "/pay" => format!(
                "<b>Hozirgi to'lov ma'lumoti</b> (mijoz buyurtma bergach shuni ko'radi):\n\n{}\n\nKartalar: /cards · izoh: <code>/setpay matn</code>",
                esc(&self.settings.payment_text())
            ),
            "/cards" => self.cards_overview(),
            "/editcard" => match (args.first().and_then(|a| a.parse::<u32>().ok()), rest.split_once(char::is_whitespace)) {
                (Some(id), Some((_, tail))) if !tail.trim().is_empty() => {
                    let (holder, label) = split_label(tail);
                    reply(self.settings.update_card(id, holder, label).map(|c| match c {
                        Some(c) => {
                            self.svc.db.audit(&actor, "card_edited", &format!("id={id}"));
                            format!("✅ Karta #{id} yangilandi: {} {}", esc(&c.holder), esc(&c.label))
                        }
                        None => format!("Karta #{id} topilmadi. Ro'yxat: /cards"),
                    }))
                }
                _ => "Foydalanish: /editcard &lt;id&gt; &lt;ega ismi&gt; [| nomi]\n(Raqamni o'zgartirish: /delcard va /addcard)".into(),
            },
            "/contacts" => self.contacts_overview(),
            "/addcontact" => {
                let (value, label) = split_label(rest);
                if value.is_empty() {
                    "Foydalanish: /addcontact &lt;@username | t.me/havola | telefon&gt; [| nomi]\nMasalan: <code>/addcontact @madaminjon | Admin</code>".into()
                } else {
                    reply(self.settings.add_contact(value, label).map(|c| {
                        self.svc.db.audit(&actor, "contact_added", &format!("id={}", c.id));
                        format!("✅ Aloqa #{} qo'shildi: {}", c.id, esc(&contact_line(&c)))
                    }))
                }
            }
            "/editcontact" => match (args.first().and_then(|a| a.parse::<u32>().ok()), rest.split_once(char::is_whitespace)) {
                (Some(id), Some((_, tail))) if !split_label(tail).0.is_empty() => {
                    let (value, label) = split_label(tail);
                    reply(self.settings.update_contact(id, value, label).map(|c| match c {
                        Some(c) => {
                            self.svc.db.audit(&actor, "contact_edited", &format!("id={id}"));
                            format!("✅ Aloqa #{id} yangilandi: {}", esc(&contact_line(&c)))
                        }
                        None => format!("Aloqa #{id} topilmadi. Ro'yxat: /contacts"),
                    }))
                }
                _ => "Foydalanish: /editcontact &lt;id&gt; &lt;yangi qiymat&gt; [| nomi]".into(),
            },
            "/delcontact" | "/hidecontact" | "/usecontact" => match args.first().and_then(|a| a.parse::<u32>().ok()) {
                Some(id) => {
                    let r = match cmd {
                        "/delcontact" => self.settings.remove_contact(id),
                        "/hidecontact" => self.settings.set_contact_active(id, false),
                        _ => self.settings.set_contact_active(id, true),
                    };
                    reply(r.map(|found| {
                        if !found {
                            return format!("Aloqa #{id} topilmadi. Ro'yxat: /contacts");
                        }
                        let (action, msg) = match cmd {
                            "/delcontact" => ("contact_deleted", format!("✅ Aloqa #{id} o'chirildi.")),
                            "/hidecontact" => ("contact_hidden", format!("🙈 Aloqa #{id} mijozlarga ko'rsatilmaydi.")),
                            _ => ("contact_shown", format!("👁 Aloqa #{id} mijozlarga ko'rinadi.")),
                        };
                        self.svc.db.audit(&actor, action, &format!("id={id}"));
                        msg
                    }))
                }
                None => format!("Foydalanish: {cmd} &lt;aloqa raqami (ID)&gt;\nID'larni ko'rish: /contacts"),
            },
            "/addcard" => match parse_card_args(rest) {
                Some((number, holder, label)) => {
                    reply(self.settings.add_card(&number, &holder, &label).map(|c| {
                        let last4 = &c.number[c.number.len() - 4..];
                        self.svc
                            .db
                            .audit(&actor, "card_added", &format!("id={} ...{last4}", c.id));
                        format!(
                            "✅ Karta #{} qo'shildi va mijozlarga ko'rinadi:\n<code>{}</code>",
                            c.id,
                            esc(&format_number(&c.number))
                        )
                    }))
                }
                None => "Foydalanish: /addcard &lt;karta raqami&gt; &lt;ega ismi&gt; [| nomi]\nMasalan: <code>/addcard 8600 1234 5678 9012 Ali Valiyev | Uzcard</code>".into(),
            },
            "/delcard" | "/hidecard" | "/usecard" => match args.first().and_then(|a| a.parse::<u32>().ok()) {
                Some(id) => {
                    let r = match cmd {
                        "/delcard" => self.settings.remove_card(id),
                        "/hidecard" => self.settings.set_card_active(id, false),
                        _ => self.settings.set_card_active(id, true),
                    };
                    reply(r.map(|found| {
                        if !found {
                            return format!("Karta #{id} topilmadi. Ro'yxat: /cards");
                        }
                        let action = match cmd {
                            "/delcard" => "card_deleted",
                            "/hidecard" => "card_hidden",
                            _ => "card_shown",
                        };
                        self.svc.db.audit(&actor, action, &format!("id={id}"));
                        match cmd {
                            "/delcard" => format!("✅ Karta #{id} o'chirildi."),
                            "/hidecard" => format!("🙈 Karta #{id} mijozlarga ko'rsatilmaydi (o'chirilmadi)."),
                            _ => format!("👁 Karta #{id} mijozlarga ko'rinadi."),
                        }
                    }))
                }
                None => format!("Foydalanish: {cmd} &lt;karta raqami (ID)&gt;\nID'larni ko'rish: /cards"),
            },
            "/setpay" => {
                if rest.is_empty() {
                    "Foydalanish: /setpay &lt;matn&gt; (bir necha qator bo'lishi mumkin)\nStandartga qaytish: <code>/setpay reset</code>".into()
                } else {
                    let new = if rest.eq_ignore_ascii_case("reset") { "" } else { rest };
                    reply(self.settings.set_payment_info(new).map(|_| {
                        self.svc.db.audit(&actor, "payment_info_changed", "");
                        format!("✅ To'lov ma'lumoti yangilandi:\n\n{}", esc(&self.settings.payment_info()))
                    }))
                }
            }
            "/admins" => {
                let env = self.settings.env_admin_ids();
                let extra = self.settings.extra_admin_ids();
                let mut s = String::from("<b>Adminlar</b>\n");
                for id in &env {
                    s.push_str(&format!("• <code>{id}</code> (.env, o'chirib bo'lmaydi)\n"));
                }
                for id in &extra {
                    s.push_str(&format!("• <code>{id}</code>\n"));
                }
                s
            }
            "/addadmin" => match args.first().and_then(|a| a.parse::<i64>().ok()) {
                Some(id) => reply(self.settings.add_admin(id).map(|added| {
                    if added {
                        self.svc.db.audit(&actor, "admin_added", &id.to_string());
                        format!("✅ <code>{id}</code> admin qilindi. U botga bir marta /start yozgan bo'lsa, xabarlar keladi.")
                    } else {
                        format!("<code>{id}</code> allaqachon admin.")
                    }
                })),
                None => "Foydalanish: /addadmin &lt;tg_id&gt; (ID: botda /id)".into(),
            },
            "/deladmin" => match args.first().and_then(|a| a.parse::<i64>().ok()) {
                Some(id) => reply(self.settings.remove_admin(id).map(|removed| {
                    if removed {
                        self.svc.db.audit(&actor, "admin_removed", &id.to_string());
                        format!("✅ <code>{id}</code> adminlikdan olindi.")
                    } else {
                        format!("<code>{id}</code> olib tashlanmadi: ro'yxatda yo'q yoki .env dagi admin.")
                    }
                })),
                None => "Foydalanish: /deladmin &lt;tg_id&gt;".into(),
            },
            _ => "Noma'lum buyruq. /admin".into(),
        };
        self.say(chat, &text).await;
    }

    /// Mijozga ko'rsatiladigan faol aloqalar (HTML-xavfsiz). Yo'q bo'lsa `None`.
    fn contacts_html(&self) -> Option<String> {
        let t = self.settings.contact_text();
        (!t.is_empty()).then(|| esc(&t))
    }

    /// `/contacts` matni: har aloqaning ID'si, qiymati va ko'rinish holati.
    fn contacts_overview(&self) -> String {
        let all = self.settings.contacts();
        if all.is_empty() {
            return "Aloqa yo'q. Qo'shish: <code>/addcontact @madaminjon | Admin</code> yoki <code>/addcontact +998 90 123 45 67 | Telefon</code>".into();
        }
        let mut s = String::from("<b>📞 Aloqa ma'lumotlari</b>\n");
        for c in &all {
            s.push_str(&format!(
                "\n<b>#{}</b> {}\n   {}",
                c.id,
                esc(&contact_line(c)),
                if c.active {
                    "👁 ko'rinadi (/hidecontact)"
                } else {
                    "🙈 yashirin (/usecontact)"
                }
            ));
        }
        s.push_str("\n\nTahrirlash: /editcontact &lt;id&gt; &lt;qiymat&gt; | o'chirish: /delcontact &lt;id&gt;");
        s
    }

    /// `/cards` matni: har kartaning ID'si, raqami, egasi va ko'rinish holati.
    fn cards_overview(&self) -> String {
        let cards = self.settings.cards();
        if cards.is_empty() {
            return "Karta yo'q. Qo'shish: <code>/addcard 8600 1234 5678 9012 Ali Valiyev | Uzcard</code>\n\nKarta bo'lmasa mijozga /pay dagi matn ko'rsatiladi.".into();
        }
        let mut s = String::from("<b>💳 To'lov kartalari</b>\n");
        for c in &cards {
            s.push_str(&format!(
                "\n<b>#{}</b> {} <code>{}</code>\n   {} — {}",
                c.id,
                esc(if c.label.is_empty() {
                    "Karta"
                } else {
                    &c.label
                }),
                esc(&format_number(&c.number)),
                esc(&c.holder),
                if c.active {
                    "👁 ko'rinadi (/hidecard)"
                } else {
                    "🙈 yashirin (/usecard)"
                }
            ));
        }
        s.push_str("\n\nO'chirish: /delcard &lt;id&gt;");
        s
    }

    /// Bitta qurilmani ID'si (kamida 6 belgi boshlanishi) bo'yicha bo'shatadi.
    fn unbind(&self, key_id: &str, dev: &str, actor: &str) -> Result<String, ServiceError> {
        let dev = dev.to_lowercase();
        if dev.len() < 6 {
            return Err(ServiceError::BadRequest(
                "qurilma ID'sining kamida 6 belgisini kiriting".into(),
            ));
        }
        let k = self.svc.key(key_id)?;
        let hits: Vec<&DeviceRecord> = k
            .devices
            .iter()
            .filter(|d| d.device_hash.to_lowercase().starts_with(&dev))
            .collect();
        match hits.as_slice() {
            [] => Err(ServiceError::BadRequest("bunday qurilma topilmadi".into())),
            [d] => {
                self.svc.deactivate(key_id, &d.device_hash)?;
                self.svc.db.audit(
                    actor,
                    "device_unbound",
                    &format!("{key_id} {}", d.device_hash),
                );
                Ok(format!(
                    "🧹 Qurilma bo'shatildi: {} · <code>{}</code>",
                    esc(&d.device_name),
                    short_dev(&d.device_hash)
                ))
            }
            _ => Err(ServiceError::BadRequest(
                "ID bir nechta qurilmaga mos: uzunroq kiriting".into(),
            )),
        }
    }

    // ───────────── fon vazifalari ─────────────

    /// Bir aylanish: panel qarorlari haqida xabar, yangi qurilmalar, muddat eslatmalari.
    /// `now` tashqaridan beriladi (testlanadi).
    pub async fn tick(&self, now: u64) {
        for o in self.svc.db.unnotified_decided_orders().unwrap_or_default() {
            self.deliver_order_notice(&o).await;
        }
        self.device_notices(now).await;
        self.expiry_reminders(now).await;
    }

    async fn device_notices(&self, now: u64) {
        let db = &self.svc.db;
        let Some(watermark) = db
            .kv_get("dev_watermark")
            .ok()
            .flatten()
            .and_then(|v| v.parse::<u64>().ok())
        else {
            // birinchi ishga tushish: eski qurilmalar haqida xabar bermaymiz
            let _ = db.kv_set("dev_watermark", &now.to_string());
            return;
        };
        for (key_id, d) in db
            .devices_since(watermark.saturating_sub(5))
            .unwrap_or_default()
        {
            let marker = format!("devn:{key_id}:{}", d.device_hash);
            if db.kv_get(&marker).ok().flatten().is_some() {
                continue;
            }
            let _ = db.kv_set(&marker, "1");
            let Ok(k) = self.svc.key(&key_id) else {
                continue;
            };
            let msg = format!(
                "💻 <b>Yangi qurilma ulandi</b>\nKalit: <code>{}</code> ({})\nQurilma: {} · ID <code>{}</code>\nDastur: v{}\nQurilmalar: {}/{}",
                k.key_id,
                esc(&k.plan_name),
                esc(&d.device_name),
                short_dev(&d.device_hash),
                esc(&d.app_version),
                k.devices.len(),
                k.limits.max_devices
            );
            let owner = k.user_id as i64;
            if db.get_user(owner).ok().flatten().is_some() {
                self.say(owner, &msg).await;
            }
            for a in self.settings.admin_ids() {
                if a != owner {
                    self.say(a, &format!("{msg}\nFoydalanuvchi: <code>{owner}</code>"))
                        .await;
                }
            }
        }
        let _ = db.kv_set("dev_watermark", &now.to_string());
    }

    async fn expiry_reminders(&self, now: u64) {
        const BEFORE: u64 = 3 * 86_400;
        const AFTER: u64 = 7 * 86_400;
        let db = &self.svc.db;
        for k in self.svc.keys(None).unwrap_or_default() {
            if k.revoked || k.expires_at == 0 {
                continue;
            }
            let owner = k.user_id as i64;
            if db.get_user(owner).ok().flatten().is_none() {
                continue; // botdan foydalanmaydigan mijoz
            }
            let (marker, text) = if now < k.expires_at && k.expires_at - now <= BEFORE {
                let days = (k.expires_at - now).div_ceil(86_400);
                (
                    format!("rem3:{}", k.key_id),
                    format!(
                        "⏰ <b>Obunangiz tugashiga {days} kun qoldi</b>\n{} — {} gacha.\nUzluksiz ishlash uchun yangilang: /tariflar",
                        esc(&k.plan_name),
                        fmt_date(k.expires_at)
                    ),
                )
            } else if now >= k.expires_at && now - k.expires_at <= AFTER {
                (
                    format!("rem0:{}", k.key_id),
                    format!(
                        "⌛ <b>Obunangiz muddati tugadi</b>\n{} — {} da.\nDastur bepul rejimga o'tdi. Qayta yoqish: /tariflar",
                        esc(&k.plan_name),
                        fmt_date(k.expires_at)
                    ),
                )
            } else {
                continue;
            };
            if db.kv_get(&marker).ok().flatten().is_some() {
                continue;
            }
            let _ = db.kv_set(&marker, "1");
            self.say_kb(owner, &text, vec![vec![btn("📦 Tariflar", "plans")]])
                .await;
        }
    }
}

// ───────────────────────── ishga tushirish ─────────────────────────

/// Long-polling sikli.
pub async fn run(bot: Arc<Bot>) {
    let mut offset: i64 = bot
        .svc
        .db
        .kv_get("tg_offset")
        .ok()
        .flatten()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    info!("Telegram bot ishga tushdi");
    loop {
        match bot.api.get_updates(offset, 30).await {
            Ok(updates) => {
                for u in updates {
                    offset = u.update_id + 1;
                    let _ = bot.svc.db.kv_set("tg_offset", &offset.to_string());
                    bot.handle(u).await;
                }
            }
            Err(e) => {
                warn!(error = %e, "getUpdates xatosi, 5 soniyadan keyin qayta");
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        }
    }
}

/// Fon vazifalari sikli (har 15 soniyada).
pub async fn run_jobs(bot: Arc<Bot>) {
    loop {
        tokio::time::sleep(Duration::from_secs(15)).await;
        bot.tick(now_secs()).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use mjfg_license::KeyPair;
    use std::sync::Mutex;

    #[derive(Default)]
    struct MockApi {
        sent: Mutex<Vec<(i64, String, Option<Keyboard>)>>,
        copied: Mutex<Vec<(i64, i64, i64)>>,
    }

    #[async_trait]
    impl TelegramApi for MockApi {
        async fn get_updates(&self, _: i64, _: u64) -> Result<Vec<Update>, String> {
            Ok(vec![])
        }
        async fn send(&self, chat: i64, html: &str, kb: Option<Keyboard>) -> Result<(), String> {
            self.sent.lock().unwrap().push((chat, html.to_string(), kb));
            Ok(())
        }
        async fn answer_callback(&self, _: &str, _: &str) -> Result<(), String> {
            Ok(())
        }
        async fn copy_message(&self, to: i64, from: i64, id: i64) -> Result<(), String> {
            self.copied.lock().unwrap().push((to, from, id));
            Ok(())
        }
    }

    const ADMIN: i64 = 1000;
    const USER: i64 = 2000;

    fn setup() -> (Bot, Arc<MockApi>) {
        let api = Arc::new(MockApi::default());
        let db = Arc::new(Db::open_in_memory().unwrap());
        let svc = Arc::new(LicenseService::new(db, KeyPair::generate(), &[], 7).unwrap());
        (
            Bot::new(
                api.clone(),
                svc,
                vec![ADMIN],
                "Karta: 8600 **** 0000".into(),
            ),
            api,
        )
    }

    fn msg(from: i64, text: &str) -> Update {
        Update {
            update_id: 1,
            message: Some(Message {
                message_id: 10,
                from: Some(User {
                    id: from,
                    username: Some("ali".into()),
                    first_name: "Ali".into(),
                }),
                chat: Chat {
                    id: from,
                    kind: "private".into(),
                },
                text: Some(text.into()),
                photo: None,
                document: None,
            }),
            callback_query: None,
        }
    }

    fn cb(from: i64, data: &str) -> Update {
        Update {
            update_id: 2,
            message: None,
            callback_query: Some(CallbackQuery {
                id: "cb".into(),
                from: User {
                    id: from,
                    username: None,
                    first_name: "X".into(),
                },
                message: None,
                data: Some(data.into()),
            }),
        }
    }

    fn texts_to(api: &MockApi, chat: i64) -> Vec<String> {
        api.sent
            .lock()
            .unwrap()
            .iter()
            .filter(|m| m.0 == chat)
            .map(|m| m.1.clone())
            .collect()
    }

    #[test]
    fn fmt_date_works() {
        assert_eq!(fmt_date(0), "umrbod");
        assert_eq!(fmt_date(1_765_497_600), "2025-12-12");
        assert_eq!(fmt_date(951_782_400), "2000-02-29");
    }

    #[test]
    fn esc_escapes_html() {
        assert_eq!(esc("<b>&"), "&lt;b&gt;&amp;");
    }

    #[tokio::test]
    async fn start_shows_plans_with_buy_buttons() {
        let (bot, api) = setup();
        bot.handle(msg(USER, "/start")).await;
        let sent = api.sent.lock().unwrap();
        let kb = sent.iter().find_map(|m| m.2.clone()).unwrap();
        let datas: Vec<_> = kb
            .iter()
            .flatten()
            .map(|b| b.callback_data.clone())
            .collect();
        assert!(datas.contains(&"trial".to_string()));
        assert!(datas.contains(&"buy:pro_month".to_string()));
    }

    #[tokio::test]
    async fn trial_is_given_only_once() {
        let (bot, api) = setup();
        bot.handle(msg(USER, "/sinov")).await;
        bot.handle(cb(USER, "trial")).await;
        let t = texts_to(&api, USER);
        assert!(t[0].contains("MJFG1-"));
        assert!(t[1].contains("avval foydalangansiz"));
        assert_eq!(bot.svc.keys(Some(USER as u64)).unwrap().len(), 1);
    }

    #[tokio::test]
    async fn purchase_flow_with_receipt_and_admin_approval() {
        let (bot, api) = setup();
        bot.handle(cb(USER, "buy:pro_month")).await;
        assert!(texts_to(&api, USER)[0].contains("Buyurtma #1"));
        assert!(texts_to(&api, ADMIN)[0].contains("Buyurtma #1"));

        // chek rasmi
        let mut photo = msg(USER, "");
        photo.message.as_mut().unwrap().text = None;
        photo.message.as_mut().unwrap().photo = Some(serde_json::json!([{"file_id": "x"}]));
        bot.handle(photo).await;
        assert_eq!(api.copied.lock().unwrap()[0], (ADMIN, USER, 10));

        // oddiy foydalanuvchi tasdiqlay olmaydi
        bot.handle(cb(USER, "ok:1")).await;
        assert!(texts_to(&api, USER).last().unwrap().contains("Ruxsat yo'q"));

        bot.handle(cb(ADMIN, "ok:1")).await;
        assert!(texts_to(&api, USER)
            .iter()
            .any(|t| t.contains("To'lov tasdiqlandi") && t.contains("MJFG1-")));
        // ikkinchi marta tasdiqlash — kalit takrorlanmaydi
        bot.handle(cb(ADMIN, "ok:1")).await;
        assert!(texts_to(&api, ADMIN).last().unwrap().contains("allaqachon"));
        assert_eq!(bot.svc.keys(Some(USER as u64)).unwrap().len(), 1);
        assert!(bot.svc.db.get_order(1).unwrap().unwrap().key_id.is_some());
    }

    #[tokio::test]
    async fn admin_commands_issue_revoke_info_and_are_protected() {
        let (bot, api) = setup();
        bot.handle(msg(USER, "/issue 2000 pro_year")).await;
        assert!(texts_to(&api, USER).last().unwrap().contains("Noma'lum"));

        bot.handle(msg(USER, "/start")).await; // foydalanuvchi bazada bo'lsin
        bot.handle(msg(ADMIN, "/issue 2000 pro_year 10")).await;
        let kid = bot.svc.keys(Some(2000)).unwrap()[0].key_id.clone();
        assert!(texts_to(&api, USER)
            .iter()
            .any(|t| t.contains("yangi kalit")));

        bot.handle(msg(ADMIN, &format!("/revoke {kid} test sabab")))
            .await;
        bot.handle(msg(ADMIN, &format!("/info {kid}"))).await;
        let info = texts_to(&api, ADMIN).last().unwrap().clone();
        assert!(info.contains("Bekor qilingan") && info.contains("test sabab"));
        bot.handle(msg(ADMIN, "/stats")).await;
        assert!(texts_to(&api, ADMIN)
            .last()
            .unwrap()
            .contains("Kalitlar: 1"));
    }

    #[tokio::test]
    async fn group_chats_are_ignored() {
        let (bot, api) = setup();
        let mut u = msg(USER, "/sinov");
        u.message.as_mut().unwrap().chat.kind = "group".into();
        bot.handle(u).await;
        assert!(api.sent.lock().unwrap().is_empty());
    }

    // ── chek majburiy ──

    fn photo(from: i64) -> Update {
        let mut u = msg(from, "");
        u.message.as_mut().unwrap().text = None;
        u.message.as_mut().unwrap().photo = Some(serde_json::json!([{"file_id": "x"}]));
        u
    }

    fn has_button(api: &MockApi, chat: i64, data: &str) -> bool {
        api.sent.lock().unwrap().iter().any(|m| {
            m.0 == chat
                && m.2
                    .iter()
                    .flatten()
                    .flatten()
                    .any(|b| b.callback_data == data)
        })
    }

    #[tokio::test]
    async fn approve_button_appears_only_after_receipt() {
        let (bot, api) = setup();
        bot.handle(cb(USER, "buy:pro_month")).await;
        assert!(
            !has_button(&api, ADMIN, "ok:1"),
            "chekdan oldin tasdiqlash tugmasi bo'lmasligi kerak"
        );
        assert!(texts_to(&api, ADMIN)[0].contains("Chek kutilmoqda"));
        bot.handle(photo(USER)).await;
        assert!(has_button(&api, ADMIN, "ok:1"));
        assert!(has_button(&api, ADMIN, "no:1"));
    }

    #[tokio::test]
    async fn approving_before_receipt_is_refused_even_with_a_stale_button() {
        let (bot, api) = setup();
        bot.handle(cb(USER, "buy:lifetime")).await;
        bot.handle(cb(ADMIN, "ok:1")).await; // eski/qo'lda yuborilgan tugma
        assert!(texts_to(&api, ADMIN)
            .last()
            .unwrap()
            .contains("chek hali yuborilmagan"));
        assert!(bot.svc.keys(Some(USER as u64)).unwrap().is_empty());
        assert_eq!(bot.svc.db.get_order(1).unwrap().unwrap().status, "pending");
        // rad etish cheksiz ham mumkin
        bot.handle(cb(ADMIN, "no:1")).await;
        assert!(texts_to(&api, USER)
            .iter()
            .any(|t| t.contains("rad etildi")));
    }

    #[tokio::test]
    async fn orders_list_offers_approve_only_for_orders_with_receipt() {
        let (bot, api) = setup();
        bot.handle(cb(USER, "buy:pro_month")).await;
        bot.handle(cb(3000, "buy:pro_year")).await;
        bot.handle(photo(3000)).await; // faqat 2-buyurtmada chek bor
        api.sent.lock().unwrap().clear();
        bot.handle(msg(ADMIN, "/orders")).await;
        assert!(!has_button(&api, ADMIN, "ok:1"));
        assert!(has_button(&api, ADMIN, "no:1"));
        assert!(has_button(&api, ADMIN, "ok:2"));
        let t = texts_to(&api, ADMIN).join("\n");
        assert!(t.contains("chek yo'q") && t.contains("chek bor"));
    }

    // ── real qurilma ID ──

    const HASH: &str = "faea9b56a784c0ffee00112233445566";

    fn bot_with_activated_device() -> (Bot, Arc<MockApi>, KeyRecord) {
        let (bot, api) = setup();
        let k = bot
            .svc
            .issue(USER as u64, "lifetime", None, "t", "bot")
            .unwrap();
        bot.svc
            .activate(&k.key, HASH, "DESKTOP-DHQJG5B", "0.2.0", "1.1.1.1")
            .unwrap();
        (bot, api, k)
    }

    #[tokio::test]
    async fn my_keys_shows_real_device_name_and_short_id() {
        let (bot, api, _) = bot_with_activated_device();
        bot.handle(msg(USER, "/kalitlarim")).await;
        let t = texts_to(&api, USER).join("\n");
        assert!(t.contains("DESKTOP-DHQJG5B"), "{t}");
        assert!(t.contains("<code>faea9b56a784</code>"), "{t}");
        assert!(t.contains("Qurilmalar: 1/"), "{t}");
        assert!(!t.contains(HASH), "foydalanuvchiga to'liq xesh kerak emas");
    }

    #[tokio::test]
    async fn admin_info_shows_full_device_id() {
        let (bot, api, k) = bot_with_activated_device();
        bot.handle(msg(ADMIN, &format!("/info {}", k.key_id))).await;
        let t = texts_to(&api, ADMIN).join("\n");
        assert!(t.contains(HASH), "{t}");
        assert!(t.contains("DESKTOP-DHQJG5B") && t.contains("v0.2.0"), "{t}");
    }

    #[tokio::test]
    async fn unbind_frees_one_device_by_id_prefix() {
        let (bot, api, k) = bot_with_activated_device();
        bot.svc
            .activate(
                &k.key,
                "1234567890abcdef1234567890abcdef",
                "LAPTOP",
                "0.2.0",
                "1.1.1.1",
            )
            .unwrap();
        assert_eq!(bot.svc.key(&k.key_id).unwrap().devices.len(), 2);
        bot.handle(msg(ADMIN, &format!("/unbind {} faea9b", k.key_id)))
            .await;
        let left = bot.svc.key(&k.key_id).unwrap().devices;
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].device_name, "LAPTOP");
        assert!(texts_to(&api, ADMIN)
            .last()
            .unwrap()
            .contains("bo'shatildi"));
        // juda qisqa ID rad etiladi
        bot.handle(msg(ADMIN, &format!("/unbind {} 12", k.key_id)))
            .await;
        assert!(texts_to(&api, ADMIN).last().unwrap().contains("kamida 6"));
        assert_eq!(bot.svc.key(&k.key_id).unwrap().devices.len(), 1);
    }

    #[tokio::test]
    async fn new_device_is_announced_to_owner_and_admins_once() {
        let (bot, api) = setup();
        let k = bot
            .svc
            .issue(USER as u64, "lifetime", None, "t", "bot")
            .unwrap();
        bot.handle(msg(USER, "/start")).await; // foydalanuvchi bazada bo'lsin
        let t0 = now_secs();
        bot.tick(t0).await; // birinchi aylanish: faqat watermark
        api.sent.lock().unwrap().clear();

        bot.svc
            .activate(&k.key, HASH, "DESKTOP-DHQJG5B", "0.2.0", "1.1.1.1")
            .unwrap();
        bot.tick(t0 + 1).await;
        let owner = texts_to(&api, USER).join("\n");
        let admin = texts_to(&api, ADMIN).join("\n");
        assert!(
            owner.contains("Yangi qurilma") && owner.contains("faea9b56a784"),
            "{owner}"
        );
        assert!(
            admin.contains("Yangi qurilma") && admin.contains(&USER.to_string()),
            "{admin}"
        );

        api.sent.lock().unwrap().clear();
        bot.tick(t0 + 2).await;
        assert!(api.sent.lock().unwrap().is_empty(), "takror xabar yo'q");
    }

    #[tokio::test]
    async fn existing_devices_are_not_announced_on_first_tick() {
        let (bot, api, _) = bot_with_activated_device();
        bot.handle(msg(USER, "/start")).await;
        api.sent.lock().unwrap().clear();
        bot.tick(now_secs() + 100).await;
        assert!(api.sent.lock().unwrap().is_empty());
    }

    // ── to'lov ma'lumoti va adminlar (bot orqali) ──

    #[tokio::test]
    async fn setpay_changes_payment_text_for_the_next_buyer_and_can_reset() {
        let (bot, api) = setup();
        bot.handle(msg(
            ADMIN,
            "/setpay Karta: 8600 1111 2222 3333\nEga: M. Jorayev",
        ))
        .await;
        assert!(texts_to(&api, ADMIN).last().unwrap().contains("yangilandi"));
        bot.handle(cb(USER, "buy:pro_month")).await;
        let t = texts_to(&api, USER).join("\n");
        assert!(
            t.contains("8600 1111 2222 3333") && t.contains("Ega: M. Jorayev"),
            "{t}"
        );
        assert!(!t.contains("8600 **** 0000"));

        bot.handle(msg(ADMIN, "/setpay reset")).await;
        bot.handle(msg(ADMIN, "/pay")).await;
        assert!(texts_to(&api, ADMIN)
            .last()
            .unwrap()
            .contains("8600 **** 0000"));
    }

    #[tokio::test]
    async fn payment_text_is_html_escaped_and_non_admin_cannot_change_it() {
        let (bot, api) = setup();
        bot.handle(msg(USER, "/setpay Karta 1")).await;
        assert!(texts_to(&api, USER).last().unwrap().contains("Noma'lum"));
        assert_eq!(bot.settings.payment_info(), "Karta: 8600 **** 0000");
        bot.handle(msg(ADMIN, "/setpay <b>x</b> & y")).await;
        assert!(texts_to(&api, ADMIN)
            .last()
            .unwrap()
            .contains("&lt;b&gt;x&lt;/b&gt; &amp; y"));
    }

    #[tokio::test]
    async fn admins_can_be_added_and_removed_from_the_bot() {
        let (bot, api) = setup();
        bot.handle(msg(3000, "/stats")).await;
        assert!(texts_to(&api, 3000).last().unwrap().contains("Noma'lum"));

        bot.handle(msg(ADMIN, "/addadmin 3000")).await;
        bot.handle(msg(3000, "/stats")).await;
        assert!(texts_to(&api, 3000).last().unwrap().contains("Kalitlar:"));
        // yangi admin ham buyurtma xabarlarini oladi
        bot.handle(cb(USER, "buy:pro_month")).await;
        assert!(texts_to(&api, 3000)
            .iter()
            .any(|t| t.contains("Buyurtma #1")));

        bot.handle(msg(ADMIN, "/admins")).await;
        let list = texts_to(&api, ADMIN).last().unwrap().clone();
        assert!(list.contains("3000") && list.contains("1000"), "{list}");

        bot.handle(msg(ADMIN, "/deladmin 3000")).await;
        bot.handle(msg(3000, "/stats")).await;
        assert!(texts_to(&api, 3000).last().unwrap().contains("Noma'lum"));

        // .env dagi adminni olib tashlab bo'lmaydi
        bot.handle(msg(ADMIN, "/deladmin 1000")).await;
        assert!(texts_to(&api, ADMIN)
            .last()
            .unwrap()
            .contains("olib tashlanmadi"));
        assert!(bot.is_admin(ADMIN));
    }

    // ── panel qarori va muddat eslatmalari ──

    #[tokio::test]
    async fn decision_made_elsewhere_is_delivered_to_the_customer_exactly_once() {
        let (bot, api) = setup();
        bot.handle(cb(USER, "buy:pro_month")).await;
        bot.handle(photo(USER)).await;
        // admin panel orqali tasdiqlandi (bot chaqirilmadi)
        let d = bot.svc.decide_order(1, true, 0, "panel").unwrap();
        assert!(d.key.is_some());
        api.sent.lock().unwrap().clear();

        bot.tick(now_secs()).await;
        let t = texts_to(&api, USER);
        assert_eq!(t.len(), 1, "{t:?}");
        assert!(t[0].contains("To'lov tasdiqlandi") && t[0].contains("MJFG1-"));
        bot.tick(now_secs()).await;
        assert_eq!(texts_to(&api, USER).len(), 1, "ikkinchi marta yuborilmaydi");
    }

    #[tokio::test]
    async fn rejection_made_elsewhere_is_delivered_once() {
        let (bot, api) = setup();
        bot.handle(cb(USER, "buy:pro_month")).await;
        bot.svc.decide_order(1, false, 0, "panel").unwrap();
        api.sent.lock().unwrap().clear();
        bot.tick(now_secs()).await;
        bot.tick(now_secs()).await;
        let t = texts_to(&api, USER);
        assert_eq!(t.len(), 1);
        assert!(t[0].contains("rad etildi"));
    }

    #[tokio::test]
    async fn expiry_reminders_are_sent_once_before_and_once_after_expiry() {
        let (bot, api) = setup();
        bot.handle(msg(USER, "/start")).await;
        let k = bot
            .svc
            .issue(USER as u64, "pro_month", Some(2), "t", "bot")
            .unwrap();
        api.sent.lock().unwrap().clear();

        let now = now_secs();
        bot.tick(now).await;
        let t = texts_to(&api, USER);
        assert_eq!(t.len(), 1, "{t:?}");
        assert!(t[0].contains("tugashiga 2 kun qoldi"), "{}", t[0]);
        bot.tick(now + 60).await;
        assert_eq!(texts_to(&api, USER).len(), 1, "takror eslatma yo'q");

        bot.tick(k.expires_at + 3600).await;
        let t = texts_to(&api, USER);
        assert_eq!(t.len(), 2);
        assert!(t[1].contains("muddati tugadi"), "{}", t[1]);
        bot.tick(k.expires_at + 7200).await;
        assert_eq!(texts_to(&api, USER).len(), 2);
        assert!(has_button(&api, USER, "plans"));
    }

    #[tokio::test]
    async fn no_reminders_for_lifetime_revoked_far_or_unknown_user_keys() {
        let (bot, api) = setup();
        bot.handle(msg(USER, "/start")).await;
        let life = bot
            .svc
            .issue(USER as u64, "lifetime", None, "t", "bot")
            .unwrap();
        let far = bot
            .svc
            .issue(USER as u64, "pro_year", None, "t", "bot")
            .unwrap();
        let revoked = bot
            .svc
            .issue(USER as u64, "pro_month", Some(1), "t", "bot")
            .unwrap();
        bot.svc.revoke(&revoked.key_id, "x", "t").unwrap();
        // botdan foydalanmaydigan mijozning kaliti
        bot.svc
            .issue(9999, "pro_month", Some(1), "t", "bot")
            .unwrap();
        let _ = (life, far);
        api.sent.lock().unwrap().clear();
        bot.tick(now_secs()).await;
        assert!(api.sent.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn long_expired_keys_do_not_trigger_a_late_expired_notice() {
        let (bot, api) = setup();
        bot.handle(msg(USER, "/start")).await;
        let k = bot
            .svc
            .issue(USER as u64, "pro_month", Some(1), "t", "bot")
            .unwrap();
        api.sent.lock().unwrap().clear();
        bot.tick(k.expires_at + 30 * 86_400).await;
        assert!(api.sent.lock().unwrap().is_empty());
    }

    // ── to'lov kartalari (bot orqali) ──

    const UZ: &str = "8600125296307418";
    const HUMO: &str = "9860345296307415";

    #[tokio::test]
    async fn cards_are_managed_from_the_bot_and_shown_to_buyers() {
        let (bot, api) = setup();
        bot.handle(msg(
            ADMIN,
            "/addcard 8600 1252 9630 7418 Ali Valiyev | Uzcard",
        ))
        .await;
        let t = texts_to(&api, ADMIN).last().unwrap().clone();
        assert!(
            t.contains("qo'shildi") && t.contains("8600 1252 9630 7418"),
            "{t}"
        );
        bot.handle(msg(ADMIN, &format!("/addcard {HUMO} Ali Valiyev")))
            .await;

        bot.handle(msg(ADMIN, "/cards")).await;
        let t = texts_to(&api, ADMIN).last().unwrap().clone();
        assert!(
            t.contains("Uzcard") && t.contains("9860 3452 9630 7415"),
            "{t}"
        );
        assert!(t.contains("/hidecard") || t.contains("ko'rinadi"), "{t}");

        // mijoz buyurtma berganda kartalar chiqadi, .env matni emas
        bot.handle(cb(USER, "buy:pro_month")).await;
        let u = texts_to(&api, USER).join("\n");
        assert!(u.contains("Uzcard: 8600 1252 9630 7418"), "{u}");
        assert!(
            u.contains("9860 3452 9630 7415") && u.contains("Ega: Ali Valiyev"),
            "{u}"
        );
        assert!(!u.contains("8600 **** 0000"));

        // yashirish -> mijozga ko'rinmaydi; ko'rsatish -> qaytadi
        bot.handle(msg(ADMIN, "/hidecard 1")).await;
        bot.handle(cb(3000, "buy:pro_month")).await;
        let u = texts_to(&api, 3000).join("\n");
        assert!(!u.contains("8600 1252") && u.contains("9860 3452"), "{u}");
        bot.handle(msg(ADMIN, "/usecard 1")).await;
        assert!(bot.settings.payment_text().contains("8600 1252"));

        // o'chirish
        bot.handle(msg(ADMIN, "/delcard 2")).await;
        assert_eq!(bot.settings.cards().len(), 1);
        assert!(texts_to(&api, ADMIN).last().unwrap().contains("o'chirildi"));
    }

    #[tokio::test]
    async fn bad_card_input_is_refused_with_guidance() {
        let (bot, api) = setup();
        bot.handle(msg(ADMIN, "/addcard 8600125296307419 Ali"))
            .await; // Luhn xato
        let t = texts_to(&api, ADMIN).last().unwrap().clone();
        assert!(t.contains("xato"), "{t}");
        bot.handle(msg(ADMIN, "/addcard")).await;
        assert!(texts_to(&api, ADMIN)
            .last()
            .unwrap()
            .contains("Foydalanish"));
        bot.handle(msg(ADMIN, "/addcard Ali Valiyev")).await; // raqam yo'q
        assert!(texts_to(&api, ADMIN)
            .last()
            .unwrap()
            .contains("Foydalanish"));
        bot.handle(msg(ADMIN, "/delcard 77")).await;
        assert!(texts_to(&api, ADMIN).last().unwrap().contains("topilmadi"));
        bot.handle(msg(ADMIN, "/hidecard abc")).await;
        assert!(texts_to(&api, ADMIN)
            .last()
            .unwrap()
            .contains("Foydalanish"));
        assert!(bot.settings.cards().is_empty());
    }

    #[tokio::test]
    async fn card_commands_are_admin_only_and_audited_without_the_number() {
        let (bot, api) = setup();
        bot.handle(msg(USER, &format!("/addcard {UZ} Ali"))).await;
        assert!(texts_to(&api, USER).last().unwrap().contains("Noma'lum"));
        assert!(bot.settings.cards().is_empty());
        for c in ["/cards", "/delcard 1", "/hidecard 1", "/usecard 1"] {
            bot.handle(msg(USER, c)).await;
            assert!(
                texts_to(&api, USER).last().unwrap().contains("Noma'lum"),
                "{c}"
            );
        }
        bot.handle(msg(ADMIN, &format!("/addcard {UZ} Ali"))).await;
        let audit = bot.svc.db.audit_text();
        assert!(
            audit.contains("card_added") && audit.contains("7418"),
            "{audit}"
        );
        assert!(!audit.contains(UZ), "to'liq raqam jurnalga yozilmasin");
    }

    #[tokio::test]
    async fn card_text_is_html_escaped_for_buyers() {
        let (bot, api) = setup();
        bot.handle(msg(ADMIN, &format!("/addcard {UZ} A<b>li & Co | U<i>z")))
            .await;
        bot.handle(cb(USER, "buy:pro_month")).await;
        let u = texts_to(&api, USER).join("\n");
        assert!(u.contains("A&lt;b&gt;li &amp; Co"), "{u}");
        assert!(!u.contains("<b>li"), "{u}");
    }

    // ── aloqa (admin bilan bog'lanish) ──

    #[tokio::test]
    async fn contacts_are_managed_by_admin_and_visible_to_customers() {
        let (bot, api) = setup();
        bot.handle(msg(USER, "/aloqa")).await;
        assert!(texts_to(&api, USER)
            .last()
            .unwrap()
            .contains("kiritilmagan"));

        bot.handle(msg(ADMIN, "/addcontact @madaminjon | Admin"))
            .await;
        assert!(texts_to(&api, ADMIN).last().unwrap().contains("qo'shildi"));
        bot.handle(msg(ADMIN, "/addcontact +998 90 123 45 67 | Telefon"))
            .await;

        bot.handle(msg(USER, "/aloqa")).await;
        let u = texts_to(&api, USER).last().unwrap().clone();
        assert!(u.contains("Admin: https://t.me/madaminjon"), "{u}");
        assert!(u.contains("Telefon: +998 90 123 45 67"), "{u}");

        // buyurtma xabarida va yordamda ham chiqadi
        bot.handle(cb(USER, "buy:pro_month")).await;
        assert!(texts_to(&api, USER)
            .iter()
            .any(|t| t.contains("Savol bo'lsa") && t.contains("t.me/madaminjon")));
        bot.handle(msg(USER, "/yordam")).await;
        assert!(texts_to(&api, USER)
            .last()
            .unwrap()
            .contains("t.me/madaminjon"));

        bot.handle(msg(ADMIN, "/contacts")).await;
        let a = texts_to(&api, ADMIN).last().unwrap().clone();
        assert!(
            a.contains("#1") && a.contains("#2") && a.contains("/hidecontact"),
            "{a}"
        );

        // tahrirlash, yashirish, o'chirish
        bot.handle(msg(ADMIN, "/editcontact 1 t.me/new_admin | Sotuv"))
            .await;
        assert!(texts_to(&api, ADMIN).last().unwrap().contains("yangilandi"));
        assert_eq!(bot.settings.contacts()[0].value, "https://t.me/new_admin");
        bot.handle(msg(ADMIN, "/hidecontact 2")).await;
        bot.handle(msg(USER, "/aloqa")).await;
        let u = texts_to(&api, USER).last().unwrap().clone();
        assert!(
            u.contains("Sotuv: https://t.me/new_admin") && !u.contains("+998"),
            "{u}"
        );
        bot.handle(msg(ADMIN, "/usecontact 2")).await;
        assert!(bot.settings.contact_text().contains("+998 90"));
        bot.handle(msg(ADMIN, "/delcontact 1")).await;
        assert_eq!(bot.settings.contacts().len(), 1);
        assert!(texts_to(&api, ADMIN).last().unwrap().contains("o'chirildi"));
    }

    #[tokio::test]
    async fn bad_contact_input_is_refused_and_commands_are_admin_only() {
        let (bot, api) = setup();
        bot.handle(msg(ADMIN, "/addcontact https://evil.example/x"))
            .await;
        assert!(texts_to(&api, ADMIN).last().unwrap().contains("noto'g'ri"));
        bot.handle(msg(ADMIN, "/addcontact")).await;
        assert!(texts_to(&api, ADMIN)
            .last()
            .unwrap()
            .contains("Foydalanish"));
        bot.handle(msg(ADMIN, "/editcontact 5 @someone")).await;
        assert!(texts_to(&api, ADMIN).last().unwrap().contains("topilmadi"));
        bot.handle(msg(ADMIN, "/delcontact x")).await;
        assert!(texts_to(&api, ADMIN)
            .last()
            .unwrap()
            .contains("Foydalanish"));
        assert!(bot.settings.contacts().is_empty());
        for c in [
            "/addcontact @madaminjon",
            "/contacts",
            "/delcontact 1",
            "/editcontact 1 @abcde",
            "/hidecontact 1",
        ] {
            bot.handle(msg(USER, c)).await;
            assert!(
                texts_to(&api, USER).last().unwrap().contains("Noma'lum"),
                "{c}"
            );
        }
        assert!(bot.settings.contacts().is_empty());
    }

    #[tokio::test]
    async fn contact_text_is_escaped_for_customers() {
        let (bot, api) = setup();
        bot.handle(msg(ADMIN, "/addcontact @madaminjon | A<b>&dmin"))
            .await;
        bot.handle(msg(USER, "/aloqa")).await;
        let u = texts_to(&api, USER).last().unwrap().clone();
        assert!(u.contains("A&lt;b&gt;&amp;dmin"), "{u}");
    }

    #[tokio::test]
    async fn card_holder_and_label_are_editable_from_the_bot() {
        let (bot, api) = setup();
        bot.handle(msg(ADMIN, &format!("/addcard {UZ} Ali Valiyev | Uzcard")))
            .await;
        bot.handle(msg(ADMIN, "/editcard 1 Vali Aliyev | Humo"))
            .await;
        assert!(texts_to(&api, ADMIN).last().unwrap().contains("yangilandi"));
        let c = &bot.settings.cards()[0];
        assert_eq!(
            (c.holder.as_str(), c.label.as_str(), c.number.as_str()),
            ("Vali Aliyev", "Humo", UZ)
        );
        bot.handle(msg(ADMIN, "/editcard 9 X")).await;
        assert!(texts_to(&api, ADMIN).last().unwrap().contains("topilmadi"));
        bot.handle(msg(ADMIN, "/editcard 1")).await;
        assert!(texts_to(&api, ADMIN)
            .last()
            .unwrap()
            .contains("Foydalanish"));
        bot.handle(msg(USER, "/editcard 1 Hacker")).await;
        assert!(texts_to(&api, USER).last().unwrap().contains("Noma'lum"));
        assert_eq!(bot.settings.cards()[0].holder, "Vali Aliyev");
    }

    // ───────── oflayn (qurilmaga bog'langan) kalitlar ─────────
    const OFFLINE_HASH: &str = "1db1b91c22aa0f3d5e6f708192a3b4c5";

    fn dev_id() -> String {
        mjfg_license::DeviceId::from_hash(OFFLINE_HASH)
            .unwrap()
            .to_string()
    }

    /// Telegram `?start=` ga sig'adigan ko'rinish: faqat harf-raqam.
    fn dev_payload() -> String {
        dev_id().replace('-', "")[2..].to_string()
    }

    #[tokio::test]
    async fn deep_link_start_saves_the_device_id_and_confirms() {
        let (bot, api) = setup();
        bot.handle(msg(USER, &format!("/start d_{}", dev_payload())))
            .await;
        assert_eq!(bot.svc.db.user_device(USER).unwrap(), Some(dev_id()));
        let t = texts_to(&api, USER);
        assert!(
            t.iter()
                .any(|m| m.contains("Qurilma ID qabul qilindi") && m.contains(&dev_id())),
            "{t:?}"
        );
        // tariflar ham ko'rsatiladi (eski bot oqimidagidek)
        assert!(has_button(&api, USER, "buy:off_year"));
    }

    #[tokio::test]
    async fn bad_device_id_is_refused_and_not_saved() {
        let (bot, api) = setup();
        let mut bad = dev_id();
        bad.replace_range(3..4, if &bad[3..4] == "0" { "1" } else { "0" });
        bot.handle(msg(USER, &format!("/qurilma {bad}"))).await;
        assert_eq!(bot.svc.db.user_device(USER).unwrap(), None);
        assert!(texts_to(&api, USER).last().unwrap().contains("noto'g'ri"));
        bot.handle(msg(USER, "/start d_garbage")).await;
        assert_eq!(bot.svc.db.user_device(USER).unwrap(), None);
    }

    #[tokio::test]
    async fn device_id_can_be_sent_as_plain_text_or_command() {
        let (bot, _api) = setup();
        bot.handle(msg(USER, &dev_id().to_lowercase())).await;
        assert_eq!(bot.svc.db.user_device(USER).unwrap(), Some(dev_id()));
        bot.handle(msg(3000, &format!("/qurilma {}", dev_id())))
            .await;
        assert_eq!(bot.svc.db.user_device(3000).unwrap(), Some(dev_id()));
    }

    #[tokio::test]
    async fn offline_plan_asks_for_device_id_then_continues_when_it_arrives() {
        let (bot, api) = setup();
        bot.handle(cb(USER, "buy:off_year")).await;
        let t = texts_to(&api, USER);
        assert!(t.last().unwrap().contains("Qurilma ID"), "{t:?}");
        assert!(bot.svc.db.latest_pending_order(USER).unwrap().is_none());
        // ID kelgach buyurtma avtomatik yaratiladi
        bot.handle(msg(USER, &dev_id())).await;
        let o = bot.svc.db.latest_pending_order(USER).unwrap().unwrap();
        assert_eq!(o.plan_code, "off_year");
        assert_eq!(o.device_id.as_deref(), Some(dev_id().as_str()));
        let t = texts_to(&api, USER);
        assert!(
            t.iter()
                .any(|m| m.contains("Buyurtma #1") && m.contains(&dev_id())),
            "{t:?}"
        );
        assert!(texts_to(&api, ADMIN).iter().any(|m| m.contains(&dev_id())));
    }

    #[tokio::test]
    async fn offline_plan_with_known_device_orders_immediately() {
        let (bot, api) = setup();
        bot.handle(msg(USER, &format!("/qurilma {}", dev_id())))
            .await;
        bot.handle(cb(USER, "buy:off_month")).await;
        let o = bot.svc.db.latest_pending_order(USER).unwrap().unwrap();
        assert_eq!(o.device_id.as_deref(), Some(dev_id().as_str()));
        let t = texts_to(&api, USER);
        assert!(t.last().unwrap().contains("faqat shu kompyuterda"), "{t:?}");
    }

    #[tokio::test]
    async fn online_plan_order_has_no_device() {
        let (bot, _api) = setup();
        bot.handle(msg(USER, &format!("/qurilma {}", dev_id())))
            .await;
        bot.handle(cb(USER, "buy:pro_month")).await;
        assert_eq!(
            bot.svc
                .db
                .latest_pending_order(USER)
                .unwrap()
                .unwrap()
                .device_id,
            None
        );
    }

    #[tokio::test]
    async fn offline_purchase_end_to_end_delivers_a_working_device_key() {
        let (bot, api) = setup();
        bot.handle(msg(USER, &format!("/qurilma {}", dev_id())))
            .await;
        bot.handle(cb(USER, "buy:off_3month")).await;
        bot.handle(photo(USER)).await;
        bot.handle(cb(ADMIN, "ok:1")).await;
        let t = texts_to(&api, USER);
        let got = t
            .iter()
            .find(|m| m.contains("To'lov tasdiqlandi"))
            .unwrap_or_else(|| panic!("{t:?}"));
        assert!(got.contains("MJFG2-") && got.contains(&dev_id()), "{got}");
        let k = bot.svc.keys(Some(USER as u64)).unwrap().remove(0);
        let trust = mjfg_license::TrustStore::from_config(&bot.svc.trust_config()).unwrap();
        assert!(mjfg_license::DeviceKey::verify_for_device(
            &k.key,
            &trust,
            OFFLINE_HASH,
            now_secs()
        )
        .is_ok());
    }

    #[tokio::test]
    async fn a_new_device_id_does_not_change_an_open_order() {
        let (bot, api) = setup();
        bot.handle(msg(USER, &format!("/qurilma {}", dev_id())))
            .await;
        bot.handle(cb(USER, "buy:off_year")).await;
        let other = mjfg_license::DeviceId::from_hash("ffffffffffffffff00000000000000aa")
            .unwrap()
            .to_string();
        bot.handle(msg(USER, &format!("/qurilma {other}"))).await;
        let o = bot.svc.db.latest_pending_order(USER).unwrap().unwrap();
        assert_eq!(o.device_id.as_deref(), Some(dev_id().as_str()));
        assert!(texts_to(&api, USER).last().unwrap().contains("#1"));
    }

    #[tokio::test]
    async fn plans_list_marks_offline_plans() {
        let (bot, api) = setup();
        bot.handle(msg(USER, "/tariflar")).await;
        let t = texts_to(&api, USER).join("\n");
        assert!(
            t.contains("Oflayn — 1 oy") && t.contains("serversiz"),
            "{t}"
        );
    }

    #[tokio::test]
    async fn admin_can_issue_an_offline_key_only_with_a_device_id() {
        let (bot, api) = setup();
        bot.handle(msg(USER, "/start")).await;
        bot.handle(msg(ADMIN, &format!("/issue {USER} off_year")))
            .await;
        assert!(texts_to(&api, ADMIN).last().unwrap().contains("qurilma ID"));
        assert!(bot.svc.keys(None).unwrap().is_empty());
        bot.handle(msg(ADMIN, &format!("/issue {USER} off_year {}", dev_id())))
            .await;
        let k = bot.svc.keys(None).unwrap().remove(0);
        assert!(k.key.starts_with("MJFG2-"));
        assert!(texts_to(&api, USER).iter().any(|m| m.contains(&k.key)));
    }

    #[tokio::test]
    async fn key_card_shows_device_binding_for_offline_keys() {
        let (bot, api) = setup();
        bot.handle(msg(USER, "/start")).await;
        bot.svc
            .issue_device(USER as u64, "off_year", &dev_id(), "", "bot")
            .unwrap();
        bot.handle(msg(USER, "/kalitlarim")).await;
        let t = texts_to(&api, USER).last().unwrap().clone();
        assert!(
            t.contains(&dev_id()) && t.contains("internet shart emas"),
            "{t}"
        );
        assert!(!t.contains("Qurilmalar: 0/1"), "{t}");
    }

    #[tokio::test]
    async fn order_notice_links_to_the_customer_profile() {
        let (bot, api) = setup();
        bot.handle(cb(USER, "buy:pro_month")).await;
        let a = texts_to(&api, ADMIN)[0].clone();
        assert!(a.contains(&format!("tg://user?id={USER}")), "{a}");
    }
}
