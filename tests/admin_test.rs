use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use http_body_util::BodyExt;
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

fn setup(google: Option<&MockServer>) -> (axum::Router, AppState, tempfile::TempDir) {
    let d = tempfile::tempdir().unwrap();
    let mut env: HashMap<String, String> = HashMap::new();
    env.insert("DATA_DIR".into(), d.path().display().to_string());
    env.insert("SESSION_SECRET".into(), SECRET.into());
    env.insert("PUBLIC_URL".into(), "https://panel.club.cl".into());
    env.insert("GOOGLE_CLIENT_ID".into(), "cid".into());
    env.insert("GOOGLE_CLIENT_SECRET".into(), "cs".into());
    if let Some(g) = google {
        env.insert("GOOGLE_TOKEN_URL".into(), format!("{}/token", g.uri()));
        env.insert("GOOGLE_USERINFO_URL".into(), format!("{}/userinfo", g.uri()));
        env.insert("GOOGLE_CALENDAR_URL".into(), format!("{}/calendar", g.uri()));
    }
    let cfg = Config::from_map(&env);
    let store = Store::open(&cfg.data_dir).unwrap();
    store.upsert_groups(&[GroupRow { name: "Trainee".into(), resource: "contactGroups/2".into(), enabled: false }]).unwrap();
    store.replace_members(&[("ana@x.cl".into(), "Trainee".into())]).unwrap();
    let st = AppState::new(cfg, store);
    (app(st.clone()), st, d)
}

fn cookie(email: &str) -> String {
    format!("panel_session={}", Session::sign(email, SECRET, i64::MAX / 2))
}

fn req(m: Method, uri: &str, who: Option<&str>, body: Option<Value>) -> Request<Body> {
    let mut r = Request::builder().method(m).uri(uri);
    if let Some(w) = who {
        r = r.header(header::COOKIE, cookie(w));
    }
    match body {
        Some(b) => r.header(header::CONTENT_TYPE, "application/json").body(Body::from(b.to_string())).unwrap(),
        None => r.body(Body::empty()).unwrap(),
    }
}

async fn json_of(res: axum::response::Response) -> Value {
    serde_json::from_slice(&res.into_body().collect().await.unwrap().to_bytes()).unwrap_or(Value::Null)
}

