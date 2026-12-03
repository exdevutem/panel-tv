use crate::config::{Config, ADMIN_EMAIL};
use crate::session::{sign_payload, verify_payload, Session};
use crate::store::Store;
use crate::AppState;
use anyhow::{anyhow, Result};
use axum::{
    extract::{FromRequestParts, Query, Request, State},
    http::{header, request::Parts, HeaderMap, Method, StatusCode},
    middleware::Next,
    response::{AppendHeaders, IntoResponse, Redirect, Response},
    routing::get,
    Json, Router,
};
use rand::RngCore;
use serde::Deserialize;
use serde_json::json;

pub const SESSION_COOKIE: &str = "panel_session";
pub const STATE_COOKIE: &str = "oauth_state";
const SESSION_TTL: i64 = 12 * 3600;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Admin,
    Member,
}

impl Role {
    pub fn as_str(&self) -> &'static str {
        match self {
            Role::Admin => "admin",
            Role::Member => "member",
        }
    }
}

pub fn role_for(store: &Store, email: &str) -> Option<Role> {
    if email.eq_ignore_ascii_case(ADMIN_EMAIL) {
        Some(Role::Admin)
    } else if store.is_member_enabled(email) {
        Some(Role::Member)
    } else {
        None
    }
}

pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

pub fn random_token() -> String {
    let mut b = [0u8; 24];
    rand::thread_rng().fill_bytes(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|kv| kv.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.to_string())
}

pub fn set_cookie(cfg: &Config, name: &str, value: &str, max_age: i64) -> String {
    let secure = if cfg.public_url.starts_with("https://") { "; Secure" } else { "" };
    format!("{name}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{secure}")
}

// ----------------------------- Google OAuth -----------------------------
#[derive(Debug, Deserialize)]
pub struct TokenResponse {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub expires_in: Option<u64>,
}

#[derive(Debug, Deserialize)]
pub struct UserInfo {
    pub email: String,
    #[serde(default)]
    pub email_verified: bool,
}

pub fn redirect_uri(cfg: &Config) -> String {
    format!("{}/auth/callback", cfg.public_url)
}

pub fn authorize_url(cfg: &Config, scope: &str, state: &str, extra: &[(&str, &str)]) -> String {
    let mut q = vec![
        ("client_id", cfg.google_client_id.as_str()),
        ("redirect_uri", &redirect_uri(cfg)),
        ("response_type", "code"),
        ("scope", scope),
        ("state", state),
    ]
    .into_iter()
    .map(|(k, v)| format!("{k}={}", urlencoding::encode(v)))
    .collect::<Vec<_>>();
    q.extend(extra.iter().map(|(k, v)| format!("{k}={}", urlencoding::encode(v))));
    format!("{}?{}", cfg.google_auth_url, q.join("&"))
}

pub async fn exchange_code(cfg: &Config, http: &reqwest::Client, code: &str) -> Result<TokenResponse> {
    let r = http
        .post(&cfg.google_token_url)
        .form(&[
            ("code", code),
            ("client_id", cfg.google_client_id.as_str()),
            ("client_secret", cfg.google_client_secret.as_str()),
            ("redirect_uri", redirect_uri(cfg).as_str()),
            ("grant_type", "authorization_code"),
        ])
        .send()
        .await?;
    if !r.status().is_success() {
        return Err(anyhow!("Google rechazó el código ({})", r.status()));
    }
    Ok(r.json().await?)
}

pub async fn userinfo(cfg: &Config, http: &reqwest::Client, access_token: &str) -> Result<UserInfo> {
    Ok(http.get(&cfg.google_userinfo_url).bearer_auth(access_token).send().await?.error_for_status()?.json().await?)
}

// ----------------------------- extractores -----------------------------
pub struct Authed {
    pub email: String,
    pub role: Role,
}
pub struct RequireMember(pub Authed);
pub struct RequireAdmin(pub Authed);

pub enum AuthError {
    NoSession { api: bool },
    Forbidden,
}

impl IntoResponse for AuthError {
    fn into_response(self) -> Response {
        match self {
            AuthError::NoSession { api: true } => (StatusCode::UNAUTHORIZED, Json(json!({"error": "sin sesión"}))).into_response(),
            AuthError::NoSession { api: false } => Redirect::to("/auth/login").into_response(),
            AuthError::Forbidden => (StatusCode::FORBIDDEN, Json(json!({"error": "tu cuenta no tiene acceso"}))).into_response(),
        }
    }
}

#[async_trait::async_trait]
impl FromRequestParts<AppState> for RequireMember {
    type Rejection = AuthError;
    async fn from_request_parts(parts: &mut Parts, st: &AppState) -> Result<Self, AuthError> {
        let api = parts.uri.path().starts_with("/admin/api") || parts.uri.path() == "/auth/me";
        let sess = cookie_value(&parts.headers, SESSION_COOKIE)
            .and_then(|t| Session::verify(&t, &st.secret, now()))
            .ok_or(AuthError::NoSession { api })?;
        let role = role_for(&st.store, &sess.email).ok_or(AuthError::Forbidden)?;
        Ok(RequireMember(Authed { email: sess.email.to_lowercase(), role }))
    }
}

#[async_trait::async_trait]
impl FromRequestParts<AppState> for RequireAdmin {
    type Rejection = AuthError;
    async fn from_request_parts(parts: &mut Parts, st: &AppState) -> Result<Self, AuthError> {
        let RequireMember(a) = RequireMember::from_request_parts(parts, st).await?;
        if a.role == Role::Admin { Ok(RequireAdmin(a)) } else { Err(AuthError::Forbidden) }
    }
}

