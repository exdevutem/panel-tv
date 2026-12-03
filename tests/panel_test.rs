use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use panel_tv::cache::Cache;
use panel_tv::config::Config;
use panel_tv::store::Store;
use panel_tv::{app, AppState};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Duration;
use tower::ServiceExt;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn state(pairs: &[(&str, String)]) -> (AppState, tempfile::TempDir) {
    let d = tempfile::tempdir().unwrap();
    let mut env: HashMap<String, String> = pairs.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
    env.insert("DATA_DIR".into(), d.path().display().to_string());
    let cfg = Config::from_map(&env);
    let store = Store::open(&cfg.data_dir).unwrap();
    (AppState::new(cfg, store), d)
}

async fn json_of(res: axum::response::Response) -> Value {
    serde_json::from_slice(&res.into_body().collect().await.unwrap().to_bytes()).unwrap()
}

#[tokio::test]
async fn panel_reports_off_without_tokens() {
    let (st, _d) = state(&[]);
    let res = app(st).oneshot(Request::get("/api/panel").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let v = json_of(res).await;
    for k in ["music", "room", "calendar", "notion"] {
        assert_eq!(v["sources"][k], "off", "{k}");
    }
    assert!(v["music"].is_null() && v["events"].is_null());
}

#[tokio::test]
async fn panel_json_has_widgets_key() {
    let (st, _d) = state(&[]);
    let v = json_of(app(st).oneshot(Request::get("/api/panel").body(Body::empty()).unwrap()).await.unwrap()).await;
    let ids: Vec<_> = v["widgets"].as_array().unwrap().iter().map(|w| w["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["music", "room", "events", "birthdays", "members"]);
    assert!(v["ts"].is_string());
}

#[tokio::test]
async fn panel_reads_music_from_home_assistant() {
    let ha = MockServer::start().await;
    Mock::given(method("GET")).and(path("/api/states/media_player.sala"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"state":"playing","attributes":{"media_title":"Hola","media_artist":"Yo"}})))
        .mount(&ha).await;
    let (st, _d) = state(&[("HA_URL", ha.uri()), ("HA_TOKEN", "t".into()), ("HA_MEDIA_PLAYER", "media_player.sala".into())]);
    let v = json_of(app(st).oneshot(Request::get("/api/panel").body(Body::empty()).unwrap()).await.unwrap()).await;
    assert_eq!(v["sources"]["music"], "ok");
    assert_eq!(v["music"]["title"], "Hola");
}

fn post_room(key: Option<&str>, body: &str) -> Request<Body> {
    let mut r = Request::post("/api/room").header("content-type", "application/json");
    if let Some(k) = key {
        r = r.header("x-panel-key", k);
    }
    r.body(Body::from(body.to_string())).unwrap()
}

#[tokio::test]
async fn room_post_requires_key_when_set() {
    let (st, _d) = state(&[("PANEL_KEY", "k".into())]);
    let a = app(st);
    assert_eq!(a.clone().oneshot(post_room(None, r#"{"count":3}"#)).await.unwrap().status(), StatusCode::UNAUTHORIZED);
    assert_eq!(a.clone().oneshot(post_room(Some("k"), r#"{"count":1000}"#)).await.unwrap().status(), StatusCode::BAD_REQUEST);
    assert_eq!(a.clone().oneshot(post_room(Some("k"), r#"{"nope":1}"#)).await.unwrap().status(), StatusCode::BAD_REQUEST);
    assert_eq!(a.clone().oneshot(post_room(Some("k"), r#"{"count":3}"#)).await.unwrap().status(), StatusCode::OK);
    let v = json_of(a.oneshot(Request::get("/api/panel").body(Body::empty()).unwrap()).await.unwrap()).await;
    assert_eq!(v["sources"]["room"], "ok");
    assert_eq!(v["room"]["count"], 3);
}

#[tokio::test]
async fn cache_serves_last_good_on_error() {
    let c = Cache::default();
    let ok: anyhow::Result<i32> = c.get_or_refresh("k", Duration::ZERO, async { Ok(7) }).await;
    assert_eq!(ok.unwrap(), 7);
    let again = c.get_or_refresh("k", Duration::ZERO, async { Err::<i32, _>(anyhow::anyhow!("boom")) }).await;
    assert_eq!(again.unwrap(), 7);
    let none = c.get_or_refresh::<i32>("otra", Duration::ZERO, async { Err(anyhow::anyhow!("boom")) }).await;
    assert!(none.is_err());
}
