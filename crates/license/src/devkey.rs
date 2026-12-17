//! Oflayn, **qurilmaga bog'langan** kalit: `MJFG2-XXXXXXXX-XXXXXXXX-...`
//!
//! Onlayn kalitdan (`MJFG1`, [`crate::key`]) farqi: server kerak emas. Kalitga qurilma
//! izi (xeshning dastlabki 8 bayti) yoziladi va u butun yuk bilan birga Ed25519 bilan
//! imzolanadi. Mijoz dasturi imzoni, qurilmani va muddatni o'zi tekshiradi.
//!
//! ## Ikkilik format (v1, little-endian, 40 bayt) + Ed25519 imzo (64 bayt)
//! ```text
//! 0      version        u8   = 1
//! 1      issuer         u8   1 = admin panel (oflayn), 2 = server/bot
//! 2..10  key_id         [u8; 8]
//! 10..18 user_id        u64
//! 18..20 plan_id        u16
//! 20..24 issued_at      u32  unix soniya
//! 24..28 expires_at     u32  unix soniya, 0 = umrbod
//! 28     max_devices    u8   har doim 1
//! 29     max_connections u8
//! 30     max_concurrent u8
//! 31     flags          u8   bit0 = brauzer integratsiyasi
//! 32..40 device         [u8; 8]  qurilma xeshining dastlabki 8 bayti
//! ```
//! Imzo `b"MJFG-DKEY-v1" || payload` ustidan olinadi. Imzo domeni `MJFG1` kalit va
//! lease domenlaridan **boshqacha**, shuning uchun ular bir-birining o'rnini bosa olmaydi
//! (G-30). Matn: Base32 (paddingsiz), 8 belgilik guruhlar, `MJFG2-` prefiksi.
//!
//! ## Qurilma ID (odam o'qiydigan ko'rinish)
//! `MJ-XXXX-XXXX-XXXX-XXXX-CC`: 16 hex (64 bit, qurilma izi) + 2 hex nazorat (CRC-8).
//! 64 bit tanlangani uchun boshqa mashina ID sini tanlab izni soxtalashtirish amaliy
//! emas (2^64). Nazorat belgisi telefonda aytilgan ID dagi xatoni admin kiritganda ushlaydi.

use data_encoding::BASE32_NOPAD;
use serde::{Deserialize, Serialize};

use crate::crypto::{verify_any, KeyPair};
use crate::error::{LicenseError, Result};
use crate::key::Issuer;
use crate::plan::Limits;
use crate::trust::TrustStore;

const DOMAIN: &[u8] = b"MJFG-DKEY-v1";
const PREFIX: &str = "MJFG2";
const PAYLOAD_LEN: usize = 40;
const SIG_LEN: usize = 64;
const VERSION: u8 = 1;
const ID_BYTES: usize = 8;

/// CRC-8 (polinom 0x07). Faqat yozish xatosini aniqlash uchun, xavfsizlik emas.
fn crc8(data: &[u8]) -> u8 {
    let mut crc = 0u8;
    for &b in data {
        crc ^= b;
        for _ in 0..8 {
            crc = if crc & 0x80 != 0 {
                (crc << 1) ^ 0x07
            } else {
                crc << 1
            };
        }
    }
    crc
}

/// Qurilma izi: qurilma xeshining dastlabki 8 bayti.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DeviceId([u8; ID_BYTES]);

impl DeviceId {
    /// Qurilma xeshidan (`device::device_hash`, 32 hex belgi).
    pub fn from_hash(hash: &str) -> Result<Self> {
        let h = hash.trim();
        if h.len() < ID_BYTES * 2 || !h.is_ascii() {
            return Err(LicenseError::BadDeviceId);
        }
        let bytes = hex::decode(&h[..ID_BYTES * 2]).map_err(|_| LicenseError::BadDeviceId)?;
        let arr: [u8; ID_BYTES] = bytes.try_into().map_err(|_| LicenseError::BadDeviceId)?;
        Ok(Self(arr))
    }

    /// Shu iz berilgan xeshga mosmi.
    pub fn matches_hash(&self, hash: &str) -> bool {
        Self::from_hash(hash).map(|d| d == *self).unwrap_or(false)
    }

