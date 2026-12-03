use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use http_body_util::BodyExt;
use panel_tv::auth::{role_for, Role};
use panel_tv::config::Config;
use panel_tv::session::Session;
use panel_tv::store::{GroupRow, Store};
use panel_tv::{app, AppState};
use serde_json::{json, Value};
use std::collections::HashMap;
use tower::ServiceExt;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const SECRET: &str = "test-secret";

fn state(google: Option<&MockServer>) -> (AppState, tempfile::TempDir) {
    let d = tempfile::tempdir().unwrap();
    let mut env: HashMap<String, String> = HashMap::new();
    env.insert("DATA_DIR".into(), d.path().display().to_string());
    env.insert("SESSION_SECRET".into(), SECRET.into());
    env.insert("PUBLIC_URL".into(), "https://panel.club.cl".into());
    env.insert("GOOGLE_CLIENT_ID".into(), "cid".into());
    env.insert("GOOGLE_CLIENT_SECRET".into(), "csecret".into());
    if let Some(g) = google {
        env.insert("GOOGLE_TOKEN_URL".into(), format!("{}/token", g.uri()));
        env.insert("GOOGLE_USERINFO_URL".into(), format!("{}/userinfo", g.uri()));
    }
    let cfg = Config::from_map(&env);
    let store = Store::open(&cfg.data_dir).unwrap();
    (AppState::new(cfg, store), d)
}

async fn mock_google(email: &str, verified: bool) -> MockServer {
    let g = MockServer::start().await;
    Mock::given(method("POST")).and(path("/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"access_token":"at"}))).mount(&g).await;
    Mock::given(method("GET")).and(path("/userinfo"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"email":email,"email_verified":verified}))).mount(&g).await;
    g
}

fn set_cookies(res: &axum::response::Response) -> Vec<String> {
    res.headers().get_all(header::SET_COOKIE).iter().map(|v| v.to_str().unwrap().to_string()).collect()
}

