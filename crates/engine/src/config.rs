//! Dvigatel sozlamalari va so'rov konteksti.

use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderValue, ACCEPT_ENCODING};
use serde::{Deserialize, Serialize};

use crate::error::Result;

/// Bitta diskka yozish bo'lagining maksimal hajmi (bayt).
///
/// **Invariant:** `min_split_bytes >= 4 * MAX_WRITE`. Bu segment bo'linayotganda
/// "yo'ldagi" (hali yozilayotgan) bo'lak yangi segmentga tushib qolmasligini
/// kafolatlaydi. Batafsil: `GENETIC_CODE.md`.
pub const MAX_WRITE: usize = 256 * 1024;

/// Standart User-Agent.
pub const DEFAULT_USER_AGENT: &str = concat!("MJFastGetDM/", env!("CARGO_PKG_VERSION"));

/// Dvigatel sozlamalari.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct EngineConfig {
    /// Bitta yuklash uchun parallel ulanishlar soni (1..=32).
    pub connections: usize,
    /// Segment bo'linishi uchun minimal qolgan hajm (bayt).
    pub min_split_bytes: u64,
    /// Bitta segment uchun qayta urinishlar soni.
    pub max_retries: u32,
    /// HTTP User-Agent.
    pub user_agent: String,
    /// Ulanish timeout (soniya).
    pub connect_timeout_secs: u64,
    /// O'qish timeout (soniya) — server shuncha vaqt jim tursa, qayta ulanadi.
    pub read_timeout_secs: u64,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            connections: 8,
            min_split_bytes: 1024 * 1024,
            max_retries: 5,
            user_agent: DEFAULT_USER_AGENT.to_string(),
            connect_timeout_secs: 15,
            read_timeout_secs: 30,
        }
    }
}

impl EngineConfig {
    /// Qiymatlarni xavfsiz chegaralarga keltiradi.
    pub fn validated(mut self) -> Self {
        self.connections = self.connections.clamp(1, 32);
        self.min_split_bytes = self.min_split_bytes.max(4 * MAX_WRITE as u64);
        self.max_retries = self.max_retries.min(50);
        self.connect_timeout_secs = self.connect_timeout_secs.clamp(1, 300);
        self.read_timeout_secs = self.read_timeout_secs.clamp(1, 600);
        if self.user_agent.trim().is_empty() {
            self.user_agent = DEFAULT_USER_AGENT.to_string();
        }
        self
    }

    /// Ushbu sozlamalar bo'yicha HTTP mijoz yaratadi.
    pub fn build_client(&self) -> Result<reqwest::Client> {
        let mut headers = HeaderMap::new();
        // Siqish Range bilan mos kelmaydi — har doim "identity".
        headers.insert(ACCEPT_ENCODING, HeaderValue::from_static("identity"));
        let client = reqwest::Client::builder()
            .default_headers(headers)
            .connect_timeout(Duration::from_secs(self.connect_timeout_secs))
            .read_timeout(Duration::from_secs(self.read_timeout_secs))
            .redirect(reqwest::redirect::Policy::limited(10))
            .build()?;
        Ok(client)
    }
}

/// Brauzerdan kelgan qo'shimcha so'rov ma'lumotlari.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct RequestContext {
    pub referrer: Option<String>,
    pub cookies: Option<String>,
    pub user_agent: Option<String>,
}

impl RequestContext {
    /// So'rovga kontekst sarlavhalarini qo'shadi.
    pub fn apply(
        &self,
        mut req: reqwest::RequestBuilder,
        default_ua: &str,
    ) -> reqwest::RequestBuilder {
        let ua = self.user_agent.as_deref().unwrap_or(default_ua);
        req = req.header(reqwest::header::USER_AGENT, ua);
        if let Some(r) = self.referrer.as_deref().filter(|s| !s.is_empty()) {
            req = req.header(reqwest::header::REFERER, r);
        }
        if let Some(c) = self.cookies.as_deref().filter(|s| !s.is_empty()) {
            req = req.header(reqwest::header::COOKIE, c);
        }
        req
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validated_clamps_connections_and_min_split() {
        let cfg = EngineConfig {
            connections: 100,
            min_split_bytes: 10,
            ..Default::default()
        }
        .validated();
        assert_eq!(cfg.connections, 32);
        assert_eq!(cfg.min_split_bytes, 4 * MAX_WRITE as u64);
    }

    #[test]
    fn validated_fixes_zero_connections_and_empty_ua() {
        let cfg = EngineConfig {
            connections: 0,
            user_agent: "  ".into(),
            ..Default::default()
        }
        .validated();
        assert_eq!(cfg.connections, 1);
        assert_eq!(cfg.user_agent, DEFAULT_USER_AGENT);
    }
}
