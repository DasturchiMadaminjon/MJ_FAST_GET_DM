//! Telegram bot: obuna sotish, kalitlarni ko'rish (foydalanuvchi) va boshqaruv (admin).
//!
//! Foydalanuvchi buyruqlari: `/start`, `/tariflar`, `/sinov`, `/kalitlarim`, `/id`, `/yordam`
//! Admin buyruqlari: `/admin`, `/issue <tg_id> <tarif> [kun]`, `/revoke <key_id> [sabab]`,
//! `/unrevoke <key_id>`, `/info <key_id>`, `/reset <key_id>`, `/orders`, `/stats`, `/plans`
//!
//! Xavfsizlik: faqat shaxsiy chatlar (guruhda kalit oshkor bo'lmasin), admin
//! amallari faqat `TELEGRAM_ADMIN_IDS` ro'yxatidagilar uchun.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use mjfg_license::api::KeyRecord;
use mjfg_license::{now_secs, PlanTemplate};
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

use crate::db::BotUser;
use crate::service::{LicenseService, ServiceError};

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

/// Telegram API abstraksiyasi (testlarda soxta implementatsiya).
#[async_trait]
pub trait TelegramApi: Send + Sync {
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

fn key_card(k: &KeyRecord, with_key: bool) -> String {
    let mut s = format!(
        "<b>{}</b> — {}\nID: <code>{}</code>\nMuddat: {}\nQurilmalar: {}/{}",
        esc(&k.plan_name),
        status_of(k),
        k.key_id,
        fmt_date(k.expires_at),
        k.devices.len(),
        k.limits.max_devices
    );
    if with_key {
        s.push_str(&format!("\n\n<code>{}</code>", esc(&k.key)));
    }
    s
}

fn user_label(u: &BotUser) -> String {
    let at = u
        .username
        .as_deref()
        .map(|n| format!(" @{}", esc(n)))
        .unwrap_or_default();
    format!("{}{} (<code>{}</code>)", esc(&u.first_name), at, u.tg_id)
}

const HELP: &str = "<b>MJ Fast Get DM — obuna boti</b>\n\n\
/tariflar — tariflar va sotib olish\n\
/sinov — bepul sinov kaliti\n\
/kalitlarim — kalitlarim va qurilmalarim\n\
/id — Telegram ID'm\n\
/yordam — yordam\n\n\
<b>Kalitni faollashtirish:</b> dasturda <i>🔑 Obuna</i> → kalitni joylang → <i>Faollashtirish</i>.";

const ADMIN_HELP: &str = "<b>Admin buyruqlari</b>\n\n\
/issue &lt;tg_id&gt; &lt;tarif&gt; [kun] — kalit chiqarish\n\
/revoke &lt;key_id&gt; [sabab] — bekor qilish\n\
/unrevoke &lt;key_id&gt; — tiklash\n\
/info &lt;key_id&gt; — kalit va qurilmalar\n\
/reset &lt;key_id&gt; — qurilmalarni tozalash\n\
/orders — kutilayotgan buyurtmalar\n\
/stats — statistika\n\
/plans — tariflar kodlari";

// ───────────────────────── bot mantiqi ─────────────────────────

pub struct Bot {
    api: Arc<dyn TelegramApi>,
    svc: Arc<LicenseService>,
    admins: Vec<i64>,
    payment_info: String,
}

impl Bot {
    pub fn new(
        api: Arc<dyn TelegramApi>,
        svc: Arc<LicenseService>,
        admins: Vec<i64>,
        payment_info: String,
    ) -> Self {
        Self {
            api,
            svc,
            admins,
            payment_info,
        }
    }

