//! Litsenziya kaliti: `MJFG1-XXXXXXXX-XXXXXXXX-...`
//!
//! ## Ikkilik format (v1, little-endian, 32 bayt) + Ed25519 imzo (64 bayt)
//! ```text
//! 0      version        u8   = 1
//! 1      issuer         u8   1 = admin panel (oflayn), 2 = server/bot
//! 2..10  key_id         [u8; 8]  tasodifiy, ochiq identifikator
//! 10..18 user_id        u64  Telegram ID yoki admin paneldagi foydalanuvchi ID
//! 18..20 plan_id        u16
//! 20..24 issued_at      u32  unix soniya
//! 24..28 expires_at     u32  unix soniya, 0 = umrbod
//! 28     max_devices    u8
//! 29     max_connections u8
//! 30     max_concurrent u8
//! 31     flags          u8   bit0 = brauzer integratsiyasi
//! ```
//! Imzo `b"MJFG-KEY-v1" || payload` ustidan olinadi. Matn: Base32 (RFC 4648,
//! paddingsiz), 8 belgilik guruhlar, `MJFG1-` prefiksi.

use data_encoding::BASE32_NOPAD;
use serde::{Deserialize, Serialize};

use crate::crypto::{verify_any, KeyPair};
use crate::error::{LicenseError, Result};
use crate::plan::Limits;
use crate::trust::TrustStore;

const DOMAIN: &[u8] = b"MJFG-KEY-v1";
const PREFIX: &str = "MJFG1";
const PAYLOAD_LEN: usize = 32;
const SIG_LEN: usize = 64;
const VERSION: u8 = 1;

/// Kalitni kim chiqargan.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Issuer {
    /// Oflayn admin panel (issuer kaliti).
    Admin,
    /// Server yoki Telegram bot (server kaliti).
    Server,
}

impl Issuer {
    pub(crate) fn to_u8(self) -> u8 {
        match self {
            Self::Admin => 1,
            Self::Server => 2,
        }
    }
    pub(crate) fn from_u8(v: u8) -> Result<Self> {
        match v {
            1 => Ok(Self::Admin),
            2 => Ok(Self::Server),
            _ => Err(LicenseError::BadFormat),
        }
    }
}

/// Kalit mazmuni.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct LicensePayload {
    pub issuer: Issuer,
    /// 16 belgili hex.
    pub key_id: String,
    pub user_id: u64,
    pub plan_id: u16,
    pub issued_at: u64,
    /// 0 — umrbod.
    pub expires_at: u64,
    pub limits: Limits,
}

impl LicensePayload {
    /// Yangi payload (tasodifiy `key_id` bilan).
    pub fn new(
        issuer: Issuer,
        user_id: u64,
        plan_id: u16,
        issued_at: u64,
        expires_at: u64,
        limits: Limits,
    ) -> Self {
        Self {
            issuer,
            key_id: hex::encode(crate::random_bytes::<8>()),
            user_id,
            plan_id,
            issued_at,
            expires_at,
            limits,
        }
    }

    /// Muddati tugaganmi.
    pub fn is_expired(&self, now: u64) -> bool {
        self.expires_at != 0 && now >= self.expires_at
    }

    /// Umrbodmi.
    pub fn is_lifetime(&self) -> bool {
        self.expires_at == 0
    }

    fn to_bytes(&self) -> Result<[u8; PAYLOAD_LEN]> {
        let key_id: [u8; 8] = hex::decode(&self.key_id)
            .ok()
            .and_then(|v| v.try_into().ok())
            .ok_or(LicenseError::BadFormat)?;
        let t = |v: u64| u32::try_from(v).map_err(|_| LicenseError::BadFormat);
        let mut b = [0u8; PAYLOAD_LEN];
        b[0] = VERSION;
        b[1] = self.issuer.to_u8();
        b[2..10].copy_from_slice(&key_id);
        b[10..18].copy_from_slice(&self.user_id.to_le_bytes());
        b[18..20].copy_from_slice(&self.plan_id.to_le_bytes());
        b[20..24].copy_from_slice(&t(self.issued_at)?.to_le_bytes());
        b[24..28].copy_from_slice(&t(self.expires_at)?.to_le_bytes());
        b[28] = self.limits.max_devices;
        b[29] = self.limits.max_connections;
        b[30] = self.limits.max_concurrent;
        b[31] = self.limits.flags();
        Ok(b)
    }

