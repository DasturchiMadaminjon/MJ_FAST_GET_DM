//! Admin panel yadrosini buyruq qatoridan ishlatish (avtomatlashtirish va sinov uchun).
//!
//! ```text
//! cargo run -p mjfg-admin --example admin_cli -- <papka> <parol> init
//! cargo run -p mjfg-admin --example admin_cli -- <papka> <parol> customer "<ism>" [telegram_id]
//! cargo run -p mjfg-admin --example admin_cli -- <papka> <parol> keygen <mijoz_id> <tarif_id> [soni] [kun]
//! cargo run -p mjfg-admin --example admin_cli -- <papka> <parol> revoke <key_id> "<sabab>"
//! cargo run -p mjfg-admin --example admin_cli -- <papka> <parol> server <url> <token>
//! cargo run -p mjfg-admin --example admin_cli -- <papka> <parol> sync
//! cargo run -p mjfg-admin --example admin_cli -- <papka> <parol> keys
//! ```

use mjfg_admin::core::AdminCore;
use mjfg_admin::store::Customer;

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.len() < 3 {
        eprintln!("Foydalanish: admin_cli <papka> <parol> <buyruq> [argumentlar]");
        std::process::exit(2);
    }
    let core = AdminCore::open(std::path::Path::new(&a[0])).expect("ochilmadi");
    let pass = &a[1];
    let r: Result<String, String> = async {
        if a[2] == "init" {
            return core
                .init(pass)
                .map(|pk| format!("MJFG_ISSUER_PUBKEYS={pk}"));
        }
        core.unlock(pass)?;
        match a[2].as_str() {
            "customer" => core
                .save_customer(&Customer {
                    id: 0,
                    name: a[3].clone(),
                    phone: String::new(),
                    telegram_id: a.get(4).and_then(|s| s.parse().ok()),
                    note: String::new(),
                    created_at: 0,
                    key_count: 0,
                })
                .map(|id| id.to_string()),
            "keygen" => core
                .generate_keys(
                    a[3].parse().map_err(|_| "mijoz_id")?,
                    a[4].parse().map_err(|_| "tarif_id")?,
                    a.get(6).and_then(|s| s.parse().ok()),
                    a.get(5).and_then(|s| s.parse().ok()).unwrap_or(1),
                    "cli",
                )
                .map(|ks| {
                    ks.into_iter()
                        .map(|k| format!("{} {}", k.key_id, k.key))
                        .collect::<Vec<_>>()
                        .join("\n")
                }),
            // devkey <mijoz_id> <tarif_id> <qurilma_ID> — oflayn (MJFG2) kalit
            "devkey" => core
                .generate_device_key(
                    a[3].parse().map_err(|_| "mijoz_id")?,
                    a[4].parse().map_err(|_| "tarif_id")?,
                    &a[5],
                    "cli",
                )
                .map(|k| format!("{} {}", k.key_id, k.key)),
            "revoke" => core
                .set_revoked(&a[3], true, a.get(4).map(String::as_str).unwrap_or(""))
                .map(|_| "ok".into()),
            "server" => core
                .save_server_settings(&a[3], a.get(4).map(String::as_str))
                .map(|_| "ok".into()),
            "sync" => core.sync().await.map(|r| format!("{r:?}")),
            "keys" => core
                .store
                .list_keys(None)
                .map_err(|e| e.to_string())
                .map(|ks| {
                    ks.iter()
                        .map(|k| {
                            format!(
                                "{} {} {} revoked={} devices={} synced={}",
                                k.key_id,
                                k.customer_name,
                                k.plan_name,
                                k.revoked,
                                k.devices.len(),
                                k.synced
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                }),
            other => Err(format!("noma'lum buyruq: {other}")),
        }
    }
    .await;
    match r {
        Ok(s) => println!("{s}"),
        Err(e) => {
            eprintln!("Xato: {e}");
            std::process::exit(1);
        }
    }
}