    fn is_admin(&self, id: i64) -> bool {
        self.admins.contains(&id)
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
        for a in &self.admins {
            let _ = self.api.send(*a, html, kb.clone()).await;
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
            return self
                .say(
                    chat,
                    "Buyruqni tanlang: /tariflar, /sinov, /kalitlarim yoki /yordam",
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
                self.show_plans(chat).await;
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
            "/yordam" | "/help" => self.say(chat, HELP).await,
            c if self.is_admin(from.id) => self.admin_command(c, &args, chat, from.id).await,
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
            text.push_str(&format!(
                "\n• <b>{}</b> — {}\n   {}, {} ta qurilma, {} ulanish{}",
                esc(&p.name),
                esc(&p.price),
                days,
                p.limits.max_devices,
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
            let mut card = key_card(k, true);
            for d in &k.devices {
                card.push_str(&format!(
                    "\n💻 {} — oxirgi: {}",
                    esc(&d.device_name),
                    fmt_date(d.last_seen)
                ));
            }
            self.say(chat, &card).await;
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
        let Ok(id) = self.svc.db.create_order(user.tg_id, &plan.code) else {
            return self
                .say(chat, "Buyurtma yaratilmadi, keyinroq urinib ko'ring.")
                .await;
        };
        self.say(
            chat,
            &format!(
                "🧾 <b>Buyurtma #{id}</b>\nTarif: {}\nNarx: {}\n\n{}\n\nTo'lovdan so'ng <b>chek rasmini shu chatga yuboring</b>. Admin tasdiqlagach, kalit avtomatik keladi.",
                esc(&plan.name),
                esc(&plan.price),
                esc(&self.payment_info)
            ),
        )
        .await;
        self.notify_admins(
            &format!(
                "🆕 <b>Buyurtma #{id}</b>\n{}\nTarif: {} — {}",
                user_label(user),
                esc(&plan.name),
                esc(&plan.price)
            ),
            Some(vec![vec![
                btn("✅ Tasdiqlash", &format!("ok:{id}")),
                btn("❌ Rad etish", &format!("no:{id}")),
            ]]),
        )
        .await;
    }

    async fn on_receipt(&self, user: &BotUser, chat: i64, message_id: i64) {
        let Ok(Some(order)) = self.svc.db.latest_pending_order(user.tg_id) else {
            return self
                .say(chat, "Avval /tariflar orqali tarif tanlang.")
                .await;
        };
        for a in &self.admins {
            let _ = self.api.copy_message(*a, chat, message_id).await;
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

    async fn decide(&self, admin_id: i64, chat: i64, order_id: i64, approve: bool) {
        if !self.is_admin(admin_id) {
            return self.say(chat, "Ruxsat yo'q.").await;
        }
        let Ok(Some(order)) = self.svc.db.get_order(order_id) else {
            return self.say(chat, "Buyurtma topilmadi.").await;
        };
        let status = if approve { "approved" } else { "rejected" };
        if !self
            .svc
            .db
            .decide_order(order_id, status, admin_id, None)
            .unwrap_or(false)
        {
            return self
                .say(
                    chat,
                    &format!("Buyurtma #{order_id} allaqachon ko'rib chiqilgan."),
                )
                .await;
        }
        if !approve {
            self.say(
                order.tg_id,
                &format!(
                    "❌ Buyurtma #{order_id} rad etildi. Savollar bo'lsa admin bilan bog'laning."
                ),
            )
            .await;
            return self
                .say(chat, &format!("Buyurtma #{order_id} rad etildi."))
                .await;
        }
        match self.svc.issue(
            order.tg_id as u64,
            &order.plan_code,
            None,
            &format!("buyurtma #{order_id}"),
            "bot",
        ) {
            Ok(k) => {
                let _ = self.svc.db.set_order_key(order_id, &k.key_id);
                self.say(
                    order.tg_id,
                    &format!(
                        "🎉 To'lov tasdiqlandi! Kalitingiz:\n\n{}",
                        key_card(&k, true)
                    ),
                )
                .await;
                self.say(
                    chat,
                    &format!(
                        "✅ #{order_id} tasdiqlandi. Kalit ID: <code>{}</code>",
                        k.key_id
                    ),
                )
                .await;
            }
            Err(e) => {
                self.say(
                    chat,
                    &format!("Kalit chiqarilmadi: {}", esc(&e.to_string())),
                )
                .await
            }
        }
    }

    async fn admin_command(&self, cmd: &str, args: &[&str], chat: i64, admin: i64) {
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
                let days = args.get(2).and_then(|s| s.parse().ok());
                match self.svc.issue(uid, code, days, &format!("admin {admin}"), &actor) {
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
                    let mut s = key_card(&k, false);
                    s.push_str(&format!("\nFoydalanuvchi: <code>{}</code>\nManba: {} / {}", k.user_id, k.issuer, k.created_via));
                    if let Some(r) = k.revoke_reason.as_deref().filter(|r| !r.is_empty()) {
                        s.push_str(&format!("\nSabab: {}", esc(r)));
                    }
                    for d in &k.devices {
                        s.push_str(&format!("\n💻 {} v{} — {}", esc(&d.device_name), esc(&d.app_version), fmt_date(d.last_seen)));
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
                        self.say_kb(
                            chat,
                            &format!("#{} — {} — <code>{}</code> — {}", o.id, who, esc(&o.plan_code), fmt_date(o.created_at)),
                            vec![vec![btn("✅", &format!("ok:{}", o.id)), btn("❌", &format!("no:{}", o.id))]],
                        )
                        .await;
                    }
                    return;
                }
            }
            _ => "Noma'lum buyruq. /admin".into(),
        };
        self.say(chat, &text).await;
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
}
