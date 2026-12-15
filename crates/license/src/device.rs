//! Qurilma identifikatori.
//!
//! OS'ning doimiy mashina ID'si (Windows: `MachineGuid`, Linux: `/etc/machine-id`,
//! macOS: `IOPlatformUUID`) dastur tuzi bilan SHA-256 qilinadi. Natijada asl ID
//! serverga yuborilmaydi va boshqa dasturlar ID'si bilan bog'lab bo'lmaydi.

use sha2::{Digest, Sha256};

const SALT: &str = "mjfg-device-v1";

/// Xom ID'dan xesh (32 hex belgi).
pub fn hash_machine_id(raw: &str) -> String {
    let d = Sha256::digest(format!("{SALT}:{}", raw.trim().to_lowercase()));
    hex::encode(&d[..16])
}

/// Joriy qurilma xeshi.
pub fn device_hash() -> String {
    let raw = machine_uid::get().unwrap_or_else(|_| fallback_id());
    hash_machine_id(&raw)
}

/// Inson o'qiy oladigan qurilma nomi.
pub fn device_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            std::fs::read_to_string("/etc/hostname")
                .ok()
                .map(|s| s.trim().to_string())
        })
        .unwrap_or_else(|| "Noma'lum qurilma".into())
        .chars()
        .take(64)
        .collect()
}

fn fallback_id() -> String {
    // Juda kam uchraydi: OS ID bermasa — foydalanuvchi nomi + uy papkasi
    format!(
        "{}|{}",
        std::env::var("USERNAME")
            .or_else(|_| std::env::var("USER"))
            .unwrap_or_default(),
        std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .unwrap_or_default()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_is_stable_normalized_and_short() {
        let a = hash_machine_id("ABC-123");
        assert_eq!(a, hash_machine_id(" abc-123\n"));
        assert_eq!(a.len(), 32);
        assert_ne!(a, hash_machine_id("ABC-124"));
    }

    #[test]
    fn current_device_hash_is_stable() {
        assert_eq!(device_hash(), device_hash());
        assert!(!device_name().is_empty());
    }
}