    fn from_bytes(b: &[u8; PAYLOAD_LEN]) -> Result<Self> {
        if b[0] != VERSION {
            return Err(LicenseError::UnsupportedVersion(b[0]));
        }
        let u32_at = |i: usize| u64::from(u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]));
        let mut uid = [0u8; 8];
        uid.copy_from_slice(&b[10..18]);
        Ok(Self {
            issuer: Issuer::from_u8(b[1])?,
            key_id: hex::encode(&b[2..10]),
            user_id: u64::from_le_bytes(uid),
            plan_id: u16::from_le_bytes([b[18], b[19]]),
            issued_at: u32_at(20),
            expires_at: u32_at(24),
            limits: Limits::from_parts(b[28], b[29], b[30], b[31]),
        })
    }

    /// Imzolab, matn ko'rinishidagi kalit yaratadi.
    pub fn sign(&self, key: &KeyPair) -> Result<LicenseKey> {
        let payload = self.to_bytes()?;
        let sig = key.sign(DOMAIN, &payload);
        let mut all = Vec::with_capacity(PAYLOAD_LEN + SIG_LEN);
        all.extend_from_slice(&payload);
        all.extend_from_slice(&sig);
        Ok(LicenseKey(format_groups(&BASE32_NOPAD.encode(&all))))
    }
}

/// Matn ko'rinishidagi kalit.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(transparent)]
pub struct LicenseKey(pub String);

impl std::fmt::Display for LicenseKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl LicenseKey {
    /// Kalitni o'qiydi va imzoni **tekshirmasdan** payloadni qaytaradi.
    /// Faqat ko'rsatish uchun; ishonish uchun [`LicenseKey::verify`] ishlating.
    pub fn decode_unverified(
        s: &str,
    ) -> Result<(LicensePayload, [u8; PAYLOAD_LEN], [u8; SIG_LEN])> {
        let norm = normalize(s);
        let body = norm.strip_prefix(PREFIX).ok_or(LicenseError::BadFormat)?;
        let raw = BASE32_NOPAD
            .decode(body.as_bytes())
            .map_err(|_| LicenseError::BadFormat)?;
        if raw.len() != PAYLOAD_LEN + SIG_LEN {
            return Err(LicenseError::BadFormat);
        }
        let mut payload = [0u8; PAYLOAD_LEN];
        payload.copy_from_slice(&raw[..PAYLOAD_LEN]);
        let mut sig = [0u8; SIG_LEN];
        sig.copy_from_slice(&raw[PAYLOAD_LEN..]);
        Ok((LicensePayload::from_bytes(&payload)?, payload, sig))
    }

    /// Imzoni ishonchli kalitlar bilan tekshiradi (muddatni tekshirmaydi).
    pub fn verify(s: &str, trust: &TrustStore) -> Result<LicensePayload> {
        let (p, payload, sig) = Self::decode_unverified(s)?;
        let keys = match p.issuer {
            Issuer::Admin => &trust.issuer_keys,
            Issuer::Server => &trust.server_keys,
        };
        verify_any(keys, DOMAIN, &payload, &sig)?;
        Ok(p)
    }

    /// Kanonik ko'rinish (bo'sh joylar, kichik harflar tozalangan, guruhlangan).
    pub fn canonical(s: &str) -> Result<String> {
        let norm = normalize(s);
        let body = norm.strip_prefix(PREFIX).ok_or(LicenseError::BadFormat)?;
        Ok(format_groups(body))
    }
}

fn normalize(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| match c.to_ascii_uppercase() {
            // Base32 alfavitida yo'q, lekin ko'p chalkashtiriladigan belgilar
            '0' => 'O',
            '8' => 'B',
            c => c,
        })
        .collect::<String>()
        .replacen("MJFGI", "MJFG1", 1)
        .replacen("MJFGL", "MJFG1", 1)
}

