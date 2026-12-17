//! Bot boshqaruvchisi: tokenni **shifrlab saqlaydi** va botni server qayta
//! ishga tushmasdan **issiq ishga tushiradi / almashtiradi** (admin paneldagi
//! «Saqlash va botni ishga tushirish» tugmasi).
//!
//! Qoidalar:
//! - Token faqat `getMe` bilan tasdiqlangandan keyin saqlanadi; yaroqsiz token
//!   ishlab turgan botni to'xtatmaydi.
//! - Token bazada ochiq yozilmaydi (Argon2id + ChaCha20-Poly1305, kalit server
//!   shaxsiy kalitidan), logga, auditga va API javobiga tushmaydi.
//! - Manba ustuvorligi: panelda saqlangan token → `TELEGRAM_BOT_TOKEN` muhit o'zgaruvchisi.
//! - Bot almashganda (boshqa `getMe` id) Telegram `offset` nolga tushadi.

use std::sync::Arc;

use mjfg_license::api::BotStatus;
use mjfg_license::now_secs;
use mjfg_license::vault::{self, SealedSecret};
use tokio::sync::Mutex;
use tokio::task::JoinHandle;
use tracing::{info, warn};

use crate::bot::{self, Bot, BotIdentity, TelegramApi};
use crate::service::LicenseService;

const KV_TOKEN: &str = "bot_token_sealed";
const KV_BOT_ID: &str = "bot_id";
const KV_OFFSET: &str = "tg_offset";
const SECRET_PURPOSE: &str = "bot-token";

/// `TelegramApi` yasovchi (testlarda soxta).
pub trait ApiFactory: Send + Sync {
    fn build(&self, token: &str) -> Result<Arc<dyn TelegramApi>, String>;
}

/// Haqiqiy Telegram mijozi.
pub struct HttpFactory;

impl ApiFactory for HttpFactory {
    fn build(&self, token: &str) -> Result<Arc<dyn TelegramApi>, String> {
        Ok(Arc::new(crate::telegram::HttpTelegram::new(token)?))
    }
}

struct Inner {
    tasks: Vec<JoinHandle<()>>,
    status: BotStatus,
    /// Admin panelda qo'lda amal qildi (start/stop/almashtirish): fon qayta urinish to'xtaydi.
    manual: bool,
}

pub struct BotController {
    svc: Arc<LicenseService>,
    admins: Vec<i64>,
    payment_info: String,
    env_token: String,
    factory: Arc<dyn ApiFactory>,
    inner: Mutex<Inner>,
}