#[tokio::test]
async fn no_session_redirects_to_login() {
    let (a, _s, _d) = setup(None);
    let res = a.clone().oneshot(req(Method::GET, "/admin", None, None)).await.unwrap();
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    assert_eq!(res.headers()[header::LOCATION], "/auth/login");
    let res = a.oneshot(req(Method::GET, "/admin/api/state", None, None)).await.unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn admin_page_served_to_authorized_only() {
    let (a, st, _d) = setup(None);
    st.store.set_group_enabled("Trainee", true).unwrap();
    let res = a.clone().oneshot(req(Method::GET, "/admin", Some("ana@x.cl"), None)).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(res.headers()[header::CONTENT_TYPE].to_str().unwrap().starts_with("text/html"));
    let res = a.oneshot(req(Method::GET, "/admin", Some("intruso@x.cl"), None)).await.unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn member_can_edit_widgets_not_groups() {
    let (a, st, _d) = setup(None);
    st.store.set_group_enabled("Trainee", true).unwrap();
    let body = json!({"widgets":[
        {"id":"members","visible":false,"order":0},{"id":"music","visible":true,"order":1},{"id":"hack","visible":true,"order":2}]});
    let res = a.clone().oneshot(req(Method::POST, "/admin/api/widgets", Some("ana@x.cl"), Some(body))).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    // se refleja en /api/panel (público) y el id desconocido se ignora
    let v = json_of(a.clone().oneshot(Request::get("/api/panel").body(Body::empty()).unwrap()).await.unwrap()).await;
    assert_eq!(v["widgets"][0]["id"], "members");
    assert_eq!(v["widgets"][0]["visible"], false);
    assert_eq!(v["widgets"].as_array().unwrap().len(), 5);
    for (m, uri, body) in [
        (Method::POST, "/admin/api/groups/Trainee", Some(json!({"enabled": false}))),
        (Method::POST, "/admin/api/calendars", Some(json!({"selected": []}))),
        (Method::POST, "/admin/connect", None),
        (Method::POST, "/admin/api/disconnect", None),
        (Method::POST, "/admin/api/refresh-members", None),
    ] {
        let res = a.clone().oneshot(req(m, uri, Some("ana@x.cl"), body)).await.unwrap();
        assert_eq!(res.status(), StatusCode::FORBIDDEN, "{uri}");
    }
    assert!(st.store.groups().unwrap()[0].enabled, "el miembro no pudo apagar el grupo");
}

#[tokio::test]
async fn admin_toggles_group_and_access_changes() {
    let (a, _st, _d) = setup(None);
    let res = a.clone().oneshot(req(Method::GET, "/admin/api/state", Some("ana@x.cl"), None)).await.unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    let res = a.clone().oneshot(req(Method::POST, "/admin/api/groups/Trainee", Some("exdev@utem.cl"), Some(json!({"enabled": true})))).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let res = a.clone().oneshot(req(Method::GET, "/admin/api/state", Some("ana@x.cl"), None)).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let res = a.oneshot(req(Method::POST, "/admin/api/groups/NoExiste", Some("exdev@utem.cl"), Some(json!({"enabled": true})))).await.unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn state_hides_admin_sections_from_members() {
    let (a, st, _d) = setup(None);
    st.store.set_group_enabled("Trainee", true).unwrap();
    let m = json_of(a.clone().oneshot(req(Method::GET, "/admin/api/state", Some("ana@x.cl"), None)).await.unwrap()).await;
    assert_eq!(m["role"], "member");
    assert!(m.get("groups").is_none() && m.get("google").is_none() && m.get("calendars").is_none(), "{m}");
    assert_eq!(m["widgets"].as_array().unwrap().len(), 5);
    let ad = json_of(a.oneshot(req(Method::GET, "/admin/api/state", Some("exdev@utem.cl"), None)).await.unwrap()).await;
    assert_eq!(ad["role"], "admin");
    assert_eq!(ad["groups"][0]["name"], "Trainee");
    assert_eq!(ad["google"]["status"], "disconnected");
}

async fn google_ok() -> MockServer {
    let g = MockServer::start().await;
    Mock::given(method("POST")).and(path("/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"access_token":"at","refresh_token":"r1","expires_in":3600}))).mount(&g).await;
    Mock::given(method("GET")).and(path("/userinfo"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"email":"exdev@utem.cl","email_verified":true}))).mount(&g).await;
    g
}

#[tokio::test]
async fn admin_connects_panel_end_to_end() {
    let g = google_ok().await;
    let (a, st, _d) = setup(Some(&g));
    let res = a.clone().oneshot(req(Method::POST, "/admin/connect", Some("exdev@utem.cl"), None)).await.unwrap();
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    let loc = res.headers()[header::LOCATION].to_str().unwrap().to_string();
    assert!(loc.contains("calendar.readonly") && loc.contains("access_type=offline"), "{loc}");
    assert!(!loc.contains("contacts"), "ya no se piden los contactos: {loc}");
    let state = loc.split("state=").nth(1).unwrap().split('&').next().unwrap().to_string();
    let sc = res.headers().get_all(header::SET_COOKIE).iter().map(|v| v.to_str().unwrap().to_string()).find(|c| c.starts_with("oauth_state=")).unwrap();
    let state_cookie = sc.split(';').next().unwrap().to_string();

    // sin sesión de admin, el callback "connect" se rechaza
    let cb = format!("/auth/callback?code=c&state={state}");
    let res = a.clone().oneshot(Request::get(&cb).header(header::COOKIE, &state_cookie).body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    assert!(st.store.kv_get("google_refresh_token").is_none());

    let both = format!("{state_cookie}; {}", cookie("exdev@utem.cl"));
    let res = a.clone().oneshot(Request::get(&cb).header(header::COOKIE, both).body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    assert_eq!(res.headers()[header::LOCATION], "/admin");
    assert_eq!(st.store.kv_get("google_refresh_token").as_deref(), Some("r1"));
    let ad = json_of(a.clone().oneshot(req(Method::GET, "/admin/api/state", Some("exdev@utem.cl"), None)).await.unwrap()).await;
    assert_eq!(ad["google"]["status"], "connected");

    let res = a.oneshot(req(Method::POST, "/admin/api/disconnect", Some("exdev@utem.cl"), None)).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(st.store.kv_get("google_refresh_token").is_none());
}

#[tokio::test]
async fn admin_state_survives_revoked_google() {
    let (a, st, _d) = setup(None);
    st.store.kv_set("google_refresh_token", "r").unwrap();
    st.store.kv_set("google_revoked", "1").unwrap();
    let res = a.oneshot(req(Method::GET, "/admin/api/state", Some("exdev@utem.cl"), None)).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let v = json_of(res).await;
    assert_eq!(v["google"]["status"], "revoked");
    assert_eq!(v["calendars"].as_array().unwrap().len(), 0);
}