    /// Xom baytlar.
    pub fn as_bytes(&self) -> &[u8; ID_BYTES] {
        &self.0
    }

    /// Odam kiritgan ID ni o'qiydi: katta-kichik harf, bo'shliq, `-`, `_` va `MJ`
    /// prefiksi e'tiborga olinmaydi; `O`→`0`, `I`/`L`→`1` tuzatiladi. Nazorat belgisi
    /// mos kelmasa [`LicenseError::BadDeviceId`].
    pub fn parse(s: &str) -> Result<Self> {
        let up = s.trim().to_ascii_uppercase();
        let body = up.strip_prefix("MJ").unwrap_or(&up);
        let digits: String = body
            .chars()
            .filter(|c| !matches!(c, '-' | ' ' | '_' | '\t' | '\r' | '\n'))
            .map(|c| match c {
                'O' => '0',
                'I' | 'L' => '1',
                c => c,
            })
            .collect();
        if digits.len() != ID_BYTES * 2 + 2 || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(LicenseError::BadDeviceId);
        }
        let raw = hex::decode(&digits).map_err(|_| LicenseError::BadDeviceId)?;
        let (data, check) = raw.split_at(ID_BYTES);
        if crc8(data) != check[0] {
            return Err(LicenseError::BadDeviceId);
        }
        let arr: [u8; ID_BYTES] = data.try_into().map_err(|_| LicenseError::BadDeviceId)?;
        Ok(Self(arr))
    }
}

impl std::fmt::Display for DeviceId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let h = hex::encode_upper(self.0);
        write!(
            f,
            "MJ-{}-{}-{}-{}-{:02X}",
            &h[0..4],
            &h[4..8],
            &h[8..12],
            &h[12..16],
            crc8(&self.0)
        )
    }
}

impl Serialize for DeviceId {
    fn serialize<S: serde::Serializer>(&self, ser: S) -> std::result::Result<S::Ok, S::Error> {
        ser.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for DeviceId {
    fn deserialize<D: serde::Deserializer<'de>>(de: D) -> std::result::Result<Self, D::Error> {
        let s = String::deserialize(de)?;
        DeviceId::parse(&s).map_err(serde::de::Error::custom)
    }
}

/// Kalit mazmuni.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DevicePayload {
    pub issuer: Issuer,
    /// 16 belgili hex.
    pub key_id: String,
    pub user_id: u64,
    pub plan_id: u16,
    pub issued_at: u64,
    /// 0 — umrbod.
    pub expires_at: u64,
    pub limits: Limits,
    pub device: DeviceId,
}

impl DevicePayload {
    /// Yangi payload (tasodifiy `key_id`). Qurilma limiti **doim 1** qilinadi.
    pub fn new(
        issuer: Issuer,
        user_id: u64,
        plan_id: u16,
        issued_at: u64,
        expires_at: u64,
        limits: Limits,
        device: DeviceId,
    ) -> Self {
        Self {
            issuer,
            key_id: hex::encode(crate::random_bytes::<8>()),
            user_id,
            plan_id,
            issued_at,
            expires_at,
            limits: Limits {
                max_devices: 1,
                ..limits
            },
            device,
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
        b[32..40].copy_from_slice(&self.device.0);
        Ok(b)
    }

    fn from_bytes(b: &[u8; PAYLOAD_LEN]) -> Result<Self> {
        if b[0] != VERSION {
            return Err(LicenseError::UnsupportedVersion(b[0]));
        }
        let u32_at = |i: usize| u64::from(u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]));
        let mut uid = [0u8; 8];
        uid.copy_from_slice(&b[10..18]);
        let mut dev = [0u8; ID_BYTES];
        dev.copy_from_slice(&b[32..40]);
        Ok(Self {
            issuer: Issuer::from_u8(b[1])?,
            key_id: hex::encode(&b[2..10]),
            user_id: u64::from_le_bytes(uid),
            plan_id: u16::from_le_bytes([b[18], b[19]]),
            issued_at: u32_at(20),
            expires_at: u32_at(24),
            limits: Limits::from_parts(b[28], b[29], b[30], b[31]),
            device: DeviceId(dev),
        })
    }

    /// Imzolab, matn ko'rinishidagi kalit yaratadi.
    pub fn sign(&self, key: &KeyPair) -> Result<DeviceKey> {
        let payload = self.to_bytes()?;
        let sig = key.sign(DOMAIN, &payload);
        let mut all = Vec::with_capacity(PAYLOAD_LEN + SIG_LEN);
        all.extend_from_slice(&payload);
        all.extend_from_slice(&sig);
        Ok(DeviceKey(format_groups(&BASE32_NOPAD.encode(&all))))
    }
}

