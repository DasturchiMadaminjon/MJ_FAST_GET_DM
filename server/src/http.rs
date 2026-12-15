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
    LeaseResponse, PlansPayload, RevokeRequest, ValidateRequest,
};
use serde::Deserialize;

use crate::service::{LicenseService, ServiceError};

/// HTTP qatlami holati.
#[derive(Clone)]
pub struct AppState {
    pub svc: Arc<LicenseService>,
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
    Ok(Json(st.svc.issue(
        r.user_id,
        &r.plan_code,
        r.days,
        &r.note,
        "admin_api",
    )?))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::tests::{admin_key, fixture};
    use axum::body::Body;
    use http_body_util::BodyExt;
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
        let st = AppState {
            svc,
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
}