/// Token shakli (`<raqamlar>:<harf-raqam-_>`), tarmoqqa chiqishdan oldin.
pub fn token_shape_ok(t: &str) -> bool {
    let Some((id, secret)) = t.split_once(':') else {
        return false;
    };
    (5..=20).contains(&id.len())
        && id.chars().all(|c| c.is_ascii_digit())
        && (30..=80).contains(&secret.len())
        && secret
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

impl BotController {
    pub fn new(
        svc: Arc<LicenseService>,
        admins: Vec<i64>,
        payment_info: String,
        env_token: String,
        factory: Arc<dyn ApiFactory>,
    ) -> Arc<Self> {
        let status = BotStatus {
            has_env_token: !env_token.is_empty(),
            ..BotStatus::default()
        };
        Arc::new(Self {
            svc,
            admins,
            payment_info,
            env_token,
            factory,
            inner: Mutex::new(Inner {
                tasks: Vec::new(),
                status,
                manual: false,
            }),
        })
    }

    fn has_saved(&self) -> bool {
        self.svc.db.kv_get(KV_TOKEN).ok().flatten().is_some()
    }

    fn snapshot(&self, g: &Inner) -> BotStatus {
        let mut st = g.status.clone();
        st.has_saved_token = self.has_saved();
        st
    }

    pub async fn status(&self) -> BotStatus {
        let g = self.inner.lock().await;
        self.snapshot(&g)
    }

    /// Saqlangan tokenni ochadi. `Ok(None)` — saqlanmagan.
    fn saved_token(&self) -> Result<Option<String>, String> {
        let Some(raw) = self.svc.db.kv_get(KV_TOKEN).map_err(|e| e.to_string())? else {
            return Ok(None);
        };
        let fail = || {
            "saqlangan tokenni ochib bo'lmadi (server kaliti o'zgargan yoki baza buzilgan)"
                .to_string()
        };
        let sealed: SealedSecret = serde_json::from_str(&raw).map_err(|_| fail())?;
        let bytes =
            vault::open(&self.svc.secret_password(SECRET_PURPOSE), &sealed).map_err(|_| fail())?;
        String::from_utf8(bytes).map(Some).map_err(|_| fail())
    }

    fn store_token(&self, token: &str) -> Result<(), String> {
        let sealed = vault::seal(&self.svc.secret_password(SECRET_PURPOSE), token.as_bytes())
            .map_err(|e| e.to_string())?;
        let json = serde_json::to_string(&sealed).map_err(|e| e.to_string())?;
        self.svc
            .db
            .kv_set(KV_TOKEN, &json)
            .map_err(|e| e.to_string())
    }

    /// Tokenni `getMe` bilan tekshiradi; xato matnidan tokenni olib tashlaydi.
    async fn verify(&self, token: &str) -> Result<(Arc<dyn TelegramApi>, BotIdentity), String> {
        let scrub = |e: String| e.replace(token, "***");
        let api = self.factory.build(token).map_err(scrub)?;
        let me = api
            .get_me()
            .await
            .map_err(|e| format!("Telegram tokenni qabul qilmadi: {}", scrub(e)))?;
        Ok((api, me))
    }

    /// Eski polling vazifalarini to'xtatib, yangisini ishga tushiradi.
    fn spawn(&self, g: &mut Inner, api: Arc<dyn TelegramApi>, me: &BotIdentity, source: &str) {
        for t in g.tasks.drain(..) {
            t.abort();
        }
        // Boshqa bot: eski botning yangilanish raqami yangisiga mos kelmaydi.
        let id = me.id.to_string();
        if self.svc.db.kv_get(KV_BOT_ID).ok().flatten().as_deref() != Some(id.as_str()) {
            let _ = self.svc.db.kv_set(KV_OFFSET, "0");
            let _ = self.svc.db.kv_set(KV_BOT_ID, &id);
        }
        let b = Arc::new(Bot::new(
            api,
            self.svc.clone(),
            self.admins.clone(),
            self.payment_info.clone(),
        ));
        g.tasks.push(tokio::spawn(bot::run_jobs(b.clone())));
        g.tasks.push(tokio::spawn(bot::run(b)));
        g.status = BotStatus {
            running: true,
            username: me.username.clone(),
            source: source.into(),
            has_saved_token: self.has_saved(),
            has_env_token: !self.env_token.is_empty(),
            last_error: String::new(),
            started_at: now_secs(),
        };
        info!(bot = %me.username, source, "Telegram bot ishga tushdi");
    }

    /// Server yoqilganda: saqlangan (panel) token, bo'lmasa muhit tokeni.
    pub async fn start_saved(&self) -> BotStatus {
        let mut g = self.inner.lock().await;
        let mut warning = String::new();
        let candidate = match self.saved_token() {
            Ok(Some(t)) => Some((t, "panel")),
            Ok(None) => None,
            Err(e) => {
                warn!(error = %e, "bot tokeni ochilmadi");
                warning = e;
                None
            }
        };
        let candidate = candidate
            .or_else(|| (!self.env_token.is_empty()).then(|| (self.env_token.clone(), "env")));
        match candidate {
            Some((token, source)) => match self.verify(&token).await {
                Ok((api, me)) => {
                    self.spawn(&mut g, api, &me, source);
                    g.status.last_error = warning;
                }
                Err(e) => {
                    warn!(error = %e, source, "bot ishga tushmadi");
                    g.status.last_error = e;
                }
            },
            None => g.status.last_error = warning,
        }
        self.snapshot(&g)
    }

    /// Panelning «yoqish» tugmasi tokensiz: saqlangan (yoki muhit) tokendan ishga tushiradi.
    pub async fn start(&self) -> Result<BotStatus, String> {
        self.inner.lock().await.manual = true;
        let st = self.start_saved().await;
        if st.running {
            return Ok(st);
        }
        Err(if st.last_error.is_empty() {
            "bot tokeni yo'q: avval tokenni kiriting".to_string()
        } else {
            st.last_error
        })
    }

    /// Server yoqilganda: tarmoq hali tayyor bo'lmasa, `attempts` martagacha `every` oraliqda
    /// qayta uriniladi. Admin panelda qo'lda amal qilinsa — to'xtaydi.
    pub async fn boot(self: Arc<Self>, every: std::time::Duration, attempts: u32) {
        for i in 0..attempts {
            let st = self.start_saved().await;
            let g = self.inner.lock().await;
            let has_source = st.has_saved_token || st.has_env_token;
            if st.running || !has_source || g.manual {
                return;
            }
            drop(g);
            if i + 1 < attempts {
                tokio::time::sleep(every).await;
            }
        }
    }

    /// Panel: tokenni tekshiradi, shifrlab saqlaydi va botni (qayta) ishga tushiradi.
    /// Yaroqsiz token hech narsani o'zgartirmaydi (ishlab turgan bot davom etadi).
    pub async fn apply_token(&self, token: &str) -> Result<BotStatus, String> {
        let token = token.trim();
        let mut g = self.inner.lock().await;
        g.manual = true;
        let checked = async {
            if !token_shape_ok(token) {
                return Err(
                    "token shakli noto'g'ri: BotFather bergan matnni to'liq joylang (123456789:AA…)"
                        .to_string(),
                );
            }
            let (api, me) = self.verify(token).await?;
            self.store_token(token)?;
            Ok((api, me))
        }
        .await;
        match checked {
            Ok((api, me)) => {
                self.spawn(&mut g, api, &me, "panel");
                self.svc.db.audit(
                    "admin_panel",
                    "bot_token_saved",
                    &format!("bot=@{} id={}", me.username, me.id),
                );
                Ok(self.snapshot(&g))
            }
            Err(e) => {
                g.status.last_error = e.clone();
                Err(e)
            }
        }
    }

    fn halt(g: &mut Inner) {
        for t in g.tasks.drain(..) {
            t.abort();
        }
        g.status.running = false;
        g.status.started_at = 0;
    }

    /// Polling ni to'xtatadi (token saqlanib qoladi).
    pub async fn stop(&self) -> BotStatus {
        let mut g = self.inner.lock().await;
        g.manual = true;
        Self::halt(&mut g);
        self.svc.db.audit("admin_panel", "bot_stopped", "");
        self.snapshot(&g)
    }

    /// Botni to'xtatadi va saqlangan tokenni o'chiradi.
    pub async fn forget(&self) -> BotStatus {
        let mut g = self.inner.lock().await;
        g.manual = true;
        Self::halt(&mut g);
        let _ = self.svc.db.kv_delete(KV_TOKEN);
        self.svc.db.audit("admin_panel", "bot_token_removed", "");
        g.status.username.clear();
        g.status.source.clear();
        self.snapshot(&g)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::bot::{Keyboard, Update};
    use crate::db::Db;
    use async_trait::async_trait;
    use mjfg_license::KeyPair;
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex as StdMutex;
    use std::time::Duration;

    pub(crate) const T1: &str = concat!("1234567890", ":AAH-test_token_one_aaaaaaaaaaaaaaaaaaaa");
    const T2: &str = concat!("9876543210", ":AAH-test_token_two_bbbbbbbbbbbbbbbbbbbb");
    const TENV: &str = concat!("5555555555", ":AAH-test_token_env_cccccccccccccccccccc");

    #[derive(Default)]
    pub(crate) struct MockApi {
        polls: AtomicUsize,
        me: StdMutex<Option<Result<BotIdentity, String>>>,
    }

    #[async_trait]
    impl TelegramApi for MockApi {
        async fn get_me(&self) -> Result<BotIdentity, String> {
            self.me
                .lock()
                .unwrap()
                .clone()
                .unwrap_or_else(|| Err("401 Unauthorized".into()))
        }
        async fn get_updates(&self, _: i64, _: u64) -> Result<Vec<Update>, String> {
            self.polls.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(5)).await;
            Ok(vec![])
        }
        async fn send(&self, _: i64, _: &str, _: Option<Keyboard>) -> Result<(), String> {
            Ok(())
        }
        async fn answer_callback(&self, _: &str, _: &str) -> Result<(), String> {
            Ok(())
        }
        async fn copy_message(&self, _: i64, _: i64, _: i64) -> Result<(), String> {
            Ok(())
        }
    }

    /// token → (getMe javobi); har chaqirilgan `build` yozib boriladi.
    #[derive(Default)]
    pub(crate) struct MockFactory {
        known: StdMutex<HashMap<String, BotIdentity>>,
        built: StdMutex<Vec<(String, Arc<MockApi>)>>,
    }

    impl MockFactory {
        pub(crate) fn with(tokens: &[(&str, i64, &str)]) -> Arc<Self> {
            let f = Self::default();
            for (t, id, u) in tokens {
                f.known.lock().unwrap().insert(
                    (*t).into(),
                    BotIdentity {
                        id: *id,
                        username: (*u).into(),
                    },
                );
            }
            Arc::new(f)
        }
        fn builds(&self) -> usize {
            self.built.lock().unwrap().len()
        }
        fn api_for(&self, token: &str) -> Arc<MockApi> {
            self.built
                .lock()
                .unwrap()
                .iter()
                .rev()
                .find(|(t, _)| t == token)
                .map(|(_, a)| a.clone())
                .expect("api yaratilmagan")
        }
    }

    impl ApiFactory for MockFactory {
        fn build(&self, token: &str) -> Result<Arc<dyn TelegramApi>, String> {
            let api = Arc::new(MockApi::default());
            *api.me.lock().unwrap() = self.known.lock().unwrap().get(token).cloned().map(Ok);
            self.built.lock().unwrap().push((token.into(), api.clone()));
            Ok(api)
        }
    }

    fn svc_with(key: KeyPair) -> Arc<LicenseService> {
        let db = Arc::new(Db::open_in_memory().unwrap());
        Arc::new(LicenseService::new(db, key, &[], 7).unwrap())
    }

    fn ctl(f: &Arc<MockFactory>, env: &str) -> (Arc<BotController>, Arc<LicenseService>) {
        let svc = svc_with(KeyPair::generate());
        (ctl_on(&svc, f, env), svc)
    }

    fn ctl_on(svc: &Arc<LicenseService>, f: &Arc<MockFactory>, env: &str) -> Arc<BotController> {
        BotController::new(
            svc.clone(),
            vec![1],
            "karta".into(),
            env.into(),
            f.clone() as Arc<dyn ApiFactory>,
        )
    }

    async fn settle() {
        tokio::time::sleep(Duration::from_millis(60)).await;
    }

    #[test]
    fn token_shape_accepts_real_looking_and_rejects_garbage() {
        assert!(token_shape_ok(T1));
        for bad in [
            "",
            "abc",
            "123:short",
            "12345:has space aaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            concat!("x234567890", ":AAH-test_token_one_aaaaaaaaaaaaaaaaaaaa"),
            concat!("1234567890", ":AAH-test_token_one_aaaaaaaaaaaaaaaaaaaa\n"),
        ] {
            assert!(!token_shape_ok(bad), "{bad:?}");
        }
    }

    #[tokio::test]
    async fn bad_token_shape_is_rejected_without_any_network_call() {
        let f = MockFactory::with(&[]);
        let (c, svc) = ctl(&f, "");
        let e = c.apply_token("not-a-token").await.unwrap_err();
        assert!(e.contains("shakli"), "{e}");
        assert_eq!(f.builds(), 0);
        assert!(svc.db.kv_get(KV_TOKEN).unwrap().is_none());
    }

    #[tokio::test]
    async fn unknown_token_is_not_saved_and_does_not_start() {
        let f = MockFactory::with(&[]);
        let (c, svc) = ctl(&f, "");
        let e = c.apply_token(T1).await.unwrap_err();
        assert!(e.contains("Telegram"), "{e}");
        assert!(!e.contains(T1), "xatoda token bo'lmasin");
        assert!(svc.db.kv_get(KV_TOKEN).unwrap().is_none());
        let st = c.status().await;
        assert!(!st.running && !st.has_saved_token);
        assert!(!st.last_error.is_empty() && !st.last_error.contains(T1));
    }

    #[tokio::test]
    async fn valid_token_starts_polling_and_is_stored_encrypted() {
        let f = MockFactory::with(&[(T1, 1234567890, "mj_bot")]);
        let (c, svc) = ctl(&f, "");
        let st = c.apply_token(&format!("  {T1}\n")).await.unwrap();
        assert!(st.running && st.has_saved_token);
        assert_eq!(
            (st.username.as_str(), st.source.as_str()),
            ("mj_bot", "panel")
        );
        assert!(st.started_at > 0 && st.last_error.is_empty());
        settle().await;
        assert!(
            f.api_for(T1).polls.load(Ordering::SeqCst) > 0,
            "polling ketmadi"
        );

        // bazada ochiq ko'rinmaydi
        let raw = svc.db.kv_get(KV_TOKEN).unwrap().unwrap();
        assert!(!raw.contains(T1) && !raw.contains("AAH-test"), "{raw}");
        // holat JSON'ida ham, auditda ham yo'q
        assert!(!serde_json::to_string(&st).unwrap().contains("AAH-test"));
        assert!(!svc.db.audit_text().contains("AAH-test"));
        assert!(svc.db.audit_text().contains("bot_token_saved"));
    }

    #[tokio::test]
    async fn replacing_token_stops_old_bot_and_starts_new_without_restart() {
        let f = MockFactory::with(&[(T1, 111_111_111, "old_bot"), (T2, 222_222_222, "new_bot")]);
        let (c, _svc) = ctl(&f, "");
        c.apply_token(T1).await.unwrap();
        settle().await;
        let st = c.apply_token(T2).await.unwrap();
        assert_eq!(st.username, "new_bot");
        let old = f.api_for(T1);
        settle().await;
        let before = old.polls.load(Ordering::SeqCst);
        settle().await;
        assert_eq!(
            before,
            old.polls.load(Ordering::SeqCst),
            "eski bot hamon so'rayapti"
        );
        assert!(f.api_for(T2).polls.load(Ordering::SeqCst) > 0);
    }

    #[tokio::test]
    async fn failed_replacement_keeps_the_running_bot_and_the_old_token() {
        let f = MockFactory::with(&[(T1, 111_111_111, "old_bot")]);
        let (c, svc) = ctl(&f, "");
        c.apply_token(T1).await.unwrap();
        let sealed = svc.db.kv_get(KV_TOKEN).unwrap();
        assert!(c.apply_token(T2).await.is_err()); // T2 — yaroqsiz (getMe xato)
        let st = c.status().await;
        assert!(st.running && st.username == "old_bot", "{st:?}");
        assert!(!st.last_error.is_empty());
        assert_eq!(svc.db.kv_get(KV_TOKEN).unwrap(), sealed);
        let polls = f.api_for(T1).polls.load(Ordering::SeqCst);
        settle().await;
        assert!(
            f.api_for(T1).polls.load(Ordering::SeqCst) > polls,
            "eski bot to'xtab qoldi"
        );
    }

    #[tokio::test]
    async fn offset_resets_only_when_the_bot_changes() {
        let f = MockFactory::with(&[(T1, 111_111_111, "a"), (T2, 222_222_222, "b")]);
        let (c, svc) = ctl(&f, "");
        c.apply_token(T1).await.unwrap();
        svc.db.kv_set(KV_OFFSET, "777").unwrap();
        c.apply_token(T1).await.unwrap(); // o'sha bot
        assert_eq!(svc.db.kv_get(KV_OFFSET).unwrap().as_deref(), Some("777"));
        c.apply_token(T2).await.unwrap(); // boshqa bot
        assert_eq!(svc.db.kv_get(KV_OFFSET).unwrap().as_deref(), Some("0"));
    }

    #[tokio::test]
    async fn start_saved_prefers_panel_token_then_env_then_nothing() {
        let f = MockFactory::with(&[
            (T1, 111_111_111, "panel_bot"),
            (TENV, 555_555_555, "env_bot"),
        ]);
        let svc = svc_with(KeyPair::generate());
        // 1) hech narsa yo'q
        let c0 = ctl_on(&svc, &f, "");
        let st = c0.start_saved().await;
        assert!(!st.running && st.last_error.is_empty() && !st.has_saved_token);
        // 2) faqat env
        let c1 = ctl_on(&svc, &f, TENV);
        let st = c1.start_saved().await;
        assert!(st.running && st.source == "env" && st.has_env_token && st.username == "env_bot");
        // 3) panel + env: panel ustun
        c1.apply_token(T1).await.unwrap();
        let c2 = ctl_on(&svc, &f, TENV);
        let st = c2.start_saved().await;
        assert!(
            st.running && st.source == "panel" && st.username == "panel_bot",
            "{st:?}"
        );
    }

    #[tokio::test]
    async fn saved_token_survives_a_restart_and_wrong_server_key_cannot_open_it() {
        let f = MockFactory::with(&[(T1, 111_111_111, "a")]);
        let key = KeyPair::generate();
        let db = Arc::new(Db::open_in_memory().unwrap());
        let svc = Arc::new(LicenseService::new(db.clone(), key.clone(), &[], 7).unwrap());
        ctl_on(&svc, &f, "").apply_token(T1).await.unwrap();
        // xuddi shu kalit: ochiladi
        let again = Arc::new(LicenseService::new(db.clone(), key, &[], 7).unwrap());
        assert!(ctl_on(&again, &f, "").start_saved().await.running);
        // boshqa kalit (faqat baza nusxasi o'g'irlangan): ochilmaydi, xato aytiladi
        let other = Arc::new(LicenseService::new(db, KeyPair::generate(), &[], 7).unwrap());
        let st = ctl_on(&other, &f, "").start_saved().await;
        assert!(
            !st.running && st.has_saved_token && st.last_error.contains("ochib bo'lmadi"),
            "{st:?}"
        );
    }

    #[tokio::test]
    async fn stop_keeps_the_token_and_forget_removes_it() {
        let f = MockFactory::with(&[(T1, 111_111_111, "a")]);
        let (c, svc) = ctl(&f, "");
        c.apply_token(T1).await.unwrap();
        let st = c.stop().await;
        assert!(!st.running && st.has_saved_token);
        let polls = f.api_for(T1).polls.load(Ordering::SeqCst);
        settle().await;
        assert_eq!(
            polls,
            f.api_for(T1).polls.load(Ordering::SeqCst),
            "stop ishlamadi"
        );
        // qayta ishga tushirish: saqlangan tokendan
        assert!(c.start_saved().await.running);
        let st = c.forget().await;
        assert!(!st.running && !st.has_saved_token);
        assert!(svc.db.kv_get(KV_TOKEN).unwrap().is_none());
    }

    #[tokio::test]
    async fn boot_retries_until_the_network_is_ready() {
        let f = MockFactory::with(&[]);
        let (c, _svc) = ctl(&f, TENV);
        let f2 = f.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(40)).await;
            f2.known.lock().unwrap().insert(
                TENV.into(),
                BotIdentity {
                    id: 555_555_555,
                    username: "env_bot".into(),
                },
            );
        });
        c.clone().boot(Duration::from_millis(10), 50).await;
        let st = c.status().await;
        assert!(st.running && st.source == "env", "{st:?}");
        assert!(f.builds() > 1, "qayta urinish bo'lmadi");
    }

    #[tokio::test]
    async fn boot_gives_up_when_nothing_is_configured() {
        let f = MockFactory::with(&[]);
        let (c, _svc) = ctl(&f, "");
        c.clone().boot(Duration::from_millis(10), 50).await;
        assert_eq!(f.builds(), 0);
        assert!(!c.status().await.running);
    }

    #[tokio::test]
    async fn boot_stops_retrying_after_a_manual_action() {
        let f = MockFactory::with(&[]);
        let (c, _svc) = ctl(&f, TENV);
        let c2 = c.clone();
        let h = tokio::spawn(async move { c2.boot(Duration::from_millis(10), 500).await });
        tokio::time::sleep(Duration::from_millis(35)).await;
        c.stop().await;
        tokio::time::timeout(Duration::from_millis(500), h)
            .await
            .expect("boot to'xtamadi")
            .unwrap();
        let n = f.builds();
        tokio::time::sleep(Duration::from_millis(60)).await;
        assert_eq!(n, f.builds(), "stop dan keyin ham urinmoqda");
    }

    #[tokio::test]
    async fn start_without_token_reports_a_clear_error() {
        let f = MockFactory::with(&[]);
        let (c, _svc) = ctl(&f, "");
        let e = c.start().await.unwrap_err();
        assert!(e.contains("token"), "{e}");
    }
}