/// Matn ko'rinishidagi oflayn kalit.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(transparent)]
pub struct DeviceKey(pub String);

impl std::fmt::Display for DeviceKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&DevicePayload> for crate::key::LicensePayload {
    /// Ro'yxat va hisobotlar uchun: qurilma izidan tashqari barcha maydonlar bir xil.
    fn from(p: &DevicePayload) -> Self {
        Self {
            issuer: p.issuer,
            key_id: p.key_id.clone(),
            user_id: p.user_id,
            plan_id: p.plan_id,
            issued_at: p.issued_at,
            expires_at: p.expires_at,
            limits: p.limits,
        }
    }
}

/// `MJFG2` kalitdagi qurilma ID (odam o'qiydigan ko'rinishda). Imzoni **tekshirmaydi**:
/// faqat ro'yxatda ko'rsatish uchun. Boshqa kalitlar uchun `None`.
pub fn device_id_of(key: &str) -> Option<String> {
    DeviceKey::decode_unverified(key)
        .ok()
        .map(|(p, _, _)| p.device.to_string())
}

/// Matn `MJFG2` (oflayn, qurilmaga bog'langan) kalitga o'xshaydimi.
pub fn is_device_key(s: &str) -> bool {
    normalize(s).starts_with(PREFIX)
}

impl DeviceKey {
    /// Kalitni o'qiydi va imzoni **tekshirmasdan** payloadni qaytaradi.
    /// Faqat ko'rsatish uchun; ishonish uchun [`DeviceKey::verify`] ishlating.
    pub fn decode_unverified(s: &str) -> Result<(DevicePayload, [u8; PAYLOAD_LEN], [u8; SIG_LEN])> {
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
        Ok((DevicePayload::from_bytes(&payload)?, payload, sig))
    }

    /// Imzoni ishonchli kalitlar bilan tekshiradi (qurilma va muddatni tekshirmaydi).
    pub fn verify(s: &str, trust: &TrustStore) -> Result<DevicePayload> {
        let (p, payload, sig) = Self::decode_unverified(s)?;
        let keys = match p.issuer {
            Issuer::Admin => &trust.issuer_keys,
            Issuer::Server => &trust.server_keys,
        };
        verify_any(keys, DOMAIN, &payload, &sig)?;
        Ok(p)
    }

    /// To'liq oflayn tekshiruv: imzo, so'ng qurilma, so'ng muddat.
    pub fn verify_for_device(
        s: &str,
        trust: &TrustStore,
        device_hash: &str,
        now: u64,
    ) -> Result<DevicePayload> {
        let p = Self::verify(s, trust)?;
        if !p.device.matches_hash(device_hash) {
            return Err(LicenseError::WrongDevice);
        }
        if p.is_expired(now) {
            return Err(LicenseError::Expired);
        }
        Ok(p)
    }

    /// Kanonik ko'rinish (bo'shliqlar va kichik harflar tozalangan, guruhlangan).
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
        .collect()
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
    use crate::key::LicensePayload;
    use crate::plan::default_plans;

    const HASH_A: &str = "1db1b91c22aa0f3d5e6f708192a3b4c5";
    const HASH_B: &str = "ffffffffffffffff5e6f708192a3b4c5";
    const NOW: u64 = 1_765_000_000;

    fn dev(h: &str) -> DeviceId {
        DeviceId::from_hash(h).unwrap()
    }

    fn payload(issuer: Issuer, expires_at: u64) -> DevicePayload {
        DevicePayload::new(
            issuer,
            123_456_789,
            3,
            NOW,
            expires_at,
            default_plans()[2].limits,
            dev(HASH_A),
        )
    }