// ----------------------------- rutas -----------------------------
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/auth/login", get(login))
        .route("/auth/callback", get(callback))
        .route("/auth/logout", get(logout))
        .route("/auth/me", get(me))
}

async fn login(State(st): State<AppState>) -> Response {
    let state = format!("login:{}", random_token());
    let url = authorize_url(&st.cfg, "openid email", &state, &[("prompt", "select_account")]);
    let cookie = set_cookie(&st.cfg, STATE_COOKIE, &sign_payload(&state, &st.secret), 600);
    (AppendHeaders([(header::SET_COOKIE, cookie)]), Redirect::to(&url)).into_response()
}

#[derive(Deserialize)]
pub struct CallbackParams {
    pub code: Option<String>,
    pub state: Option<String>,
    pub error: Option<String>,
}

/// Comprueba el `state` contra la cookie firmada y devuelve su modo ("login" o "connect").
pub fn check_state(st: &AppState, headers: &HeaderMap, p: &CallbackParams) -> Option<String> {
    let want = verify_payload(&cookie_value(headers, STATE_COOKIE)?, &st.secret)?;
    (p.state.as_deref() == Some(want.as_str())).then(|| want.split(':').next().unwrap_or("").to_string())
}

pub fn page(code: StatusCode, msg: &str) -> Response {
    (code, [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
     format!("<!doctype html><meta charset=utf-8><title>Panel ExDev</title><body style=\"font-family:system-ui;background:#1E1E1E;color:#EEE;padding:48px\"><h2>{msg}</h2><p><a style=\"color:#0097A9\" href=\"/auth/login\">Iniciar sesión con otra cuenta</a></p>"))
        .into_response()
}

async fn callback(State(st): State<AppState>, headers: HeaderMap, Query(p): Query<CallbackParams>) -> Response {
    let clear_state = set_cookie(&st.cfg, STATE_COOKIE, "", 0);
    let mode = match check_state(&st, &headers, &p) {
        Some(m) => m,
        None => return page(StatusCode::BAD_REQUEST, "La solicitud de inicio de sesión no es válida o expiró."),
    };
    let Some(code) = p.code.as_deref().filter(|_| p.error.is_none()) else {
        return page(StatusCode::BAD_REQUEST, "Google no entregó un código de acceso.");
    };
    if mode == "connect" {
        // Conectar el panel: solo con sesión de administrador vigente y cuenta exdev@utem.cl
        let is_admin = cookie_value(&headers, SESSION_COOKIE)
            .and_then(|t| Session::verify(&t, &st.secret, now()))
            .is_some_and(|s| role_for(&st.store, &s.email) == Some(Role::Admin));
        if !is_admin {
            return page(StatusCode::FORBIDDEN, "Solo el administrador puede conectar el panel.");
        }
        return match st.google.finish_connect(code).await {
            Ok(_) => {
                st.cache.clear("events");
                let g = st.google.clone();
                tokio::spawn(async move {
                    if let Err(e) = g.sync_contacts().await {
                        tracing::warn!("sincronización inicial de contactos falló: {e}");
                    }
                });
                (AppendHeaders([(header::SET_COOKIE, clear_state)]), Redirect::to("/admin")).into_response()
            }
            Err(e) => page(StatusCode::FORBIDDEN, &format!("No se pudo conectar el panel: {e}")),
        };
    }
    let tok = match exchange_code(&st.cfg, &st.http, code).await {
        Ok(t) => t,
        Err(_) => return page(StatusCode::BAD_GATEWAY, "No se pudo completar el inicio de sesión con Google."),
    };
    let info = match userinfo(&st.cfg, &st.http, &tok.access_token).await {
        Ok(i) => i,
        Err(_) => return page(StatusCode::BAD_GATEWAY, "No se pudo leer tu cuenta de Google."),
    };
    if !info.email_verified {
        return page(StatusCode::FORBIDDEN, "Tu correo de Google no está verificado.");
    }
    if role_for(&st.store, &info.email).is_none() {
        return page(StatusCode::FORBIDDEN, "Tu cuenta no tiene acceso al panel de administración.");
    }
    let sess = set_cookie(&st.cfg, SESSION_COOKIE, &Session::sign(&info.email.to_lowercase(), &st.secret, now() + SESSION_TTL), SESSION_TTL);
    (AppendHeaders([(header::SET_COOKIE, sess), (header::SET_COOKIE, clear_state)]), Redirect::to("/admin")).into_response()
}

async fn logout(State(st): State<AppState>) -> Response {
    (AppendHeaders([(header::SET_COOKIE, set_cookie(&st.cfg, SESSION_COOKIE, "", 0))]), Redirect::to("/")).into_response()
}

async fn me(RequireMember(a): RequireMember) -> Json<serde_json::Value> {
    Json(json!({"email": a.email, "role": a.role.as_str()}))
}

// ----------------------------- CSRF -----------------------------
/// Rechaza escrituras a /admin y /auth cuyo `Origin` no sea el propio sitio.
pub async fn check_origin(State(st): State<AppState>, req: Request, next: Next) -> Response {
    let path = req.uri().path();
    let guarded = path.starts_with("/admin") || path.starts_with("/auth");
    if guarded && !matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS) {
        if let Some(origin) = req.headers().get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
            let host_ok = req
                .headers()
                .get(header::HOST)
                .and_then(|h| h.to_str().ok())
                .is_some_and(|h| origin.strip_prefix("https://").or_else(|| origin.strip_prefix("http://")) == Some(h));
            if origin != st.cfg.public_url && !host_ok {
                return (StatusCode::FORBIDDEN, Json(json!({"error": "origen no permitido"}))).into_response();
            }
        }
    }
    next.run(req).await
}
