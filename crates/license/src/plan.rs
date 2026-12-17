//! Tariflar (obuna turlari) va ularning cheklovlari.

use serde::{Deserialize, Serialize};

/// Kalitga yoziladigan cheklovlar.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Limits {
    /// Bitta kalit nechta qurilmada ishlashi mumkin.
    pub max_devices: u8,
    /// Bitta yuklash uchun maksimal ulanishlar.
    pub max_connections: u8,
    /// Bir vaqtda yuklashlar.
    pub max_concurrent: u8,
    /// Brauzer integratsiyasi (kengaytma) ruxsat etilganmi.
    pub browser_integration: bool,
}

impl Limits {
    pub(crate) fn flags(&self) -> u8 {
        u8::from(self.browser_integration)
    }

    pub(crate) fn from_parts(
        max_devices: u8,
        max_connections: u8,
        max_concurrent: u8,
        flags: u8,
    ) -> Self {
        Self {
            max_devices,
            max_connections,
            max_concurrent,
            browser_integration: flags & 1 == 1,
        }
    }
}

/// Bepul rejim (kalitsiz).
pub const FREE_LIMITS: Limits = Limits {
    max_devices: 1,
    max_connections: 2,
    max_concurrent: 1,
    browser_integration: false,
};

/// Kalit qanday bog'lanishi: serverda sanaladigan (onlayn) yoki qurilmaga mixlangan (oflayn).
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Binding {
    /// `MJFG1` kalit: server faollashtiradi, qurilmalar sonini hisoblaydi (standart).
    #[default]
    Online,
    /// `MJFG2` kalit: bitta qurilmaga bog'langan, serversiz tekshiriladi.
    Device,
}

/// Tarif shabloni (admin panel va serverda boshqariladi).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlanTemplate {
    /// Kalitga yoziladigan raqamli ID (1..=65535).
    pub id: u16,
    /// Qisqa kod (`pro_month`) — bot buyruqlarida ishlatiladi.
    pub code: String,
    /// Ko'rinadigan nom.
    pub name: String,
    /// Muddat (kun). 0 — umrbod.
    pub days: u32,
    /// Narx matni (masalan "49 000 so'm").
    pub price: String,
    pub limits: Limits,
    /// Sotuvda bormi (botda ko'rinadimi).
    pub active: bool,
    /// Kalit turi. Eski ma'lumotlarda yo'q bo'lsa `online`.
    #[serde(default)]
    pub binding: Binding,
}

impl PlanTemplate {
    /// Kod formatini tekshiradi: `a-z0-9_`, 2..32 belgi.
    pub fn valid_code(code: &str) -> bool {
        (2..=32).contains(&code.len())
            && code
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    }

    /// Yangi kalitning tugash vaqti. 0 — umrbod.
    pub fn expires_at(&self, issued_at: u64, override_days: Option<u32>) -> u64 {
        match override_days.unwrap_or(self.days) {
            0 => 0,
            d => issued_at + u64::from(d) * 86_400,
        }
    }
}

/// Standart tariflar (birinchi ishga tushishda yaratiladi).
pub fn default_plans() -> Vec<PlanTemplate> {
    let pro = |devices| Limits {
        max_devices: devices,
        max_connections: 32,
        max_concurrent: 16,
        browser_integration: true,
    };
    vec![
        PlanTemplate {
            id: 1,
            code: "trial".into(),
            name: "Sinov (7 kun)".into(),
            days: 7,
            price: "Bepul".into(),
            limits: Limits {
                max_devices: 1,
                max_connections: 8,
                max_concurrent: 3,
                browser_integration: true,
            },
            active: true,
            binding: Binding::Online,
        },
        PlanTemplate {
            id: 2,
            code: "pro_month".into(),
            name: "Pro — 1 oy".into(),
            days: 30,
            price: "29 000 so'm".into(),
            limits: pro(1),
            active: true,
            binding: Binding::Online,
        },
        PlanTemplate {
            id: 3,
            code: "pro_year".into(),
            name: "Pro — 1 yil".into(),
            days: 365,
            price: "249 000 so'm".into(),
            limits: pro(2),
            active: true,
            binding: Binding::Online,
        },
        PlanTemplate {
            id: 4,
            code: "lifetime".into(),
            name: "Umrbod".into(),
            days: 0,
            price: "499 000 so'm".into(),
            limits: pro(3),
            active: true,
            binding: Binding::Online,
        },
    ]
    .into_iter()
    .chain(offline_plans())
    .collect()
}