    fn trust(admin: &KeyPair, server: &KeyPair) -> TrustStore {
        TrustStore {
            issuer_keys: vec![admin.public()],
            server_keys: vec![server.public()],
        }
    }

    #[test]
    fn device_id_has_readable_format_and_round_trips() {
        let id = dev(HASH_A);
        let text = id.to_string();
        assert_eq!(text.len(), 25, "{text}");
        assert!(text.starts_with("MJ-1DB1-B91C-22AA-0F3D-"), "{text}");
        assert_eq!(DeviceId::parse(&text).unwrap(), id);
    }

    #[test]
    fn device_id_parse_tolerates_case_spaces_and_lookalikes() {
        let id = dev(HASH_A);
        let t = id.to_string();
        let messy = format!(" {} \n", t.to_lowercase().replace('-', " "));
        assert_eq!(DeviceId::parse(&messy).unwrap(), id);
        // 0 o'rniga O, 1 o'rniga I
        let lookalike = t.replace('0', "O").replace('1', "I");
        assert_eq!(DeviceId::parse(&lookalike).unwrap(), id);
        // prefiks va chiziqsiz
        assert_eq!(DeviceId::parse(&t[3..].replace('-', "")).unwrap(), id);
    }

    #[test]
    fn device_id_typo_is_detected_by_check_digits() {
        let t = dev(HASH_A).to_string();
        // har bir hex belgini birma-bir buzib ko'ramiz: CRC-8 bitta belgi xatosini ushlaydi
        let start = 3;
        for i in start..t.len() {
            let c = t.as_bytes()[i] as char;
            if c == '-' {
                continue;
            }
            let repl = if c == '0' { '1' } else { '0' };
            let mut s = t.clone().into_bytes();
            s[i] = repl as u8;
            let bad = String::from_utf8(s).unwrap();
            assert_eq!(
                DeviceId::parse(&bad),
                Err(LicenseError::BadDeviceId),
                "{bad}"
            );
        }
        assert_eq!(DeviceId::parse(""), Err(LicenseError::BadDeviceId));
        assert_eq!(
            DeviceId::parse("MJ-1DB1-B91C"),
            Err(LicenseError::BadDeviceId)
        );
        assert_eq!(
            DeviceId::parse("MJ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-00"),
            Err(LicenseError::BadDeviceId)
        );
    }

    #[test]
    fn device_id_uses_first_64_bits_of_the_hash() {
        assert_eq!(dev(HASH_A).as_bytes().len(), 8);
        assert!(dev(HASH_A).matches_hash(HASH_A));
        assert!(dev(HASH_A).matches_hash(&HASH_A.to_uppercase()));
        assert!(!dev(HASH_A).matches_hash(HASH_B));
        assert!(!dev(HASH_A).matches_hash("1db1"));
        assert_eq!(DeviceId::from_hash("zz"), Err(LicenseError::BadDeviceId));
    }

    #[test]
    fn sign_and_verify_round_trip_for_both_issuers() {
        let (a, s) = (KeyPair::generate(), KeyPair::generate());
        let t = trust(&a, &s);
        let p = payload(Issuer::Admin, NOW + 30 * 86_400);
        let k = p.sign(&a).unwrap();
        assert!(k.0.starts_with("MJFG2-"), "{k}");
        assert_eq!(DeviceKey::verify(&k.0, &t).unwrap(), p);
        let p2 = payload(Issuer::Server, 0);
        let k2 = p2.sign(&s).unwrap();
        assert_eq!(DeviceKey::verify(&k2.0, &t).unwrap(), p2);
    }

    #[test]
    fn device_limit_is_always_one() {
        let p = payload(Issuer::Admin, 0);
        assert_eq!(p.limits.max_devices, 1);
        assert_eq!(default_plans()[3].limits.max_devices, 3);
    }

    #[test]
    fn key_works_only_on_its_own_device() {
        let (a, s) = (KeyPair::generate(), KeyPair::generate());
        let t = trust(&a, &s);
        let k = payload(Issuer::Admin, NOW + 86_400).sign(&a).unwrap();
        assert!(DeviceKey::verify_for_device(&k.0, &t, HASH_A, NOW).is_ok());
        assert_eq!(
            DeviceKey::verify_for_device(&k.0, &t, HASH_B, NOW),
            Err(LicenseError::WrongDevice)
        );
    }

