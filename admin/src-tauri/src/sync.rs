//! Litsenziya serverining admin API mijozi.

use std::time::Duration;

use mjfg_license::api::{
    ApiError, BotStatus, ImportKey, ImportKeysRequest, ImportKeysResponse, KeyRecord, OrderView,
    PlansPayload, RevokeRequest, SettingsPayload, Stats,
};
use mjfg_license::PlanTemplate;
use serde::de::DeserializeOwned;
use serde::Serialize;

pub struct ServerClient {
    base: String,
    token: String,
    http: reqwest::Client,
}

impl ServerClient {
    pub fn new(base: &str, token: &str) -> Result<Self, String> {
        let base = base.trim().trim_end_matches('/').to_string();
        if !(base.starts_with("https://") || base.starts_with("http://")) {
            return Err("server manzili http:// yoki https:// bilan boshlanishi kerak".into());
        }
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self {
            base,
            token: token.to_string(),
            http,
        })
    }

    async fn send<T: DeserializeOwned>(
        &self,
        rb: reqwest::RequestBuilder,
    ) -> Result<Option<T>, String> {
        let resp = rb
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|e| format!("serverga ulanib bo'lmadi: {}", e.without_url()))?;
        let status = resp.status();
        if status == reqwest::StatusCode::NO_CONTENT {
            return Ok(None);
        }
        if !status.is_success() {
            let err = resp
                .json::<ApiError>()
                .await
                .map(|e| e.message)
                .unwrap_or_default();
            return Err(format!("server xatosi {}: {err}", status.as_u16()));
        }
        resp.json::<T>().await.map(Some).map_err(|e| e.to_string())
    }

    async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, String> {
        self.send(self.http.get(format!("{}{path}", self.base)))
            .await?
            .ok_or_else(|| "bo'sh javob".into())
    }

    async fn post<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<Option<T>, String> {
        self.send(self.http.post(format!("{}{path}", self.base)).json(body))
            .await
    }

    pub async fn stats(&self) -> Result<Stats, String> {
        self.get("/admin/v1/stats").await
    }

    pub async fn keys(&self) -> Result<Vec<KeyRecord>, String> {
        self.get("/admin/v1/keys").await
    }

    pub async fn import(&self, keys: Vec<ImportKey>) -> Result<ImportKeysResponse, String> {
        self.post("/admin/v1/keys/import", &ImportKeysRequest { keys })
            .await?
            .ok_or_else(|| "bo'sh javob".into())
    }

    pub async fn revoke(&self, key_id: &str, reason: &str) -> Result<(), String> {
        self.post::<_, serde_json::Value>(
            &format!("/admin/v1/keys/{key_id}/revoke"),
            &RevokeRequest {
                reason: reason.into(),
            },
        )
        .await
        .map(|_| ())
    }

    pub async fn unrevoke(&self, key_id: &str) -> Result<(), String> {
        self.post::<_, serde_json::Value>(
            &format!("/admin/v1/keys/{key_id}/unrevoke"),
            &serde_json::json!({}),
        )
        .await
        .map(|_| ())
    }

    pub async fn remove_device(&self, key_id: &str, device_hash: &str) -> Result<(), String> {
        self.send::<serde_json::Value>(self.http.delete(format!(
            "{}/admin/v1/keys/{key_id}/devices/{device_hash}",
            self.base
        )))
        .await
        .map(|_| ())
    }

    pub async fn put_plans(&self, plans: Vec<PlanTemplate>) -> Result<(), String> {
        self.send::<serde_json::Value>(
            self.http
                .put(format!("{}/admin/v1/plans", self.base))
                .json(&PlansPayload { plans }),
        )
        .await
        .map(|_| ())
    }

    pub async fn orders(&self) -> Result<Vec<OrderView>, String> {
        self.get("/admin/v1/orders?limit=200").await
    }

    /// Buyurtmani tasdiqlaydi (`approve = true`) yoki rad etadi.
    pub async fn decide_order(&self, id: i64, approve: bool) -> Result<OrderView, String> {
        let verb = if approve { "approve" } else { "reject" };
        self.post(
            &format!("/admin/v1/orders/{id}/{verb}"),
            &serde_json::json!({}),
        )
        .await?
        .ok_or_else(|| "bo'sh javob".into())
    }

    pub async fn settings(&self) -> Result<SettingsPayload, String> {
        self.get("/admin/v1/settings").await
    }

    pub async fn put_settings(&self, p: &SettingsPayload) -> Result<SettingsPayload, String> {
        self.send(
            self.http
                .put(format!("{}/admin/v1/settings", self.base))
                .json(p),
        )
        .await?
        .ok_or_else(|| "bo'sh javob".into())
    }

    // ── Telegram bot (token serverda shifrlab saqlanadi) ──
    pub async fn bot_status(&self) -> Result<BotStatus, String> {
        self.get("/admin/v1/bot").await
    }

    /// Token berilsa — tekshirib, saqlab, botni (qayta) ishga tushiradi; bo'sh bo'lsa —
    /// saqlangan tokendan yoqadi.
    pub async fn bot_start(&self, token: Option<&str>) -> Result<BotStatus, String> {
        self.post(
            "/admin/v1/bot/start",
            &serde_json::json!({ "token": token.unwrap_or("") }),
        )
        .await?
        .ok_or_else(|| "bo'sh javob".into())
    }

    pub async fn bot_stop(&self) -> Result<BotStatus, String> {
        self.post("/admin/v1/bot/stop", &serde_json::json!({}))
            .await?
            .ok_or_else(|| "bo'sh javob".into())
    }

    /// Botni to'xtatadi va serverdagi saqlangan tokenni o'chiradi.
    pub async fn bot_forget(&self) -> Result<BotStatus, String> {
        self.send(
            self.http
                .delete(format!("{}/admin/v1/bot/token", self.base)),
        )
        .await?
        .ok_or_else(|| "bo'sh javob".into())
    }
}
