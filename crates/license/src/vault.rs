//! Vault — maxfiy ma'lumotni (admin panelning shaxsiy kaliti, server admin
//! tokeni) master parol bilan shifrlash.
//!
//! Argon2id (m=19 MiB, t=2, p=1) → 256-bit kalit → ChaCha20-Poly1305.

use argon2::{Algorithm, Argon2, Params, Version};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use serde::{Deserialize, Serialize};

use crate::error::{LicenseError, Result};

/// Shifrlangan blok (JSON ko'rinishida saqlanadi).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SealedSecret {
    pub v: u8,
    pub salt: String,
    pub nonce: String,
    pub ciphertext: String,
}

/// Parol uchun minimal talab.
pub fn password_ok(p: &str) -> bool {
    p.chars().count() >= 8
}

fn derive(password: &str, salt: &[u8]) -> Result<[u8; 32]> {
    let params =
        Params::new(19_456, 2, 1, Some(32)).map_err(|e| LicenseError::Internal(e.to_string()))?;
    let mut out = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, &mut out)
        .map_err(|e| LicenseError::Internal(e.to_string()))?;
    Ok(out)
}

/// Shifrlaydi.
pub fn seal(password: &str, plaintext: &[u8]) -> Result<SealedSecret> {
    let salt = crate::random_bytes::<16>();
    let nonce = crate::random_bytes::<12>();
    let key = derive(password, &salt)?;
    let cipher = ChaCha20Poly1305::new(Key::from_slice(&key));
    let ct = cipher
        .encrypt(Nonce::from_slice(&nonce), plaintext)
        .map_err(|_| LicenseError::Internal("shifrlash xatosi".into()))?;
    Ok(SealedSecret {
        v: 1,
        salt: B64.encode(salt),
        nonce: B64.encode(nonce),
        ciphertext: B64.encode(ct),
    })
}

/// Ochadi. Parol noto'g'ri bo'lsa — `LicenseError::Decrypt`.
pub fn open(password: &str, s: &SealedSecret) -> Result<Vec<u8>> {
    let salt = B64.decode(&s.salt).map_err(|_| LicenseError::Decrypt)?;
    let nonce = B64.decode(&s.nonce).map_err(|_| LicenseError::Decrypt)?;
    let ct = B64
        .decode(&s.ciphertext)
        .map_err(|_| LicenseError::Decrypt)?;
    if nonce.len() != 12 {
        return Err(LicenseError::Decrypt);
    }
    let key = derive(password, &salt)?;
    ChaCha20Poly1305::new(Key::from_slice(&key))
        .decrypt(Nonce::from_slice(&nonce), ct.as_ref())
        .map_err(|_| LicenseError::Decrypt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seal_open_round_trip_and_wrong_password() {
        let s = seal("Kuchli-Parol-2026", b"secret seed").unwrap();
        assert_eq!(open("Kuchli-Parol-2026", &s).unwrap(), b"secret seed");
        assert_eq!(open("boshqa-parol", &s), Err(LicenseError::Decrypt));
    }

    #[test]
    fn each_seal_uses_fresh_salt_and_nonce() {
        let a = seal("parol12345", b"x").unwrap();
        let b = seal("parol12345", b"x").unwrap();
        assert_ne!(a.salt, b.salt);
        assert_ne!(a.ciphertext, b.ciphertext);
    }

    #[test]
    fn password_policy() {
        assert!(!password_ok("1234567"));
        assert!(password_ok("12345678"));
    }
}
