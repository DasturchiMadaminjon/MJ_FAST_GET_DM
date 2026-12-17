# 🧬 GENETIC CODE — MJ Fast Get DM'ning genetik kodi

> Bu fayl loyihaning **DNK**si. Unda kod qanday o'zgarsa ham saqlanishi
> shart bo'lgan qoidalar jamlangan: maqsad, invariantlar, protokollar, formatlar
> va nomlash qoidalari. Yangi funksiya qo'shishdan, refaktoring qilishdan yoki AI
> agentga topshiriq berishdan oldin **avval shu fayl o'qiladi**.
>
> Har bir gen (`G-xx`) uni himoya qiluvchi test bilan bog'langan. Gen buzilsa,
> test qizil bo'ladi.

---

## 0. Identifikatsiya

```yaml
name:            MJ Fast Get DM
code_name:       mjfg
version:         0.2.0
identifier:      uz.mjfastget.dm          # Tauri bundle ID va native host nomi
extension_id:    cikgjbnlmhfejcbaaapbhdcknmocfhba   # manifest.json "key" dan
license:         MIT
language:        Rust 2021 (≥1.77) + vanilla JS (build'siz)
ui_framework:    Tauri 2
interface_lang:  o'zbek (lotin)
author:          Madaminjon (MJ)
```

**Missiya:** faylni iloji boricha tez, ishonchli va buzilmagan holda
yuklash; uzilishdan keyin qolgan joyidan davom etish.

**Missiyaga kirmaydi:** DRM'ni chetlab o'tish, boshqa dasturlarning kodi yoki
brendidan foydalanish, foydalanuvchini kuzatish yoki telemetriya.

---

## 1. Asosiy genlar (invariantlar)

| Gen | Qoida | Himoya qiluvchi test |
|---|---|---|
| **G-01** Yaxlitlik | Yakuniy fayl serverdagi fayl bilan baytma-bayt bir xil. Bitta ham `Ok(path)` buzilgan fayl bilan qaytmaydi. | `segmented_download_produces_identical_file`, `retries_when_server_drops_connections` |
| **G-02** To'liq qoplash | Segmentlar `[0, total)` oralig'ini bo'shliqsiz va ustma-ust tushmasdan qoplaydi. `start(n+1) = end(n) + 1`. | `new_splits_evenly_and_covers_all_bytes`, `full_download_simulation_completes` |
| **G-03** Xavfsiz bo'linish | `min_split_bytes ≥ 4 × MAX_WRITE` va bo'linish nuqtasi `mid = cursor + remaining/2`. Yozilayotgan bo'lak (≤ `MAX_WRITE`) hech qachon yangi segmentga tushmaydi. | `validated_clamps_connections_and_min_split`, `assign_splits_largest_remaining_segment_when_all_busy` |
| **G-04** Cursor qonuni | `start ≤ cursor ≤ end + 1`. Cursor faqat `advance()` orqali va faqat oldinga siljiydi. `reserve()` cursor mos kelmasa 0 qaytaradi. | `reserve_returns_zero_on_cursor_mismatch`, `reserve_is_limited_by_shrunk_end` |
| **G-05** Bitta ega | Bir segmentda bir vaqtda faqat bitta worker ishlaydi (`owner`). Egasi diskka saqlanmaydi (`#[serde(skip)]`). | `assign_gives_unowned_segments_first`, `serde_round_trip_drops_owner` |
| **G-06** Atomik meta | `.mjfg.meta` faqat `.tmp` → `rename` orqali yoziladi. Yarim yozilgan meta mavjud bo'lmaydi. | `save_and_load_round_trip` |
| **G-07** O'zgarish = qayta boshlash | Hajm, ETag yoki Last-Modified o'zgarsa, eski `.part` ishlatilmaydi. | `matches_detects_changed_etag_and_size`, `restarts_from_scratch_when_remote_file_changes` |
| **G-08** Resume tejamkorligi | Davom ettirishda allaqachon yuklangan baytlar qayta yuklanmaydi. | `pause_then_resume_continues_without_redownloading` |
| **G-09** Faqat http/https | `file:`, `javascript:`, `data:` va boshqa sxemalar uch qatlamda rad etiladi: kengaytma, host, dvigatel. | `validate_url_rejects_non_http_schemes`, `validate_rejects_bad_schemes_and_commands`, `invalid_url_is_rejected` |
| **G-10** Xavfsiz nom | Diskka yoziladigan har bir nom `filename::sanitize` dan o'tadi. `..`, `/`, `\`, `CON` va boshqa band nomlar taqiqlanadi. Mavjud fayl ustidan yozilmaydi (`unique_path`). | `sanitize_*`, `uses_content_disposition_name_and_avoids_overwrite` |
| **G-11** Lokal IPC | IPC faqat `127.0.0.1` da va ≥256-bit tasodifiy token bilan ishlaydi. Token doimiy vaqtda solishtiriladi. | `tokens_equal_works` |
| **G-12** Chegaralangan kirish | Native xabar ≤ 1 MB, IPC qatori ≤ 64 KB, URL ≤ 8192 belgi. | `rejects_oversized_message` |
| **G-13** Navbat chegarasi | `Downloading` holatidagi vazifalar soni hech qachon `max_concurrent` dan oshmaydi. | `manager_respects_max_concurrent` |
| **G-14** Siqishsiz | Barcha so'rovlar `Accept-Encoding: identity` bilan yuboriladi, chunki siqish Range bilan mos kelmaydi. | `config.rs::build_client` |
| **G-15** Sir yo'q | Kodda, konfiguratsiyada va testlarda token, parol yoki shaxsiy kalit bo'lmaydi. `manifest.json` dagi `key` **ochiq** kalit, uning shaxsiy jufti yo'q qilingan. | `scripts/check-secrets.sh`, gitleaks |
| **G-16** Bir tomonlama bog'liqlik | `engine` ga `app`, `storage`, `tauri` yoki `rusqlite` import qilinmaydi. | Kompilyator (Cargo.toml) |