    #[test]
    fn expired_key_is_rejected_and_lifetime_never_expires() {
        let (a, s) = (KeyPair::generate(), KeyPair::generate());
        let t = trust(&a, &s);
        let exp = NOW + 100;
        let k = payload(Issuer::Admin, exp).sign(&a).unwrap();
        assert!(DeviceKey::verify_for_device(&k.0, &t, HASH_A, exp - 1).is_ok());
        assert_eq!(
            DeviceKey::verify_for_device(&k.0, &t, HASH_A, exp),
            Err(LicenseError::Expired)
        );
        let life = payload(Issuer::Admin, 0).sign(&a).unwrap();
        assert!(DeviceKey::verify_for_device(&life.0, &t, HASH_A, u64::from(u32::MAX)).is_ok());
    }

    #[test]
    fn wrong_signer_and_wrong_role_are_rejected() {
        let (a, s, evil) = (
            KeyPair::generate(),
            KeyPair::generate(),
            KeyPair::generate(),
        );
        let t = trust(&a, &s);
        let forged = payload(Issuer::Admin, 0).sign(&evil).unwrap();
        assert_eq!(
            DeviceKey::verify(&forged.0, &t),
            Err(LicenseError::BadSignature)
        );
        // Admin kaliti bilan imzolangan, lekin "server" deb belgilangan
        let mislabeled = payload(Issuer::Server, 0).sign(&a).unwrap();
        assert_eq!(
            DeviceKey::verify(&mislabeled.0, &t),
            Err(LicenseError::BadSignature)
        );
        assert_eq!(
            DeviceKey::verify(&forged.0, &TrustStore::default()),
            Err(LicenseError::NoTrustedKeys)
        );
    }

    #[test]
    fn tampering_with_any_character_breaks_the_key() {
        let (a, s) = (KeyPair::generate(), KeyPair::generate());
        let t = trust(&a, &s);
        let k = payload(Issuer::Admin, NOW + 86_400).sign(&a).unwrap().0;
        let chars: Vec<char> = k.chars().collect();
        let mut tested = 0;
        for i in 6..chars.len() {
            if chars[i] == '-' {
                continue;
            }
            let mut c = chars.clone();
            c[i] = if c[i] == 'A' { 'B' } else { 'A' };
            let bad: String = c.into_iter().collect();
            assert!(
                DeviceKey::verify(&bad, &t).is_err(),
                "belgi {i} o'zgartirilganda kalit tekshiruvdan o'tdi"
            );
            tested += 1;
        }
        assert!(tested > 100);
    }

    #[test]
    fn device_binding_cannot_be_edited_without_the_signing_key() {
        let (a, s) = (KeyPair::generate(), KeyPair::generate());
        let t = trust(&a, &s);
        let p = payload(Issuer::Admin, 0);
        let (_, mut bytes, sig) = DeviceKey::decode_unverified(&p.sign(&a).unwrap().0).unwrap();
        bytes[32..40].copy_from_slice(dev(HASH_B).as_bytes());
        let mut all = bytes.to_vec();
        all.extend_from_slice(&sig);
        let forged = format_groups(&BASE32_NOPAD.encode(&all));
        assert_eq!(
            DeviceKey::verify(&forged, &t),
            Err(LicenseError::BadSignature)
        );
    }

    #[test]
    fn signature_domain_is_separate_from_online_keys() {
        let (a, s) = (KeyPair::generate(), KeyPair::generate());
        let t = trust(&a, &s);
        let p = payload(Issuer::Admin, 0);
        // Bir xil baytlar MJFG1 domeni bilan imzolangan bo'lsa, MJFG2 sifatida qabul qilinmaydi
        let bytes = p.to_bytes().unwrap();
        let sig = a.sign(b"MJFG-KEY-v1", &bytes);
        let mut all = bytes.to_vec();
        all.extend_from_slice(&sig);
        let fake = format_groups(&BASE32_NOPAD.encode(&all));
        assert_eq!(
            DeviceKey::verify(&fake, &t),
            Err(LicenseError::BadSignature)
        );
    }

