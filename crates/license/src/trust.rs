//! Ishonchli ochiq kalitlar to'plami.
//!
//! `config/license-trust.json`:
//! ```json
//! { "issuer_public_keys": ["base64..."], "server_public_keys": ["base64..."] }
//! ```
//! Bir nechta kalit qo'llab-quvvatlanadi (kalitni almashtirish — rotation uchun).

use ed25519_dalek::VerifyingKey;
use serde::{Deserialize, Serialize};

use crate::crypto::{parse_public_b64, public_to_b64};
use crate::error::Result;

/// JSON ko'rinishi.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct TrustConfig {
    pub issuer_public_keys: Vec<String>,
    pub server_public_keys: Vec<String>,
}

/// Tekshirish uchun tayyor kalitlar.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrustStore {
    /// Admin panel (oflayn) kalitlari — `Issuer::Admin` kalitlarini tekshiradi.
    pub issuer_keys: Vec<VerifyingKey>,
    /// Server kalitlari — `Issuer::Server` kalitlari va lease'larni tekshiradi.
    pub server_keys: Vec<VerifyingKey>,
}

impl TrustStore {
    /// Konfiguratsiyadan (bo'sh satrlar e'tiborga olinmaydi).
    pub fn from_config(c: &TrustConfig) -> Result<Self> {
        let parse = |v: &[String]| -> Result<Vec<VerifyingKey>> {
            v.iter()
                .filter(|s| !s.trim().is_empty())
                .map(|s| parse_public_b64(s))
                .collect()
        };
        Ok(Self {
            issuer_keys: parse(&c.issuer_public_keys)?,
            server_keys: parse(&c.server_public_keys)?,
        })
    }

    /// JSON matnidan.
    pub fn from_json(s: &str) -> Result<Self> {
        let c: TrustConfig =
            serde_json::from_str(s).map_err(|e| crate::LicenseError::Internal(e.to_string()))?;
        Self::from_config(&c)
    }

    /// Konfiguratsiyaga.
    pub fn to_config(&self) -> TrustConfig {
        TrustConfig {
            issuer_public_keys: self.issuer_keys.iter().map(public_to_b64).collect(),
            server_public_keys: self.server_keys.iter().map(public_to_b64).collect(),
        }
    }

    /// Hech bo'lmasa bitta server kaliti bormi (aktivatsiya uchun shart).
    pub fn is_configured(&self) -> bool {
        !self.server_keys.is_empty()
    }

    /// Hech bo'lmasa bitta admin (issuer) kaliti bormi: oflayn (`MJFG2`) kalitni
    /// tekshirish uchun **shu yetarli**, server kaliti shart emas.
    pub fn offline_ready(&self) -> bool {
        !self.issuer_keys.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::KeyPair;

    #[test]
    fn json_round_trip_and_blank_entries_ignored() {
        let a = KeyPair::generate();
        let json = format!(
            r#"{{"issuer_public_keys":["{}", ""],"server_public_keys":[]}}"#,
            a.public_b64()
        );
        let t = TrustStore::from_json(&json).unwrap();
        assert_eq!(t.issuer_keys.len(), 1);
        assert!(!t.is_configured());
        assert_eq!(t.to_config().issuer_public_keys, vec![a.public_b64()]);
    }

    #[test]
    fn offline_ready_needs_only_an_issuer_key() {
        let a = KeyPair::generate();
        let only_issuer = TrustStore {
            issuer_keys: vec![a.public()],
            server_keys: vec![],
        };
        assert!(only_issuer.offline_ready());
        assert!(!only_issuer.is_configured());
        let only_server = TrustStore {
            issuer_keys: vec![],
            server_keys: vec![a.public()],
        };
        assert!(!only_server.offline_ready());
        assert!(only_server.is_configured());
        assert!(!TrustStore::default().offline_ready());
    }

    #[test]
    fn invalid_key_in_config_is_error() {
        assert!(TrustStore::from_json(r#"{"server_public_keys":["xyz"]}"#).is_err());
    }
}
