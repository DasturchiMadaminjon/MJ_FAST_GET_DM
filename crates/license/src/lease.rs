//! Lease — server imzolagan, **aniq bitta qurilmaga** bog'langan qisqa muddatli
//! ruxsatnoma. Mijoz uni oflayn ham tekshira oladi; muddati tugasa serverga
//! qayta ulanib (`/validate`) yangilaydi.
//!
//! Format: `base64url(JSON) + "." + base64url(Ed25519(b"MJFG-LEASE-v1" || JSON))`

use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64U;
use base64::Engine;
use serde::{Deserialize, Serialize};

use crate::crypto::{verify_any, KeyPair};
use crate::error::{LicenseError, Result};
use crate::plan::Limits;
use crate::trust::TrustStore;

const DOMAIN: &[u8] = b"MJFG-LEASE-v1";

/// Lease mazmuni.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Lease {
    pub v: u8,
    pub key_id: String,
    pub device_hash: String,
    pub user_id: u64,
    pub plan_id: u16,
    pub plan_name: String,
    pub limits: Limits,
    /// Obuna tugash vaqti (0 — umrbod).
    pub license_expires: u64,
    /// Ushbu lease tugash vaqti (odatda +7 kun, obuna muddatidan oshmaydi).
    pub lease_expires: u64,
    /// Server vaqti (soat orqaga surilganini aniqlash uchun).
    pub server_time: u64,
}

/// Imzolangan lease (matn).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(transparent)]
pub struct SignedLease(pub String);

impl Lease {
    /// Server kaliti bilan imzolaydi.
    pub fn sign(&self, server: &KeyPair) -> Result<SignedLease> {
        let json = serde_json::to_vec(self).map_err(|e| LicenseError::Internal(e.to_string()))?;
        let sig = server.sign(DOMAIN, &json);
        Ok(SignedLease(format!(
            "{}.{}",
            B64U.encode(&json),
            B64U.encode(sig)
        )))
    }

    /// Lease amaldami (muddat bo'yicha).
    pub fn is_current(&self, now: u64) -> bool {
        now < self.lease_expires && (self.license_expires == 0 || now < self.license_expires)
    }
}

impl SignedLease {
    /// Imzo va qurilmani tekshiradi. Muddatni **tekshirmaydi** (buni chaqiruvchi
    /// `Lease::is_current` bilan qiladi — oflayn/onlayn qarorlar turlicha).
    pub fn verify(&self, trust: &TrustStore, device_hash: &str) -> Result<Lease> {
        let (body, sig) = self.0.split_once('.').ok_or(LicenseError::BadFormat)?;
        let json = B64U.decode(body).map_err(|_| LicenseError::BadFormat)?;
        let sig: [u8; 64] = B64U
            .decode(sig)
            .map_err(|_| LicenseError::BadFormat)?
            .try_into()
            .map_err(|_| LicenseError::BadFormat)?;
        verify_any(&trust.server_keys, DOMAIN, &json, &sig)?;
        let lease: Lease = serde_json::from_slice(&json).map_err(|_| LicenseError::BadFormat)?;
        if lease.device_hash != device_hash {
            return Err(LicenseError::WrongDevice);
        }
        Ok(lease)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::default_plans;

    fn lease(now: u64) -> Lease {
        Lease {
            v: 1,
            key_id: "00112233aabbccdd".into(),
            device_hash: "dev1".into(),
            user_id: 7,
            plan_id: 2,
            plan_name: "Pro".into(),
            limits: default_plans()[1].limits,
            license_expires: now + 30 * 86_400,
            lease_expires: now + 7 * 86_400,
            server_time: now,
        }
    }

    fn trust(k: &KeyPair) -> TrustStore {
        TrustStore {
            issuer_keys: vec![],
            server_keys: vec![k.public()],
        }
    }

    #[test]
    fn signed_lease_verifies_for_same_device() {
        let k = KeyPair::generate();
        let l = lease(1_000);
        let s = l.sign(&k).unwrap();
        assert_eq!(s.verify(&trust(&k), "dev1").unwrap(), l);
    }

    #[test]
    fn lease_from_other_device_or_key_is_rejected() {
        let (k, evil) = (KeyPair::generate(), KeyPair::generate());
        let s = lease(1_000).sign(&k).unwrap();
        assert_eq!(s.verify(&trust(&k), "dev2"), Err(LicenseError::WrongDevice));
        let forged = lease(1_000).sign(&evil).unwrap();
        assert_eq!(
            forged.verify(&trust(&k), "dev1"),
            Err(LicenseError::BadSignature)
        );
    }

    #[test]
    fn edited_lease_json_is_rejected() {
        let k = KeyPair::generate();
        let s = lease(1_000).sign(&k).unwrap();
        let (body, sig) = s.0.split_once('.').unwrap();
        let mut json: serde_json::Value =
            serde_json::from_slice(&B64U.decode(body).unwrap()).unwrap();
        json["lease_expires"] = serde_json::json!(u64::MAX / 2);
        let tampered = SignedLease(format!("{}.{}", B64U.encode(json.to_string()), sig));
        assert_eq!(
            tampered.verify(&trust(&k), "dev1"),
            Err(LicenseError::BadSignature)
        );
    }

    #[test]
    fn is_current_respects_both_deadlines() {
        let l = lease(1_000);
        assert!(l.is_current(1_000));
        assert!(!l.is_current(l.lease_expires));
        let mut l2 = l.clone();
        l2.license_expires = 1_500;
        assert!(!l2.is_current(1_500));
        l2.license_expires = 0;
        assert!(l2.is_current(1_500));
    }
}