/// Oflayn (qurilmaga bog'langan) standart tariflar: 1 oy, 3 oy, 1 yil, umrbod.
/// Narxlar boshlang'ich qiymat, admin panelda o'zgartiriladi.
pub fn offline_plans() -> Vec<PlanTemplate> {
    let limits = Limits {
        max_devices: 1,
        max_connections: 32,
        max_concurrent: 16,
        browser_integration: true,
    };
    let mk = |id, code: &str, name: &str, days, price: &str| PlanTemplate {
        id,
        code: code.into(),
        name: name.into(),
        days,
        price: price.into(),
        limits,
        active: true,
        binding: Binding::Device,
    };
    vec![
        mk(11, "off_month", "Oflayn — 1 oy", 30, "29 000 so'm"),
        mk(12, "off_3month", "Oflayn — 3 oy", 90, "69 000 so'm"),
        mk(13, "off_year", "Oflayn — 1 yil", 365, "249 000 so'm"),
        mk(14, "off_lifetime", "Oflayn — umrbod", 0, "499 000 so'm"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_code_rules() {
        assert!(PlanTemplate::valid_code("pro_month"));
        assert!(!PlanTemplate::valid_code("Pro"));
        assert!(!PlanTemplate::valid_code("a"));
        assert!(!PlanTemplate::valid_code("pro-month"));
    }

    #[test]
    fn expires_at_handles_lifetime_and_override() {
        let p = &default_plans()[1];
        assert_eq!(p.expires_at(1000, None), 1000 + 30 * 86_400);
        assert_eq!(p.expires_at(1000, Some(0)), 0);
        assert_eq!(default_plans()[3].expires_at(1000, None), 0);
    }

    #[test]
    fn default_plan_ids_and_codes_are_unique() {
        let p = default_plans();
        let mut ids: Vec<_> = p.iter().map(|x| x.id).collect();
        ids.dedup();
        assert_eq!(ids.len(), p.len());
        assert!(p.iter().all(|x| PlanTemplate::valid_code(&x.code)));
    }

    #[test]
    fn old_plan_json_without_binding_is_online() {
        let old = r#"{"id":2,"code":"pro_month","name":"Pro","days":30,"price":"1",
            "limits":{"max_devices":1,"max_connections":8,"max_concurrent":2,"browser_integration":true},
            "active":true}"#;
        let p: PlanTemplate = serde_json::from_str(old).unwrap();
        assert_eq!(p.binding, Binding::Online);
        let back: PlanTemplate = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(back, p);
    }

    #[test]
    fn offline_plans_cover_month_quarter_year_lifetime() {
        let p = offline_plans();
        let days: Vec<u32> = p.iter().map(|x| x.days).collect();
        assert_eq!(days, vec![30, 90, 365, 0]);
        assert!(p.iter().all(|x| x.binding == Binding::Device));
        assert!(p.iter().all(|x| x.limits.max_devices == 1));
        assert!(p.iter().all(|x| PlanTemplate::valid_code(&x.code)));
        // standart ro'yxatga qo'shilgan, ID va kodlar onlayn tariflar bilan to'qnashmaydi
        let all = default_plans();
        let mut ids: Vec<_> = all.iter().map(|x| x.id).collect();
        ids.sort_unstable();
        ids.dedup();
        let mut codes: Vec<_> = all.iter().map(|x| x.code.clone()).collect();
        codes.sort();
        codes.dedup();
        assert_eq!((ids.len(), codes.len()), (all.len(), all.len()));
        assert_eq!(
            all.iter().filter(|x| x.binding == Binding::Online).count(),
            4
        );
    }

    #[test]
    fn flags_round_trip() {
        let l = default_plans()[2].limits;
        assert_eq!(
            Limits::from_parts(
                l.max_devices,
                l.max_connections,
                l.max_concurrent,
                l.flags()
            ),
            l
        );
    }
}
