//! Ed25519 kalit juftlari va ochiq kalitlarni kodlash.

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};

use crate::error::{LicenseError, Result};

/// Imzolovchi kalit jufti.
#[derive(Clone)]
pub struct KeyPair {
    signing: SigningKey,
}

impl std::fmt::Debug for KeyPair {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Shaxsiy kalit hech qachon logga chiqmaydi
        write!(f, "KeyPair(public={})", self.public_b64())
    }
}

impl KeyPair {
    /// Yangi tasodifiy kalit.
    pub fn generate() -> Self {
        Self::from_seed(crate::random_bytes::<32>())
    }

    /// 32 baytlik urug'dan.
    pub fn from_seed(seed: [u8; 32]) -> Self {
        Self {
            signing: SigningKey::from_bytes(&seed),
        }
    }

    /// Urug'ni base64 dan tiklash.
    pub fn from_seed_b64(s: &str) -> Result<Self> {
        let bytes = B64.decode(s.trim()).map_err(|_| LicenseError::BadFormat)?;
        let seed: [u8; 32] = bytes.try_into().map_err(|_| LicenseError::BadFormat)?;
        Ok(Self::from_seed(seed))
    }

    /// Urug' (shaxsiy!) base64 ko'rinishida.
    pub fn seed_b64(&self) -> String {
        B64.encode(self.signing.to_bytes())
    }

    /// Urug' baytlari (shaxsiy!).
    pub fn seed(&self) -> [u8; 32] {
        self.signing.to_bytes()
    }

    /// Ochiq kalit.
    pub fn public(&self) -> VerifyingKey {
        self.signing.verifying_key()
    }

    /// Ochiq kalit base64.
    pub fn public_b64(&self) -> String {
        B64.encode(self.public().to_bytes())
    }

    /// `domain || msg` ni imzolaydi.
    pub fn sign(&self, domain: &[u8], msg: &[u8]) -> [u8; 64] {
        let mut data = Vec::with_capacity(domain.len() + msg.len());
        data.extend_from_slice(domain);
        data.extend_from_slice(msg);
        self.signing.sign(&data).to_bytes()
    }
}

/// Ochiq kalitni base64 dan o'qiydi.
pub fn parse_public_b64(s: &str) -> Result<VerifyingKey> {
    let bytes = B64
        .decode(s.trim())
        .map_err(|e| LicenseError::BadPublicKey(e.to_string()))?;
    let arr: [u8; 32] = bytes
        .try_into()
        .map_err(|_| LicenseError::BadPublicKey("uzunlik 32 bayt emas".into()))?;
    VerifyingKey::from_bytes(&arr).map_err(|e| LicenseError::BadPublicKey(e.to_string()))
}

/// Ochiq kalitni base64 ga.
pub fn public_to_b64(k: &VerifyingKey) -> String {
    B64.encode(k.to_bytes())
}

/// `domain || msg` imzosini kalitlar ro'yxatidan biri bilan tekshiradi.
pub fn verify_any(keys: &[VerifyingKey], domain: &[u8], msg: &[u8], sig: &[u8; 64]) -> Result<()> {
    if keys.is_empty() {
        return Err(LicenseError::NoTrustedKeys);
    }
    let sig = Signature::from_bytes(sig);
    let mut data = Vec::with_capacity(domain.len() + msg.len());
    data.extend_from_slice(domain);
    data.extend_from_slice(msg);
    if keys.iter().any(|k| k.verify_strict(&data, &sig).is_ok()) {
        Ok(())
    } else {
        Err(LicenseError::BadSignature)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seed_round_trip_keeps_public_key() {
        let kp = KeyPair::generate();
        let back = KeyPair::from_seed_b64(&kp.seed_b64()).unwrap();
        assert_eq!(kp.public_b64(), back.public_b64());
    }

    #[test]
    fn verify_any_checks_domain_and_key() {
        let a = KeyPair::generate();
        let b = KeyPair::generate();
        let sig = a.sign(b"D1", b"msg");
        assert!(verify_any(&[b.public(), a.public()], b"D1", b"msg", &sig).is_ok());
        assert_eq!(
            verify_any(&[a.public()], b"D2", b"msg", &sig),
            Err(LicenseError::BadSignature)
        );
        assert_eq!(
            verify_any(&[b.public()], b"D1", b"msg", &sig),
            Err(LicenseError::BadSignature)
        );
        assert_eq!(
            verify_any(&[], b"D1", b"msg", &sig),
            Err(LicenseError::NoTrustedKeys)
        );
    }

    #[test]
    fn debug_does_not_leak_seed() {
        let kp = KeyPair::generate();
        assert!(!format!("{kp:?}").contains(&kp.seed_b64()));
    }

    #[test]
    fn parse_public_rejects_garbage() {
        assert!(parse_public_b64("not base64!!").is_err());
        assert!(parse_public_b64("AAAA").is_err());
    }
}