    #[test]
    fn online_and_offline_formats_are_not_interchangeable() {
        let (a, s) = (KeyPair::generate(), KeyPair::generate());
        let t = trust(&a, &s);
        let online = LicensePayload::new(Issuer::Admin, 1, 2, NOW, 0, default_plans()[1].limits)
            .sign(&a)
            .unwrap();
        assert_eq!(
            DeviceKey::verify(&online.0, &t),
            Err(LicenseError::BadFormat)
        );
        assert!(!is_device_key(&online.0));
        let offline = payload(Issuer::Admin, 0).sign(&a).unwrap();
        assert!(is_device_key(&offline.0));
        assert!(crate::key::LicenseKey::verify(&offline.0, &t).is_err());
    }

    #[test]
    fn parsing_tolerates_spaces_case_and_lookalikes() {
        let (a, s) = (KeyPair::generate(), KeyPair::generate());
        let t = trust(&a, &s);
        let k = payload(Issuer::Admin, 0).sign(&a).unwrap().0;
        let messy = format!(
            "  {}\n",
            k.to_lowercase().replace('-', " ").replace('o', "0")
        );
        assert!(DeviceKey::verify(&messy, &t).is_ok());
        assert_eq!(DeviceKey::canonical(&messy).unwrap(), k);
    }

    #[test]
    fn garbage_is_bad_format() {
        let t = TrustStore::default();
        assert_eq!(DeviceKey::verify("hello", &t), Err(LicenseError::BadFormat));
        assert_eq!(
            DeviceKey::verify("MJFG2-AAAA", &t),
            Err(LicenseError::BadFormat)
        );
        assert!(!is_device_key("hello"));
    }

    #[test]
    fn each_key_gets_unique_id_and_length_is_practical() {
        let a = KeyPair::generate();
        let p1 = payload(Issuer::Admin, 0);
        let p2 = payload(Issuer::Admin, 0);
        assert_ne!(p1.key_id, p2.key_id);
        let k = p1.sign(&a).unwrap().0;
        assert!(k.len() < 200, "{}", k.len());
    }

    #[test]
    fn device_id_of_shows_binding_without_trusting_the_key() {
        let a = KeyPair::generate();
        let k = payload(Issuer::Admin, 0).sign(&a).unwrap();
        assert_eq!(device_id_of(&k.0).unwrap(), dev(HASH_A).to_string());
        let online = LicensePayload::new(Issuer::Admin, 1, 2, NOW, 0, default_plans()[1].limits)
            .sign(&a)
            .unwrap();
        assert_eq!(device_id_of(&online.0), None);
        assert_eq!(device_id_of("junk"), None);
    }

    #[test]
    fn license_payload_conversion_keeps_fields() {
        let p = payload(Issuer::Server, NOW + 5);
        let l = LicensePayload::from(&p);
        assert_eq!(
            (
                l.key_id.as_str(),
                l.user_id,
                l.plan_id,
                l.expires_at,
                l.limits
            ),
            (
                p.key_id.as_str(),
                p.user_id,
                p.plan_id,
                p.expires_at,
                p.limits
            )
        );
    }

    #[test]
    fn payload_json_round_trip_keeps_device() {
        let p = payload(Issuer::Admin, 0);
        let json = serde_json::to_string(&p).unwrap();
        assert!(json.contains("MJ-1DB1-B91C-22AA-0F3D-"), "{json}");
        assert_eq!(serde_json::from_str::<DevicePayload>(&json).unwrap(), p);
        assert!(serde_json::from_str::<DeviceId>("\"MJ-1DB1-B91C-22AA-0F3D-00\"").is_err());
    }

    #[test]
    fn unsupported_version_is_reported() {
        let a = KeyPair::generate();
        let mut bytes = payload(Issuer::Admin, 0).to_bytes().unwrap();
        bytes[0] = 9;
        let sig = a.sign(DOMAIN, &bytes);
        let mut all = bytes.to_vec();
        all.extend_from_slice(&sig);
        let k = format_groups(&BASE32_NOPAD.encode(&all));
        assert_eq!(
            DeviceKey::decode_unverified(&k).map(|_| ()),
            Err(LicenseError::UnsupportedVersion(9))
        );
    }
}