/// Inicia /auth/login y devuelve (valor de state, cookie oauth_state).
async fn begin_login(a: &axum::Router) -> (String, String) {
    let res = a.clone().oneshot(Request::get("/auth/login").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    let loc = res.headers()[header::LOCATION].to_str().unwrap().to_string();
    assert!(loc.contains("client_id=cid") && loc.contains("scope=openid%20email"), "{loc}");
    let state = loc.split("state=").nth(1).unwrap().split('&').next().unwrap().to_string();
    let cookie = set_cookies(&res).into_iter().find(|c| c.starts_with("oauth_state=")).unwrap();
    (state, cookie.split(';').next().unwrap().to_string())
}

async fn callback(a: &axum::Router, state: &str, cookie: &str) -> axum::response::Response {
    a.clone()
        .oneshot(Request::get(format!("/auth/callback?code=c&state={state}")).header(header::COOKIE, cookie).body(Body::empty()).unwrap())
        .await
        .unwrap()
}

/// Cambia el último carácter (la firma).
fn tamper(t: &str) -> String {
    let (head, last) = t.split_at(t.len() - 1);
    format!("{head}{}", if last == "A" { "B" } else { "A" })
}

#[test]
fn tampered_cookie_is_rejected() {
    let t = Session::sign("a@x.cl", SECRET, 2_000);
    assert!(Session::verify(&t, SECRET, 1_000).is_some());
    assert!(Session::verify(&tamper(&t), SECRET, 1_000).is_none());
    assert!(Session::verify(&t, "otro-secreto", 1_000).is_none());
    assert!(Session::verify("basura", SECRET, 1_000).is_none());
}

#[test]
fn expired_cookie_is_rejected() {
    let t = Session::sign("a@x.cl", SECRET, 1_000);
    assert!(Session::verify(&t, SECRET, 1_001).is_none());
}

fn groups(s: &Store, enabled: bool) {
    s.upsert_groups(&[GroupRow { name: "Trainee".into(), resource: "contactGroups/1".into(), enabled: false }]).unwrap();
    s.set_group_enabled("Trainee", enabled).unwrap();
    s.replace_members(&[("ana@x.cl".into(), "Trainee".into())]).unwrap();
}

#[test]
fn admin_is_fixed_even_with_all_groups_off() {
    let (st, _d) = state(None);
    groups(&st.store, false);
    assert_eq!(role_for(&st.store, "exdev@utem.cl"), Some(Role::Admin));
    assert_eq!(role_for(&st.store, "EXDEV@utem.cl"), Some(Role::Admin));
}

#[test]
fn member_in_disabled_group_is_denied() {
    let (st, _d) = state(None);
    groups(&st.store, false);
    assert_eq!(role_for(&st.store, "ana@x.cl"), None);
    st.store.set_group_enabled("Trainee", true).unwrap();
    assert_eq!(role_for(&st.store, "ana@x.cl"), Some(Role::Member));
}

#[test]
fn email_case_insensitive_role() {
    let (st, _d) = state(None);
    groups(&st.store, true);
    assert_eq!(role_for(&st.store, "Ana@X.CL"), Some(Role::Member));
}

#[tokio::test]
async fn login_callback_sets_session_for_admin() {
    let g = mock_google("exdev@utem.cl", true).await;
    let (st, _d) = state(Some(&g));
    let a = app(st);
    let (state, cookie) = begin_login(&a).await;
    let res = callback(&a, &state, &cookie).await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    assert_eq!(res.headers()[header::LOCATION], "/admin");
    let sess = set_cookies(&res).into_iter().find(|c| c.starts_with("panel_session=")).unwrap();
    assert!(sess.contains("HttpOnly") && sess.contains("SameSite=Lax") && sess.contains("Secure"), "{sess}");
    // y /auth/me lo reconoce
    let c = sess.split(';').next().unwrap();
    let me = a.oneshot(Request::get("/auth/me").header(header::COOKIE, c).body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(me.status(), StatusCode::OK);
    let v: Value = serde_json::from_slice(&me.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!((v["email"].as_str(), v["role"].as_str()), (Some("exdev@utem.cl"), Some("admin")));
}

#[tokio::test]
async fn callback_rejects_state_mismatch() {
    let g = mock_google("exdev@utem.cl", true).await;
    let (st, _d) = state(Some(&g));
    let a = app(st);
    let (_s, cookie) = begin_login(&a).await;
    let res = callback(&a, "otro", &cookie).await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    assert!(set_cookies(&res).iter().all(|c| !c.starts_with("panel_session=")));
}

#[tokio::test]
async fn callback_rejects_unverified_email() {
    let g = mock_google("exdev@utem.cl", false).await;
    let (st, _d) = state(Some(&g));
    let a = app(st);
    let (state, cookie) = begin_login(&a).await;
    let res = callback(&a, &state, &cookie).await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    assert!(set_cookies(&res).iter().all(|c| !c.starts_with("panel_session=")));
}

#[tokio::test]
async fn callback_denies_account_without_access() {
    let g = mock_google("intruso@gmail.com", true).await;
    let (st, _d) = state(Some(&g));
    let a = app(st);
    let (state, cookie) = begin_login(&a).await;
    let res = callback(&a, &state, &cookie).await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn me_requires_valid_session_and_current_role() {
    let (st, _d) = state(None);
    groups(&st.store, true);
    let store = st.store.clone();
    let a = app(st);
    let get = |c: Option<String>| {
        let mut r = Request::get("/auth/me");
        if let Some(c) = c {
            r = r.header(header::COOKIE, format!("panel_session={c}"));
        }
        a.clone().oneshot(r.body(Body::empty()).unwrap())
    };
    assert_eq!(get(None).await.unwrap().status(), StatusCode::UNAUTHORIZED);
    let far = i64::MAX / 2;
    let tok = Session::sign("ana@x.cl", SECRET, far);
    assert_eq!(get(Some(tok.clone())).await.unwrap().status(), StatusCode::OK);
    assert_eq!(get(Some(tamper(&tok))).await.unwrap().status(), StatusCode::UNAUTHORIZED);
    store.set_group_enabled("Trainee", false).unwrap();
    assert_eq!(get(Some(tok)).await.unwrap().status(), StatusCode::FORBIDDEN, "el rol se evalúa en cada petición");
}

#[tokio::test]
async fn post_with_foreign_origin_is_403() {
    let (st, _d) = state(None);
    let a = app(st);
    let post = |origin: Option<&str>| {
        let mut r = Request::post("/admin/api/anything");
        if let Some(o) = origin {
            r = r.header(header::ORIGIN, o);
        }
        a.clone().oneshot(r.body(Body::empty()).unwrap())
    };
    assert_eq!(post(Some("https://evil.example")).await.unwrap().status(), StatusCode::FORBIDDEN);
    assert_ne!(post(Some("https://panel.club.cl")).await.unwrap().status(), StatusCode::FORBIDDEN);
    assert_ne!(post(None).await.unwrap().status(), StatusCode::FORBIDDEN);
}
