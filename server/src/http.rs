//! HTTP API (axum).

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::{ConnectInfo, DefaultBodyLimit, Path, Query, Request, State};
use axum::http::{header, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use mjfg_license::api::{
    codes, ActivateRequest, ApiError, DeactivateRequest, ImportKeysRequest, IssueRequest,
    LeaseResponse, PlansPayload, RevokeRequest, SettingsPayload, ValidateRequest,
};
use serde::Deserialize;

use crate::botctl::BotController;
use crate::service::{LicenseService, ServiceError};
use crate::settings::Settings;

/// HTTP qatlami holati.
#[derive(Clone)]
pub struct AppState {
    pub svc: Arc<LicenseService>,
    pub settings: Arc<Settings>,
    pub bot: Arc<BotController>,
    pub admin_token: Arc<String>,
    pub trust_proxy: bool,
    pub limiter: Arc<RateLimiter>,
}

// ───────────────────────── xatolar ─────────────────────────

impl IntoResponse for ServiceError {
    fn into_response(self) -> Response {
        let status = match &self {
            Self::BadKey | Self::BadRequest(_) => StatusCode::BAD_REQUEST,
            Self::Expired | Self::Revoked(_) | Self::DeviceLimit(_) | Self::NotActivated => {
                StatusCode::FORBIDDEN
            }
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        };
        let message = match &self {
            // ichki tafsilotlar tashqariga chiqmaydi
            Self::Internal(m) => {
                tracing::error!(error = %m, "ichki xato");
                "ichki server xatosi".to_string()
            }
            e => e.to_string(),
        };
        (
            status,
            Json(ApiError {
                code: self.code().into(),
                message,
            }),
        )
            .into_response()
    }
}

fn api_err(status: StatusCode, code: &str, msg: &str) -> Response {
    (
        status,
        Json(ApiError {
            code: code.into(),
            message: msg.into(),
        }),
    )
        .into_response()
}

// ───────────────────────── rate limit ─────────────────────────

/// Oddiy "fixed window" cheklovchi: bitta IP uchun daqiqasiga N so'rov.
pub struct RateLimiter {
    per_min: u32,
    hits: Mutex<HashMap<IpAddr, (Instant, u32)>>,
}

impl RateLimiter {
    pub fn new(per_min: u32) -> Self {
        Self {
            per_min,
            hits: Mutex::new(HashMap::new()),
        }
    }

    pub fn allow(&self, ip: IpAddr) -> bool {
        let mut map = self.hits.lock().unwrap_or_else(|p| p.into_inner());
        let now = Instant::now();
        if map.len() > 50_000 {
            map.retain(|_, (t, _)| now.duration_since(*t) < Duration::from_secs(60));
        }
        let e = map.entry(ip).or_insert((now, 0));
        if now.duration_since(e.0) >= Duration::from_secs(60) {
            *e = (now, 0);
        }
        e.1 += 1;
        e.1 <= self.per_min
    }
}

fn client_ip(req: &Request, trust_proxy: bool) -> IpAddr {
    if trust_proxy {
        if let Some(ip) = req
            .headers()
            .get("x-forwarded-for")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(',').next())
            .and_then(|v| v.trim().parse().ok())
        {
            return ip;
        }
    }
    req.extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip())
        .unwrap_or(IpAddr::from([127, 0, 0, 1]))
}

#[derive(Clone, Copy)]
struct ClientIp(IpAddr);

