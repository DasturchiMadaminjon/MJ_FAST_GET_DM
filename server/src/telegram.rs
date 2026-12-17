//! Haqiqiy Telegram Bot API mijozi (reqwest, long polling).
//! Token hech qachon logga yozilmaydi.

use std::time::Duration;

use async_trait::async_trait;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::bot::{BotIdentity, Keyboard, TelegramApi, Update};

pub struct HttpTelegram {
    client: reqwest::Client,
    base: String,
}

#[derive(Deserialize)]
struct TgResp<T> {
    ok: bool,
    result: Option<T>,
    description: Option<String>,
}

impl HttpTelegram {
    pub fn new(token: &str) -> Result<Self, String> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(60))
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self {
            client,
            base: format!("https://api.telegram.org/bot{token}"),
        })
    }

    async fn call<T: DeserializeOwned>(&self, method: &str, body: Value) -> Result<T, String> {
        let resp = self
            .client
            .post(format!("{}/{method}", self.base))
            .json(&body)
            .send()
            .await
            // URL ichida token bor — xato matnidan olib tashlaymiz
            .map_err(|e| format!("{method}: {}", e.without_url()))?;
        let r: TgResp<T> = resp
            .json()
            .await
            .map_err(|e| format!("{method}: {}", e.without_url()))?;
        if r.ok {
            r.result.ok_or_else(|| format!("{method}: bo'sh javob"))
        } else {
            Err(format!("{method}: {}", r.description.unwrap_or_default()))
        }
    }
}

#[async_trait]
impl TelegramApi for HttpTelegram {
    async fn get_me(&self) -> Result<BotIdentity, String> {
        #[derive(Deserialize)]
        struct Me {
            id: i64,
            #[serde(default)]
            username: String,
        }
        let me: Me = self.call("getMe", json!({})).await?;
        Ok(BotIdentity {
            id: me.id,
            username: me.username,
        })
    }

    async fn get_updates(&self, offset: i64, timeout_secs: u64) -> Result<Vec<Update>, String> {
        self.call(
            "getUpdates",
            json!({ "offset": offset, "timeout": timeout_secs, "allowed_updates": ["message", "callback_query"] }),
        )
        .await
    }

    async fn send(
        &self,
        chat_id: i64,
        html: &str,
        keyboard: Option<Keyboard>,
    ) -> Result<(), String> {
        let mut body = json!({
            "chat_id": chat_id,
            "text": html,
            "parse_mode": "HTML",
            "disable_web_page_preview": true
        });
        if let Some(kb) = keyboard {
            body["reply_markup"] = json!({ "inline_keyboard": kb });
        }
        self.call::<Value>("sendMessage", body).await.map(|_| ())
    }

    async fn answer_callback(&self, callback_id: &str, text: &str) -> Result<(), String> {
        self.call::<Value>(
            "answerCallbackQuery",
            json!({ "callback_query_id": callback_id, "text": text }),
        )
        .await
        .map(|_| ())
    }

    async fn copy_message(
        &self,
        to_chat: i64,
        from_chat: i64,
        message_id: i64,
    ) -> Result<(), String> {
        self.call::<Value>(
            "copyMessage",
            json!({ "chat_id": to_chat, "from_chat_id": from_chat, "message_id": message_id }),
        )
        .await
        .map(|_| ())
    }
}