fn format_groups(body: &str) -> String {
    let groups: Vec<String> = body
        .as_bytes()
        .chunks(8)
        .map(|c| String::from_utf8_lossy(c).to_string())
        .collect();
    format!("{PREFIX}-{}", groups.join("-"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::default_plans;

    fn sample(issuer: Issuer) -> LicensePayload {
        LicensePayload::new(
            issuer,
            123_456_789,
            2,
            1_765_000_000,
            1_767_592_000,
            default_plans()[1].limits,
        )
    }

    fn trust(admin: &KeyPair, server: &KeyPair) -> TrustStore {
        TrustStore {
            issuer_keys: vec![admin.public()],
            server_keys: vec![server.public()],
        }
    }

    #[test]
    fn sign_and_verify_round_trip() {
        let (a, s) = (KeyPair::generate(), KeyPair::generate());
        let p = sample(Issuer::Admin);
        let k = p.sign(&a).unwrap();
        assert!(k.0.starts_with("MJFG1-"));
        assert_eq!(LicenseKey::verify(&k.0, &trust(&a, &s)).unwrap(), p);
    }

    #[test]
    fn issuer_must_match_key_role() {
        let (a, s) = (KeyPair::generate(), KeyPair::generate());
        // Admin kaliti bilan imzolangan, lekin "server" deb belgilangan → rad
        let k = sample(Issuer::Server).sign(&a).unwrap();
        assert_eq!(
            LicenseKey::verify(&k.0, &trust(&a, &s)),
            Err(LicenseError::BadSignature)
        );
    }

    #[test]
    fn tampered_key_is_rejected() {
        let (a, s) = (KeyPair::generate(), KeyPair::generate());
        let k = sample(Issuer::Admin).sign(&a).unwrap().0;
        // Birinchi guruhdagi bitta belgini almashtiramiz (payload buziladi)
        let mut chars: Vec<char> = k.chars().collect();
        let i = 8;
        chars[i] = if chars[i] == 'A' { 'B' } else { 'A' };
        let bad: String = chars.into_iter().collect();
        assert!(LicenseKey::verify(&bad, &trust(&a, &s)).is_err());
    }

    #[test]
    fn foreign_key_is_rejected() {
        let (a, s, evil) = (
            KeyPair::generate(),
            KeyPair::generate(),
            KeyPair::generate(),
        );
        let k = sample(Issuer::Admin).sign(&evil).unwrap();
        assert_eq!(
            LicenseKey::verify(&k.0, &trust(&a, &s)),
            Err(LicenseError::BadSignature)
        );
    }

    #[test]
    fn parsing_tolerates_spaces_case_and_lookalikes() {
        let (a, s) = (KeyPair::generate(), KeyPair::generate());
        let k = sample(Issuer::Admin).sign(&a).unwrap().0;
        let messy = format!(
            "  {}\n",
            k.to_lowercase().replace('-', " ").replace('o', "0")
        );
        assert!(LicenseKey::verify(&messy, &trust(&a, &s)).is_ok());
        assert_eq!(LicenseKey::canonical(&messy).unwrap(), k);
    }

    #[test]
    fn garbage_is_bad_format() {
        let t = TrustStore::default();
        assert_eq!(
            LicenseKey::verify("hello", &t),
            Err(LicenseError::BadFormat)
        );
        assert_eq!(
            LicenseKey::verify("MJFG1-AAAA", &t),
            Err(LicenseError::BadFormat)
        );
    }

    #[test]
    fn expiry_logic() {
        let mut p = sample(Issuer::Admin);
        assert!(!p.is_expired(p.expires_at - 1));
        assert!(p.is_expired(p.expires_at));
        p.expires_at = 0;
        assert!(p.is_lifetime() && !p.is_expired(u64::MAX));
    }

    #[test]
    fn each_key_gets_unique_id() {
        let a = sample(Issuer::Admin);
        let b = sample(Issuer::Admin);
        assert_ne!(a.key_id, b.key_id);
        assert_eq!(a.key_id.len(), 16);
    }
}