async fn rate_limit(State(st): State<AppState>, mut req: Request, next: Next) -> Response {
    let ip = client_ip(&req, st.trust_proxy);
    if !st.limiter.allow(ip) {
        return api_err(
            StatusCode::TOO_MANY_REQUESTS,
            codes::RATE_LIMITED,
            "juda ko'p so'rov, birozdan keyin urinib ko'ring",
        );
    }
    req.extensions_mut().insert(ClientIp(ip));
    next.run(req).await
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

async fn admin_auth(State(st): State<AppState>, req: Request, next: Next) -> Response {
    if st.admin_token.is_empty() {
        return api_err(
            StatusCode::UNAUTHORIZED,
            codes::UNAUTHORIZED,
            "admin API o'chirilgan (MJFG_ADMIN_TOKEN yo'q)",
        );
    }
    let ok = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .is_some_and(|t| ct_eq(t.trim().as_bytes(), st.admin_token.as_bytes()));
    if !ok {
        return api_err(StatusCode::UNAUTHORIZED, codes::UNAUTHORIZED, "ruxsat yo'q");
    }
    next.run(req).await
}

// ───────────────────────── marshrutlar ─────────────────────────

/// To'liq router.
pub fn router(state: AppState) -> Router {
    let public = Router::new()
        .route("/api/v1/activate", post(activate))
        .route("/api/v1/validate", post(validate))
        .route("/api/v1/deactivate", post(deactivate))
        .route("/api/v1/trust", get(trust));

    let admin = Router::new()
        .route("/admin/v1/stats", get(stats))
        .route("/admin/v1/keys", get(list_keys))
        .route("/admin/v1/keys/import", post(import_keys))
        .route("/admin/v1/keys/issue", post(issue_key))
        .route("/admin/v1/keys/{key_id}", get(get_key))
        .route("/admin/v1/keys/{key_id}/revoke", post(revoke))
        .route("/admin/v1/keys/{key_id}/unrevoke", post(unrevoke))
        .route(
            "/admin/v1/keys/{key_id}/devices/{device_hash}",
            delete(remove_device),
        )
        .route("/admin/v1/plans", get(get_plans).put(put_plans))
        .route("/admin/v1/orders", get(list_orders))
        .route("/admin/v1/orders/{id}/approve", post(approve_order))
        .route("/admin/v1/orders/{id}/reject", post(reject_order))
        .route("/admin/v1/settings", get(get_settings).put(put_settings))
        .route("/admin/v1/bot", get(bot_status))
        .route("/admin/v1/bot/start", post(bot_start))
        .route("/admin/v1/bot/stop", post(bot_stop))
        .route("/admin/v1/bot/token", delete(bot_forget))
        .layer(middleware::from_fn_with_state(state.clone(), admin_auth));

    Router::new()
        .merge(public)
        .merge(admin)
        .layer(middleware::from_fn_with_state(state.clone(), rate_limit))
        .route(
            "/api/v1/health",
            get(|| async {
                Json(serde_json::json!({"ok": true, "version": env!("CARGO_PKG_VERSION")}))
            }),
        )
        .layer(DefaultBodyLimit::max(4 * 1024 * 1024))
        .with_state(state)
}

fn ip_of(headers_ip: Option<axum::Extension<ClientIp>>) -> String {
    headers_ip.map(|e| e.0 .0.to_string()).unwrap_or_default()
}

async fn activate(
    State(st): State<AppState>,
    ip: Option<axum::Extension<ClientIp>>,
    Json(r): Json<ActivateRequest>,
) -> Result<Json<LeaseResponse>, ServiceError> {
    let lease = st.svc.activate(
        &r.key,
        &r.device_hash,
        &r.device_name,
        &r.app_version,
        &ip_of(ip),
    )?;
    Ok(Json(LeaseResponse { lease }))
}

async fn validate(
    State(st): State<AppState>,
    ip: Option<axum::Extension<ClientIp>>,
    Json(r): Json<ValidateRequest>,
) -> Result<Json<LeaseResponse>, ServiceError> {
    let lease = st
        .svc
        .validate(&r.key_id, &r.device_hash, &r.app_version, &ip_of(ip))?;
    Ok(Json(LeaseResponse { lease }))
}

async fn deactivate(
    State(st): State<AppState>,
    Json(r): Json<DeactivateRequest>,
) -> Result<StatusCode, ServiceError> {
    st.svc.deactivate(&r.key_id, &r.device_hash)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn trust(State(st): State<AppState>) -> impl IntoResponse {
    Json(st.svc.trust_config())
}

async fn stats(State(st): State<AppState>) -> Result<impl IntoResponse, ServiceError> {
    Ok(Json(st.svc.stats()?))
}

#[derive(Deserialize)]
struct KeysQuery {
    user_id: Option<u64>,
}

async fn list_keys(
    State(st): State<AppState>,
    Query(q): Query<KeysQuery>,
) -> Result<impl IntoResponse, ServiceError> {
    Ok(Json(st.svc.keys(q.user_id)?))
}

async fn get_key(
    State(st): State<AppState>,
    Path(key_id): Path<String>,
) -> Result<impl IntoResponse, ServiceError> {
    Ok(Json(st.svc.key(&key_id)?))
}

async fn import_keys(
    State(st): State<AppState>,
    Json(r): Json<ImportKeysRequest>,
) -> Result<impl IntoResponse, ServiceError> {
    Ok(Json(st.svc.import(&r.keys)?))
}

async fn issue_key(
    State(st): State<AppState>,
    Json(r): Json<IssueRequest>,
) -> Result<impl IntoResponse, ServiceError> {
    // Oflayn (`device`) tarif qurilma ID siz chiqarilmaydi; onlayn tarifga ID berilmaydi.
    let rec = match r
        .device_id
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty())
    {
        Some(dev) => st
            .svc
            .issue_device(r.user_id, &r.plan_code, dev, &r.note, "admin_api")?,
        None => st
            .svc
            .issue(r.user_id, &r.plan_code, r.days, &r.note, "admin_api")?,
    };
    Ok(Json(rec))
}

async fn revoke(
    State(st): State<AppState>,
    Path(key_id): Path<String>,
    body: Option<Json<RevokeRequest>>,
) -> Result<StatusCode, ServiceError> {
    let reason = body.map(|b| b.0.reason).unwrap_or_default();
    st.svc.revoke(&key_id, &reason, "admin_api")?;
    Ok(StatusCode::NO_CONTENT)
}

async fn unrevoke(
    State(st): State<AppState>,
    Path(key_id): Path<String>,
) -> Result<StatusCode, ServiceError> {
    st.svc.unrevoke(&key_id, "admin_api")?;
    Ok(StatusCode::NO_CONTENT)
}

async fn remove_device(
    State(st): State<AppState>,
    Path((key_id, device_hash)): Path<(String, String)>,
) -> Result<StatusCode, ServiceError> {
    st.svc.deactivate(&key_id, &device_hash)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn get_plans(State(st): State<AppState>) -> Result<impl IntoResponse, ServiceError> {
    Ok(Json(PlansPayload {
        plans: st.svc.plans()?,
    }))
}

async fn put_plans(
    State(st): State<AppState>,
    Json(p): Json<PlansPayload>,
) -> Result<StatusCode, ServiceError> {
    st.svc.save_plans(&p.plans)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct OrdersQuery {
    limit: Option<u32>,
}

async fn list_orders(
    State(st): State<AppState>,
    Query(q): Query<OrdersQuery>,
) -> Result<impl IntoResponse, ServiceError> {
    Ok(Json(
        st.svc.order_views(q.limit.unwrap_or(100).clamp(1, 500))?,
    ))
}

async fn decide_order_http(
    st: &AppState,
    id: i64,
    approve: bool,
) -> Result<Json<mjfg_license::api::OrderView>, ServiceError> {
    // Mijozga xabarni bot fon vazifasi yetkazadi (bir marta, bot ishlayotgan bo'lsa).
    st.svc.decide_order(id, approve, 0, "admin_panel")?;
    st.svc
        .order_views(500)?
        .into_iter()
        .find(|o| o.id == id)
        .map(Json)
        .ok_or(ServiceError::NotFound)
}

async fn approve_order(
    State(st): State<AppState>,
    Path(id): Path<i64>,
) -> Result<impl IntoResponse, ServiceError> {
    decide_order_http(&st, id, true).await
}

async fn reject_order(
    State(st): State<AppState>,
    Path(id): Path<i64>,
) -> Result<impl IntoResponse, ServiceError> {
    decide_order_http(&st, id, false).await
}

fn settings_payload(st: &AppState) -> SettingsPayload {
    SettingsPayload {
        payment_info: st.settings.payment_info(),
        cards: st.settings.cards(),
        contacts: st.settings.contacts(),
        admin_ids: st.settings.extra_admin_ids(),
        env_admin_ids: st.settings.env_admin_ids(),
    }
}

// ───────────── Telegram bot (token paneldan) ─────────────

/// `POST /admin/v1/bot/start` tanasi. Token bo'sh bo'lsa — saqlangan/muhit tokenidan yoqiladi.
#[derive(Deserialize, Default)]
struct BotStartRequest {
    #[serde(default)]
    token: String,
}

async fn bot_status(State(st): State<AppState>) -> impl IntoResponse {
    Json(st.bot.status().await)
}

async fn bot_start(
    State(st): State<AppState>,
    body: Option<Json<BotStartRequest>>,
) -> Result<impl IntoResponse, ServiceError> {
    let req = body.map(|Json(b)| b).unwrap_or_default();
    let status = if req.token.trim().is_empty() {
        st.bot.start().await
    } else {
        st.bot.apply_token(&req.token).await
    }
    .map_err(ServiceError::BadRequest)?;
    Ok(Json(status))
}

async fn bot_stop(State(st): State<AppState>) -> impl IntoResponse {
    Json(st.bot.stop().await)
}

async fn bot_forget(State(st): State<AppState>) -> impl IntoResponse {
    Json(st.bot.forget().await)
}

async fn get_settings(State(st): State<AppState>) -> impl IntoResponse {
    Json(settings_payload(&st))
}

async fn put_settings(
    State(st): State<AppState>,
    Json(p): Json<SettingsPayload>,
) -> Result<impl IntoResponse, ServiceError> {
    // Avval hammasini tekshiramiz, keyin yozamiz: xato bo'lsa hech narsa o'zgarmaydi.
    let cards = st.settings.validate_cards(&p.cards)?;
    let contacts = st.settings.validate_contacts(&p.contacts)?;
    let admins = st.settings.validate_admin_ids(&p.admin_ids)?;
    let note = Settings::validate_payment_info(&p.payment_info)?;
    st.settings.set_payment_info(&note)?;
    st.settings.set_cards(&cards)?;
    st.settings.set_contacts(&contacts)?;
    st.settings.set_extra_admin_ids(&admins)?;
    st.svc.db.audit(
        "admin_panel",
        "settings_changed",
        &format!(
            "cards={} contacts={} admins={}",
            cards.len(),
            contacts.len(),
            admins.len()
        ),
    );
    Ok(Json(settings_payload(&st)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::tests::{admin_key, fixture};
    use axum::body::Body;
    use http_body_util::BodyExt;
    use mjfg_license::now_secs;
    use tower::ServiceExt;

    const TOKEN: &str = "test-admin-token-0123456789abcdef";

    fn app(per_min: u32) -> (Router, crate::service::tests::Fixture) {
        let f = fixture();
        // Fixture'ning service'ini ko'chirib bo'lmaydi — yangisini shu DB bilan quramiz
        let svc = Arc::new(
            LicenseService::new(
                f.svc.db.clone(),
                mjfg_license::KeyPair::generate(),
                &[f.admin.public_b64()],
                7,
            )
            .unwrap(),
        );
        let settings = Arc::new(Settings::new(
            f.svc.db.clone(),
            vec![1000],
            "ENV: karta".into(),
        ));
        let bot = BotController::new(
            svc.clone(),
            vec![1000],
            "ENV: karta".into(),
            String::new(),
            crate::botctl::tests::MockFactory::with(&[(
                crate::botctl::tests::T1,
                1_234_567_890,
                "mj_test_bot",
            )]),
        );
        let st = AppState {
            svc,
            settings,
            bot,
            admin_token: Arc::new(TOKEN.into()),
            trust_proxy: false,
            limiter: Arc::new(RateLimiter::new(per_min)),
        };
        (router(st), f)
    }

    async fn call(
        app: &Router,
        method: &str,
        uri: &str,
        token: Option<&str>,
        body: serde_json::Value,
    ) -> (StatusCode, serde_json::Value) {
        let mut b = axum::http::Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json");
        if let Some(t) = token {
            b = b.header("authorization", format!("Bearer {t}"));
        }
        let resp = app
            .clone()
            .oneshot(b.body(Body::from(body.to_string())).unwrap())
            .await
            .unwrap();
        let status = resp.status();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
        )
    }

    const DEV: &str = "cccccccccccccccccccccccccccccccc";

    #[tokio::test]
    async fn bot_endpoints_require_the_admin_token() {
        let (app, _f) = app(100);
        for (m, u) in [
            ("GET", "/admin/v1/bot"),
            ("POST", "/admin/v1/bot/start"),
            ("POST", "/admin/v1/bot/stop"),
            ("DELETE", "/admin/v1/bot/token"),
        ] {
            let (s, _) = call(&app, m, u, None, serde_json::json!({"token": ""})).await;
            assert_eq!(s, StatusCode::UNAUTHORIZED, "{m} {u}");
        }
    }

    #[tokio::test]
    async fn bot_start_validates_saves_and_never_echoes_the_token() {
        use crate::botctl::tests::T1;
        let (app, _f) = app(100);
        let (s, v) = call(
            &app,
            "GET",
            "/admin/v1/bot",
            Some(TOKEN),
            serde_json::Value::Null,
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{v}");
        assert_eq!(
            (v["running"].as_bool(), v["has_saved_token"].as_bool()),
            (Some(false), Some(false))
        );

        // yaroqsiz shakl va noma'lum token — 400, xabarda token yo'q
        for bad in [
            "abc",
            concat!("9999999999", ":AAH-unknown_token_zzzzzzzzzzzzzzzzzzzzzzzz"),
        ] {
            let (s, v) = call(
                &app,
                "POST",
                "/admin/v1/bot/start",
                Some(TOKEN),
                serde_json::json!({"token": bad}),
            )
            .await;
            assert_eq!(s, StatusCode::BAD_REQUEST, "{v}");
            assert!(!v.to_string().contains("AAH-unknown"), "{v}");
        }

        let (s, v) = call(
            &app,
            "POST",
            "/admin/v1/bot/start",
            Some(TOKEN),
            serde_json::json!({"token": T1}),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{v}");
        assert_eq!(v["running"], true);
        assert_eq!(v["username"], "mj_test_bot");
        assert_eq!(v["source"], "panel");
        assert!(!v.to_string().contains("AAH-test"), "javobda token: {v}");

        let (_, v) = call(
            &app,
            "GET",
            "/admin/v1/bot",
            Some(TOKEN),
            serde_json::Value::Null,
        )
        .await;
        assert_eq!(
            (v["running"].as_bool(), v["has_saved_token"].as_bool()),
            (Some(true), Some(true))
        );
        assert!(!v.to_string().contains("AAH-test"));
    }

    #[tokio::test]
    async fn bot_stop_and_remove_token() {
        use crate::botctl::tests::T1;
        let (app, _f) = app(100);
        call(
            &app,
            "POST",
            "/admin/v1/bot/start",
            Some(TOKEN),
            serde_json::json!({"token": T1}),
        )
        .await;
        let (s, v) = call(
            &app,
            "POST",
            "/admin/v1/bot/stop",
            Some(TOKEN),
            serde_json::Value::Null,
        )
        .await;
        assert_eq!(
            (s, v["running"].as_bool(), v["has_saved_token"].as_bool()),
            (StatusCode::OK, Some(false), Some(true))
        );
        // tokensiz «start» — saqlangan tokendan qayta yoqadi
        let (s, v) = call(
            &app,
            "POST",
            "/admin/v1/bot/start",
            Some(TOKEN),
            serde_json::json!({}),
        )
        .await;
        assert_eq!(
            (s, v["running"].as_bool()),
            (StatusCode::OK, Some(true)),
            "{v}"
        );
        let (s, v) = call(
            &app,
            "DELETE",
            "/admin/v1/bot/token",
            Some(TOKEN),
            serde_json::Value::Null,
        )
        .await;
        assert_eq!(
            (s, v["running"].as_bool(), v["has_saved_token"].as_bool()),
            (StatusCode::OK, Some(false), Some(false))
        );
        // saqlangan token ham, env ham yo'q: tokensiz «start» — tushunarli xato
        let (s, v) = call(
            &app,
            "POST",
            "/admin/v1/bot/start",
            Some(TOKEN),
            serde_json::json!({}),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{v}");
    }

    #[tokio::test]
    async fn activate_then_validate_over_http() {
        let (app, f) = app(100);
        let key = admin_key(&f, 1, 0);
        let (s, v) = call(
            &app,
            "POST",
            "/api/v1/activate",
            None,
            serde_json::json!({
                "key": key, "device_hash": DEV, "device_name": "PC", "app_version": "0.2.0"
            }),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{v}");
        assert!(v["lease"].as_str().unwrap().contains('.'));

        let kid = mjfg_license::LicenseKey::decode_unverified(&key)
            .unwrap()
            .0
            .key_id;
        let (s, _) = call(
            &app,
            "POST",
            "/api/v1/validate",
            None,
            serde_json::json!({
                "key_id": kid, "device_hash": DEV, "app_version": "0.2.0"
            }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
    }

    #[tokio::test]
    async fn errors_have_codes() {
        let (app, _) = app(100);
        let (s, v) = call(
            &app,
            "POST",
            "/api/v1/activate",
            None,
            serde_json::json!({
                "key": "MJFG1-BAD", "device_hash": DEV, "device_name": "PC", "app_version": "1"
            }),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        assert_eq!(v["code"], "bad_key");
    }

    #[tokio::test]
    async fn admin_api_requires_token() {
        let (app, _) = app(100);
        assert_eq!(
            call(&app, "GET", "/admin/v1/stats", None, serde_json::json!({}))
                .await
                .0,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            call(
                &app,
                "GET",
                "/admin/v1/stats",
                Some("wrong-token-wrong-token-wrong"),
                serde_json::json!({})
            )
            .await
            .0,
            StatusCode::UNAUTHORIZED
        );
        let (s, v) = call(
            &app,
            "GET",
            "/admin/v1/stats",
            Some(TOKEN),
            serde_json::json!({}),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(v["keys_total"], 0);
    }

    #[tokio::test]
    async fn admin_issue_revoke_flow() {
        let (app, _) = app(100);
        let (s, rec) = call(
            &app,
            "POST",
            "/admin/v1/keys/issue",
            Some(TOKEN),
            serde_json::json!({
                "user_id": 5, "plan_code": "pro_year"
            }),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{rec}");
        let kid = rec["key_id"].as_str().unwrap().to_string();
        let (s, _) = call(
            &app,
            "POST",
            &format!("/admin/v1/keys/{kid}/revoke"),
            Some(TOKEN),
            serde_json::json!({"reason":"test"}),
        )
        .await;
        assert_eq!(s, StatusCode::NO_CONTENT);
        let (_, k) = call(
            &app,
            "GET",
            &format!("/admin/v1/keys/{kid}"),
            Some(TOKEN),
            serde_json::json!({}),
        )
        .await;
        assert_eq!(k["revoked"], true);
        let (_, all) = call(
            &app,
            "GET",
            "/admin/v1/keys?user_id=5",
            Some(TOKEN),
            serde_json::json!({}),
        )
        .await;
        assert_eq!(all.as_array().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn admin_issue_offline_key_requires_and_validates_device_id() {
        let (app, _) = app(100);
        let id = mjfg_license::DeviceId::from_hash("1db1b91c22aa0f3d5e6f708192a3b4c5")
            .unwrap()
            .to_string();
        // qurilma ID siz oflayn tarif rad etiladi
        let (s, _) = call(
            &app,
            "POST",
            "/admin/v1/keys/issue",
            Some(TOKEN),
            serde_json::json!({"user_id": 5, "plan_code": "off_year"}),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        // noto'g'ri nazorat belgisi rad etiladi
        let (s, _) = call(
            &app,
            "POST",
            "/admin/v1/keys/issue",
            Some(TOKEN),
            serde_json::json!({"user_id": 5, "plan_code": "off_year", "device_id": "MJ-1DB1-B91C-22AA-0F3D-00"}),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        // to'g'ri ID bilan chiqariladi
        let (s, rec) = call(
            &app,
            "POST",
            "/admin/v1/keys/issue",
            Some(TOKEN),
            serde_json::json!({"user_id": 5, "plan_code": "off_year", "device_id": id}),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{rec}");
        assert!(rec["key"].as_str().unwrap().starts_with("MJFG2-"));
        assert_eq!(rec["device_id"], id);
        // onlayn tarifga ID berilsa ham oflayn kalit chiqmaydi
        let (s, _) = call(
            &app,
            "POST",
            "/admin/v1/keys/issue",
            Some(TOKEN),
            serde_json::json!({"user_id": 5, "plan_code": "pro_year", "device_id": id}),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn rate_limit_kicks_in() {
        let (app, _) = app(3);
        for _ in 0..3 {
            assert_ne!(
                call(&app, "GET", "/api/v1/trust", None, serde_json::json!({}))
                    .await
                    .0,
                StatusCode::TOO_MANY_REQUESTS
            );
        }
        let (s, v) = call(&app, "GET", "/api/v1/trust", None, serde_json::json!({})).await;
        assert_eq!(s, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(v["code"], "rate_limited");
        // health cheklanmaydi
        assert_eq!(
            call(&app, "GET", "/api/v1/health", None, serde_json::json!({}))
                .await
                .0,
            StatusCode::OK
        );
    }

    // ── buyurtmalar va sozlamalar (admin panel) ──

    #[tokio::test]
    async fn orders_and_settings_require_admin_token() {
        let (app, _) = app(100);
        for (m, u) in [
            ("GET", "/admin/v1/orders"),
            ("POST", "/admin/v1/orders/1/approve"),
            ("POST", "/admin/v1/orders/1/reject"),
            ("GET", "/admin/v1/settings"),
            ("PUT", "/admin/v1/settings"),
        ] {
            let (s, _) = call(&app, m, u, None, serde_json::json!({})).await;
            assert_eq!(s, StatusCode::UNAUTHORIZED, "{m} {u}");
        }
    }

    #[tokio::test]
    async fn panel_cannot_approve_without_receipt_but_can_after() {
        let (app, f) = app(100);
        let id = f.svc.db.create_order(7, "pro_month").unwrap();
        let (s, v) = call(
            &app,
            "POST",
            &format!("/admin/v1/orders/{id}/approve"),
            Some(TOKEN),
            serde_json::json!({}),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        assert!(v["message"].as_str().unwrap().contains("chek"));
        assert!(f.svc.keys(Some(7)).unwrap().is_empty());

        f.svc.db.set_order_receipt(id, now_secs()).unwrap();
        let (s, v) = call(
            &app,
            "POST",
            &format!("/admin/v1/orders/{id}/approve"),
            Some(TOKEN),
            serde_json::json!({}),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{v}");
        assert_eq!(v["status"], "approved");
        assert!(v["key_id"].is_string());
        assert_eq!(f.svc.keys(Some(7)).unwrap().len(), 1);

        // ikkinchi marta: 400, kalit takrorlanmaydi
        let (s, _) = call(
            &app,
            "POST",
            &format!("/admin/v1/orders/{id}/approve"),
            Some(TOKEN),
            serde_json::json!({}),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        assert_eq!(f.svc.keys(Some(7)).unwrap().len(), 1);
    }

    #[tokio::test]
    async fn panel_can_list_and_reject_orders() {
        let (app, f) = app(100);
        let a = f.svc.db.create_order(7, "pro_month").unwrap();
        f.svc.db.set_order_receipt(a, now_secs()).unwrap();
        let b = f.svc.db.create_order(8, "pro_year").unwrap();
        let (s, v) = call(
            &app,
            "GET",
            "/admin/v1/orders",
            Some(TOKEN),
            serde_json::json!({}),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let list = v.as_array().unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0]["id"], b);
        assert!(list[0]["receipt_at"].is_null());
        assert!(list[1]["receipt_at"].is_number());
        assert_eq!(list[1]["plan_code"], "pro_month");

        let (s, v) = call(
            &app,
            "POST",
            &format!("/admin/v1/orders/{b}/reject"),
            Some(TOKEN),
            serde_json::json!({}),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(v["status"], "rejected");
        let (s, _) = call(
            &app,
            "POST",
            "/admin/v1/orders/999/reject",
            Some(TOKEN),
            serde_json::json!({}),
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn settings_roundtrip_and_validation() {
        let (app, f) = app(100);
        let (s, v) = call(
            &app,
            "GET",
            "/admin/v1/settings",
            Some(TOKEN),
            serde_json::json!({}),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(v["payment_info"], "ENV: karta");
        assert_eq!(v["env_admin_ids"], serde_json::json!([1000]));
        assert_eq!(v["admin_ids"], serde_json::json!([]));

        let (s, v) = call(
            &app,
            "PUT",
            "/admin/v1/settings",
            Some(TOKEN),
            serde_json::json!({"payment_info": "Karta: 8600\nEga: Ali", "admin_ids": [2000, 2000, 1000]}),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{v}");
        assert_eq!(v["payment_info"], "Karta: 8600\nEga: Ali");
        assert_eq!(v["admin_ids"], serde_json::json!([2000]));
        // bot ham shu qiymatlarni ko'radi (bir xil baza)
        let bot_view = Settings::new(f.svc.db.clone(), vec![1000], "x".into());
        assert!(bot_view.is_admin(2000));
        assert_eq!(bot_view.payment_info(), "Karta: 8600\nEga: Ali");

        // noto'g'ri qiymat: hech narsa o'zgarmaydi
        let (s, _) = call(
            &app,
            "PUT",
            "/admin/v1/settings",
            Some(TOKEN),
            serde_json::json!({"payment_info": "YANGI", "admin_ids": [-1]}),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        assert_eq!(bot_view.payment_info(), "Karta: 8600\nEga: Ali");
        let long = "x".repeat(2000);
        let (s, _) = call(
            &app,
            "PUT",
            "/admin/v1/settings",
            Some(TOKEN),
            serde_json::json!({"payment_info": long, "admin_ids": []}),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn settings_cards_roundtrip_and_atomic_failure() {
        let (app, f) = app(100);
        let put = |body: serde_json::Value| {
            let app = app.clone();
            async move { call(&app, "PUT", "/admin/v1/settings", Some(TOKEN), body).await }
        };
        let (s, v) = put(serde_json::json!({
            "payment_info": "Izoh", "admin_ids": [],
            "cards": [
                {"id": 0, "label": "Uzcard", "number": "8600 1252 9630 7418", "holder": "Ali V.", "active": true},
                {"label": "Humo", "number": "9860345296307415", "holder": "Ali V.", "active": false}
            ]
        }))
        .await;
        assert_eq!(s, StatusCode::OK, "{v}");
        assert_eq!(v["cards"][0]["id"], 1);
        assert_eq!(v["cards"][0]["number"], "8600125296307418");
        assert_eq!(v["cards"][1]["id"], 2);
        assert_eq!(v["cards"][1]["active"], false);
        let t = f.svc.db.kv_get("cards").unwrap().unwrap();
        assert!(t.contains("8600125296307418"));
        // audit jurnaliga karta raqami yozilmaydi
        let audit = f.svc.db.audit_text();
        assert!(
            audit.contains("settings_changed") && !audit.contains("8600125296"),
            "{audit}"
        );

        // xato karta: izoh va adminlar ham o'zgarmaydi
        let (s, _) = put(serde_json::json!({
            "payment_info": "YANGI IZOH", "admin_ids": [5],
            "cards": [{"number": "8600125296307419", "holder": "X"}]
        }))
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        let (_, v) = call(
            &app,
            "GET",
            "/admin/v1/settings",
            Some(TOKEN),
            serde_json::json!({}),
        )
        .await;
        assert_eq!(v["payment_info"], "Izoh");
        assert_eq!(v["admin_ids"], serde_json::json!([]));
        assert_eq!(v["cards"].as_array().unwrap().len(), 2);

        // cards maydoni yuborilmasa: ro'yxat bo'shatiladi (to'liq almashtirish)
        let (s, v) = put(serde_json::json!({"payment_info": "Izoh", "admin_ids": []})).await;
        assert_eq!(s, StatusCode::OK);
        assert!(v["cards"].as_array().unwrap().is_empty());
    }

    #[tokio::test]
    async fn settings_contacts_roundtrip_and_atomic_failure() {
        let (app, _f) = app(100);
        let put = |body: serde_json::Value| {
            let app = app.clone();
            async move { call(&app, "PUT", "/admin/v1/settings", Some(TOKEN), body).await }
        };
        let (s, v) = put(serde_json::json!({
            "payment_info": "Izoh", "admin_ids": [],
            "contacts": [
                {"label": "Admin", "value": "@madaminjon"},
                {"value": "90 123 45 67", "active": false}
            ]
        }))
        .await;
        assert_eq!(s, StatusCode::OK, "{v}");
        assert_eq!(v["contacts"][0]["value"], "https://t.me/madaminjon");
        assert_eq!(v["contacts"][0]["kind"], "telegram");
        assert_eq!(v["contacts"][0]["id"], 1);
        assert_eq!(v["contacts"][1]["value"], "+998901234567");
        assert_eq!(v["contacts"][1]["active"], false);

        let (s, _) = put(serde_json::json!({
            "payment_info": "BOSHQA", "admin_ids": [9],
            "contacts": [{"value": "http://evil.example/x"}]
        }))
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        let (_, v) = call(
            &app,
            "GET",
            "/admin/v1/settings",
            Some(TOKEN),
            serde_json::json!({}),
        )
        .await;
        assert_eq!(v["payment_info"], "Izoh");
        assert_eq!(v["admin_ids"], serde_json::json!([]));
        assert_eq!(v["contacts"].as_array().unwrap().len(), 2);
    }
}