| **G-17** Imzo — yagona ishonch manbai | Kalit ham, lease ham faqat Ed25519 imzo bilan tasdiqlanadi. Server URL'i, fayl joyi yoki "maxfiy" maydonlar ishonch manbai emas. Imzo domeni ajratilgan: `MJFG-KEY-v1` va `MJFG-LEASE-v1`. | `sign_and_verify_round_trip`, `tampered_key_is_rejected`, `edited_lease_json_is_rejected` |
| **G-18** Rol bo'yicha kalit | `Issuer::Admin` kalitlarini faqat `issuer_keys`, `Issuer::Server` kalitlari va lease'larni faqat `server_keys` tekshiradi. | `issuer_must_match_key_role` |
| **G-19** Qurilmaga bog'lanish | Lease faqat o'zining `device_hash` bilan amal qiladi. Qurilmalar soni `max_devices` dan oshmaydi va bu bitta tranzaksiyada tekshiriladi. | `copied_license_file_does_not_work_on_another_device`, `device_limit_is_enforced_but_same_device_can_reactivate` |
| **G-20** Lease ≤ obuna | `lease_expires ≤ license_expires` (umrbod bo'lmasa). Lease muddati tugasa — bepul rejim, hech qachon "abadiy oflayn" emas. | `issued_key_matches_plan_and_lease_never_outlives_license`, `lease_expiry_requires_online_and_license_expiry_is_reported` |
| **G-21** Bepul rejim — xavfsiz standart | Har qanday noaniqlikda (lease yo'q yoki buzilgan, soat noto'g'ri, bekor qilingan) `FREE_LIMITS` qo'llanadi. Dastur hech qachon bloklanmaydi, faqat cheklanadi. | `no_key_means_free_limits`, `clock_rollback_is_detected`, `untrusted_server_lease_is_ignored` |
| **G-22** Reliz trust'i o'zgarmas | `MJFG_TRUST_FILE` faqat `debug_assertions` build'da ishlaydi. Relizda trust kompilyatsiya paytida joylanadi. | `license.rs::load_trust` (kod tekshiruvi) |
| **G-23** Shaxsiy kalitlar shifrlangan | Admin issuer kaliti va server tokeni faqat vault'da (Argon2id + ChaCha20-Poly1305). `KeyPair` ning `Debug` chiqishida urug' ko'rinmaydi. Vault qulflangan bo'lsa, ma'lumot berilmaydi. | `vault_init_lock_unlock_and_wrong_password`, `debug_does_not_leak_seed`, `seal_open_round_trip_and_wrong_password` |
| **G-24** Bot xavfsizligi | Bot faqat shaxsiy chatda ishlaydi. Admin amallari `TELEGRAM_ADMIN_IDS` bilan cheklangan. Buyurtma faqat `pending` holatdan bir marta o'tadi. Sinov kaliti har bir akkauntga bir marta beriladi. | `group_chats_are_ignored`, `purchase_flow_with_receipt_and_admin_approval`, `trial_is_given_only_once` |
| **G-25** Mijoz noyobligi | Har bir yaratilgan kalitning `key_id` tasodifiy va takrorlanmas. Kalitga mijoz (`user_id`) va tarif (`plan_id`, `limits`) yoziladi. | `generated_keys_are_unique_signed_and_bound_to_customer_and_plan`, `each_key_gets_unique_id` |
| **G-26** Sinov sirlari ajratilgan | Sinov build'i `config/license-trust.json` ni vaqtincha almashtiradi va **doim** asl baytlariga qaytaradi (`finally`). Sinov sirlari faqat `.devdata/` da, sinov paneli `MJFG_ADMIN_DATA_DIR` bilan alohida papkada ishlaydi. | `admin/src-tauri/src/lib.rs::tests::resolve_data_dir_*`, `scripts/mjfg-setup.ps1::Build-ClientWithTrust` |
| **G-27** Chek bo'lmasa tasdiq yo'q | Buyurtma faqat `receipt_at` mavjud bo'lsa tasdiqlanadi. Qoida `LicenseService::decide_order` da (bot, admin API va panel uchun bitta joy); tugmalarni yashirish yetarli emas. Kalit chiqarilmasa buyurtma `pending` ga qaytadi. Rad etish chek bo'lmasa ham mumkin. | `approve_without_receipt_is_refused_and_nothing_is_issued`, `failed_key_issue_reopens_the_order`, `approving_before_receipt_is_refused_even_with_a_stale_button`, `panel_cannot_approve_without_receipt_but_can_after` |
| **G-28** Sozlamalar bazada, bir manba | To'lov ma'lumoti va qo'shimcha adminlar `kv` da; bot va HTTP bitta `Settings` orqali o'qiydi/yozadi. `.env` adminlarini o'chirib bo'lmaydi (qulflanib qolmaslik uchun). Qaror xabari bir marta yetkaziladi (`mark_order_notified`). | `env_admin_cannot_be_removed_but_extra_can`, `settings_roundtrip_and_validation`, `decision_made_elsewhere_is_delivered_to_the_customer_exactly_once` |
| **G-29** Pul yuboriladigan ma'lumot tekshiriladi | Karta raqami faqat raqamlar (13–19) va Luhn bo'yicha to'g'ri bo'lsa qabul qilinadi; takroriy karta rad etiladi. Telegram havola `https://t.me/<nom>` ga keltiriladi, boshqa domen va telefon noto'g'ri bo'lsa rad etiladi. Ro'yxat saqlashda hammasi avval tekshiriladi, xato bo'lsa hech narsa yozilmaydi. Audit jurnaliga to'liq karta raqami yozilmaydi. | `card_number_typos_are_rejected`, `invalid_contacts_are_rejected`, `settings_cards_roundtrip_and_atomic_failure`, `card_commands_are_admin_only_and_audited_without_the_number` |
| **G-30** Kalit turlari imzo domeni bilan ajratilgan | Onlayn kalit (`MJFG1`), lease va oflayn kalit (`MJFG2`) har biri **o'z domen belgisi** bilan imzolanadi (`MJFG-KEY-v1`, `MJFG-LEASE-v1`, `MJFG-DKEY-v1`). Bir tur uchun berilgan imzo boshqasida o'tmaydi; `MJFG2` onlayn aktivatsiyadan o'tmaydi va aksincha. | `signature_domain_is_separate_from_online_keys`, `online_and_offline_formats_are_not_interchangeable`, `offline_key_is_not_accepted_by_online_activation` |
| **G-31** Qurilma ID faqat OS mashina ID dan | Oflayn kalit bog'lanadigan **Qurilma ID** = qurilma xeshining dastlabki 64 biti (`MJ-XXXX-XXXX-XXXX-XXXX-CC`, CRC-8 bilan). Kompyuter nomi yoki foydalanuvchi kiritgan matn ishtirok etmaydi. 8 hex (32 bit) emas: qo'pol kuch bilan soxtalashtirish mumkin bo'lmasligi uchun 64 bit. Yozish xatosi CRC bilan ushlanadi: xato ID ga kalit chiqarilmaydi. | `device_id_uses_first_64_bits_of_the_hash`, `device_id_typo_is_detected_by_check_digits`, `device_key_rejects_bad_id_online_plans_and_unknown_customer` |
| **G-32** Oflayn kalit: bitta kompyuter, tekshiruv tartibi qat'iy | `MJFG2` kalitida qurilma imzolangan baytlar ichida, limit doim 1. Mijoz **imzo → qurilma → muddat** tartibida, serversiz tekshiradi. Soat orqaga surilsa muddatli kalit bloklanadi, umrbod esa yo'q. Oflayn tarif onlayn yo'l bilan, onlayn tarif oflayn yo'l bilan kalit chiqara olmaydi. Oflayn tarif turini keyin o'zgartirib bo'lmaydi (berilgan kalitlar buzilmasin). | `key_works_only_on_its_own_device`, `device_binding_cannot_be_edited_without_the_signing_key`, `offline_key_does_not_work_on_another_device`, `clock_rollback_blocks_timed_offline_keys_but_not_lifetime`, `online_generation_refuses_offline_plans`, `online_issue_refuses_device_plans` |
| **G-33** Bot tokeni shifrlangan va tasdiqlangandan keyin saqlanadi | Panel tokenni serverga yuboradi; server `getMe` bilan tekshiradi, keyin Argon2id + ChaCha20-Poly1305 bilan (kalit server shaxsiy kalitidan) shifrlab saqlaydi. Token API javobida, logda, auditda va xato matnida **yo'q**. Yaroqsiz token ishlab turgan botni to'xtatmaydi va hech narsani o'zgartirmaydi. Bot almashganda Telegram `offset` nolga tushadi. Bitta vaqtda faqat bitta polling. | `valid_token_starts_polling_and_is_stored_encrypted`, `failed_replacement_keeps_the_running_bot_and_the_old_token`, `unknown_token_is_not_saved_and_does_not_start`, `saved_token_survives_a_restart_and_wrong_server_key_cannot_open_it`, `offset_resets_only_when_the_bot_changes`, `bot_start_validates_saves_and_never_echoes_the_token` |
| **G-34** Oflayn kalit faqat admin (issuer) kalitini talab qiladi | `MJFG2` ni tekshirish va faollashtirish uchun trust'da **issuer kaliti** yetadi; server kaliti faqat onlayn (`MJFG1`, lease) uchun shart. Server kaliti yo'q (faqat oflayn) build'da `MJFG1` aniq xabar bilan rad etiladi, `MJFG2` ishlaydi. Issuer ham, server ham bo'sh bo'lsa hamma narsa "sozlanmagan". Keyingi (onlayn) build'da issuer kaliti **o'zgarmasa**, oldin berilgan oflayn kalitlar ishlayveradi. | `offline_only_build_activates_offline_key_without_server_key`, `online_key_is_refused_clearly_in_offline_only_build`, `build_without_any_key_stays_unconfigured`, `offline_ready_needs_only_an_issuer_key` |
| **G-35** Brauzer ko'prigini dastur faqat obuna bilan ulaydi | `bridge_install` ruxsatni (`limits().browser_integration`) tekshiradi va tugma bepul rejimda o'chiq. Manifest faqat bizning kengaytma ID sini (`allowed_origins`) qabul qiladi; ID `extension/manifest.json` dagi `key` dan hisoblangan qiymat bilan mos. Yozuv HKCU ga (administratorsiz), manifest BOM'siz UTF-8. Hech bo'lmaganda bitta brauzer ulansa muvaffaqiyat; host topilmasa hech narsa yozilmaydi. | `free_plan_cannot_install_bridge`, `extension_id_matches_extension_key`, `manifest_trusts_only_our_extension`, `install_without_host_fails_and_touches_nothing`, `status_detects_a_stale_host_path_after_moving_the_app` |

---

## 2. Konstantalar

| Nom | Qiymat | Joy | O'zgartirish |
|---|---|---|---|
| `MAX_WRITE` | 256 KB | `config.rs` | G-03 ni qayta tekshirish shart |
| `min_split_bytes` (std) | 1 MB | `EngineConfig` | ≥ 4·MAX_WRITE |
| `connections` | 8 (1..=32) | `EngineConfig` | |
| `max_retries` | 5 (≤50) | `EngineConfig` | |
| `max_concurrent` | 3 (1..=16) | `AppSettings` | |
| `PROGRESS_TICK` | 500 ms | `downloader.rs` | Meta har 2 tikda (≈1 s) yoziladi |
| `PERSIST_EVERY` | 3 s | `app/lib.rs` | SQLite'ga yozish oralig'i |
| Backoff | 250·2^n ms, ≤ 8 s | `downloader.rs::worker` | |
| `MAX_MESSAGE_BYTES` | 1 MB | `native_host/lib.rs` | |
| `MAX_LINE` (IPC) | 64 KB | `ipc_server.rs` | |
| `META_VERSION` | 1 | `meta.rs` | Format o'zgarsa oshiriladi |
| `SCHEMA_VERSION` | 1 | `storage/lib.rs` | Migratsiya bilan oshiriladi |
| Kalit formati | `MJFG1`, 32+64 bayt | `license/key.rs` | Yangi format → `MJFG2` + versiya bayti |
| `MJFG_LEASE_DAYS` | 7 (1..60) | server `.env` | Oflayn ishlash muddati |
| Heartbeat | 6 soat | `app/lib.rs::license_heartbeat` | |
| `CLOCK_SKEW` | 3600 s | `app/license.rs` | Soat chetlanishiga ruxsat |
| `FREE_LIMITS` | 2 ulanish, 1 parallel, brauzer yo'q | `license/plan.rs` | |
| Rate limit | 30/daqiqa/IP | server `.env` | |
| `MJFG_ADMIN_DATA_DIR` | (bo'sh = `%APPDATA%\\MJ_Fast_Get_Admin`) | `admin/src-tauri/src/lib.rs` | Faqat sinov uchun; bo'sh qiymat e'tiborga olinmaydi |
| Argon2id | m=19 MiB, t=2, p=1 | `license/vault.rs` | Faqat oshirish mumkin (mavjud vault salt bilan ochiladi) |

---

## 3. Fayl formatlari

**Vaqtinchalik fayllar** (yuklash papkasida):
```text
<nom>.mjfg.part        # oldindan ajratilgan (preallocated) ma'lumot
<nom>.mjfg.meta        # JSON, pastga qarang
<nom>.mjfg.meta.tmp    # faqat atomik yozish paytida
```

**`.mjfg.meta` (v1):**
```json
{
  "version": 1,
  "url": "https://asl-url",
  "final_url": "https://redirectdan-keyin",
  "file_name": "file.iso",
  "size": 314572800,
  "etag": "\"abc\"",
  "last_modified": "Wed, 10 Dec 2026 10:00:00 GMT",
  "table": {
    "total": 314572800,
    "segments": [ { "id": 0, "start": 0, "end": 39321599, "cursor": 1048576 } ],
    "next_id": 8
  }
}
```

**`ipc.json`** (`<data_dir>/MJ_Fast_Get_DM/`, Unix'da 0600):
```json
{ "port": 40495, "token": "64 belgili hex" }
```

**`license.json`** (mijoz, `<data_dir>/MJ_Fast_Get_DM/`):
```json
{ "key": "MJFG1-…", "key_id": "8364ebff7659d404", "lease": "<b64url(json)>.<b64url(sig)>",
  "last_seen": 1765510000, "revoked": false, "last_error": null, "last_check": 1765510000 }
```

**`vault.json`** (admin panel):
```json
{ "version": 1, "public_key": "<b64>", "issuer": {"v":1,"salt":"…","nonce":"…","ciphertext":"…"},
  "admin_token": { …shifrlangan… } }
```

**`config/license-trust.json`** — faqat ochiq kalitlar (git'da saqlanadi).

---

## 4. Protokollar

**Kengaytma → Host** (Chrome Native Messaging: `u32 native-endian uzunlik` + UTF-8 JSON):
```json
{ "cmd": "add", "url": "https://…", "file_name": null,
  "referrer": "https://…", "cookies": "a=1; b=2", "user_agent": "Mozilla/5.0 …" }
{ "cmd": "ping", "url": "" }
```

**Host → Dastur** (TCP, bitta qator JSON + `\n`):
```json
{ "token": "…", "cmd": "add", "url": "…", … }
```

**Javob** (ikkala bosqichda ham):
```json
{ "ok": true, "message": "yuklash qo'shildi" }
```

**Dastur → UI** (Tauri hodisalari):
```text
"job-event"     { "kind": "updated", "job": JobInfo } | { "kind": "removed", "job": "<uuid>" }
"browser-added" JobInfo
```

**UI → Dastur** (Tauri buyruqlari): `list_jobs`, `add_download`, `pause_job`,
`resume_job`, `remove_job`, `pause_all`, `resume_all`, `get_settings`,
`save_settings`, `pick_folder`, `open_file`, `open_folder`, `app_info`.

**Litsenziya API** — to'liq ro'yxat `OBUNA_TIZIMI.md` §5 da. Mijoz qatlamida xato kodlari bo'yicha xatti-harakat:
- `revoked` → bekor qilingan holat, lease o'chiriladi;
- `not_activated` yoki `not_found` → saqlangan kalit bilan avtomatik qayta aktivatsiya;
- tarmoq xatosi → mavjud lease saqlanadi (oflayn rejim).

---

## 5. Holatlar mashinasi (o'zgarmas)

```text
Queued → Downloading → { Completed | Failed | Paused }
Paused | Failed → Queued            (resume)
Downloading | Queued → Paused       (pause yoki dastur qayta ochilganda)
Completed — terminal holat
```

**Obuna holati (mijoz):**
```text
Free ──activate──► Active ──lease tugadi / soat noto'g'ri──► NeedsOnline ──validate ok──► Active
                    │  └──license_expires──► Expired
                    └──server: revoked──► Revoked ──server: unrevoke + validate──► Active
deactivate → Free
```

Yangi holat qo'shilsa, `manager.rs`, `app.js` (`STATUS_TEXT`, `matches`) va shu
bo'lim birga yangilanadi.

---

## 6. Nomlash va kod qoidalari

| Nima | Qoida | Misol |
|---|---|---|
| Crate | `mjfg-<qism>` | `mjfg-engine` |
| Test | `<harakat>_<holat>_<natija>` | `reserve_returns_zero_on_cursor_mismatch` |
| Xato xabarlari | O'zbekcha, kichik harf bilan, oxirida nuqtasiz | `"serverdagi fayl o'zgargan"` |
| Log | `tracing`, kalit=qiymat maydonlari bilan | `info!(path = %p, "yuklash tugadi")` |
| Commit | Conventional Commits | `feat(engine): HLS qo'llab-quvvatlash` |
| Branch | `feature/…`, `fix/…`, `test/…`, `docs/…` | `fix/resume-etag` |
| Panic | Kutubxona kodida `unwrap()` taqiqlangan (testlardan tashqari). Mutex zaharlansa `into_inner()` bilan tiklanadi. | |
| UI matni | Faqat `textContent`, hech qachon `innerHTML` emas | |

**SOLID xaritasi:** har bir modul bitta vazifani bajaradi (§2 ARCHITECTURE.md).
`segmenter` sof mantiq bo'lib, IO qilmaydi. `downloader` IO qiladi, lekin
qarorlarni `segmenter` dan oladi. `app` faqat orkestratsiya qiladi.

---

## 7. Taqiqlangan "mutatsiyalar"

1. ❌ `Accept-Encoding: gzip` yoki siqishni yoqish (G-14 buziladi).
2. ❌ Cursor'ni `advance()` dan boshqa joyda o'zgartirish (G-04).
3. ❌ Meta faylni to'g'ridan-to'g'ri, `.tmp` siz yozish (G-06).
4. ❌ IPC'ni `0.0.0.0` da tinglash yoki tokenni o'chirish (G-11).
5. ❌ Tauri capability'ga `fs:*`, `shell:*` yoki `http:*` qo'shish (kerak bo'lsa, Rust buyrug'i yozing).
6. ❌ Kengaytmaga analitika qo'shish yoki ma'lumotni native host'dan boshqa joyga yuborish.
7. ❌ `unique_path` ni chetlab o'tib, mavjud fayl ustidan yozish (G-10).
8. ❌ Kodga token yoki parol yozish (G-15). Ular faqat `.env` da va GitHub Secrets'da saqlanadi.
9. ❌ Mijozda imzosiz "bypass" rejimi yoki `MJFG_TRUST_FILE` ni relizda yoqish (G-22).
10. ❌ Qurilmalar limitini tranzaksiyadan tashqarida tekshirish (G-19 poyga holati).
    ❌ `MJFG1`, lease va `MJFG2` uchun bitta imzo domenidan foydalanish (G-30).
    ❌ Qurilma ID ni kompyuter nomidan yoki 64 bitdan qisqa izdan hosil qilish (G-31).
    ❌ Bot tokenini ochiq matnda saqlash, javob/log/auditga yozish yoki tekshirilmagan tokenni saqlash (G-33).
    ❌ Oflayn kalitni faollashtirishni server kalitiga bog'lash yoki admin (issuer) kalitini o'zgartirib oldin berilgan oflayn kalitlarni yaroqsiz qilish (G-34).
    ❌ Brauzer ko'prigini obunani tekshirmasdan ulash yoki `allowed_origins` ga boshqa kengaytma ID qo'shish, registrga HKLM (administrator) yozish (G-35).
11. ❌ Lease muddatini `license_expires` dan uzun qilish yoki oflayn muddatni cheksiz qilish (G-20).
12. ❌ Shaxsiy kalitni (`seed`) log, xato xabari yoki UI'ga chiqarish (G-23).
13. ❌ Sinov skriptida `config/license-trust.json` ni tiklamasdan qoldirish yoki sinov kalitlarini commit qilish (G-26).
14. ❌ Chek yuborilmagan buyurtmani tasdiqlash yoki shu qoidani faqat UI tugmasi bilan (serverdan tashqarida) ta'minlash (G-27).

---

## 8. Yangi funksiya qo'shish retsepti (TDD)

```text
📌 Muammo:   …
📌 Sabab:    …
📌 Yechim:   qaysi modul? (§2 jadval) — yangi modul kerakmi?
📌 Xavf:     qaysi genlarga (G-xx) tegadi?
📌 Test:     avval qizil test → minimal kod → yashil → refaktoring
📌 Fayllar:  kod + test + ARCHITECTURE.md + (kerak bo'lsa) GENETIC_CODE.md + CHANGELOG.md
```

Tekshiruv: `./scripts/check.sh` yashil bo'lishi kerak. Shundan keyingina commit qilinadi.
