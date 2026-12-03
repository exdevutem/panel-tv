use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use panel_tv::cache::Cache;
use panel_tv::config::Config;
use panel_tv::store::Store;
use panel_tv::{app, AppState};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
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

#[tokio::test]
async fn stale_value_expires_after_max_stale() {
    let c = Cache::default();
    c.fetch("k", Duration::ZERO, Duration::from_secs(60), async { Ok(7) }).await.unwrap();
    let (v, stale) = c.fetch("k", Duration::ZERO, Duration::from_secs(60), async { Err::<i32, _>(anyhow::anyhow!("boom")) }).await.unwrap();
    assert_eq!((v, stale), (7, true));
    tokio::time::sleep(Duration::from_millis(20)).await;
    c.expire("k");
    let old = c.fetch("k", Duration::ZERO, Duration::from_millis(5), async { Err::<i32, _>(anyhow::anyhow!("boom")) }).await;
    assert!(old.is_err(), "un valor más viejo que max_stale no se entrega");
}

#[tokio::test]
async fn failing_source_is_not_retried_during_backoff() {
    let c = Cache::default();
    let calls = Arc::new(AtomicUsize::new(0));
    c.fetch("k", Duration::ZERO, Duration::from_secs(60), async { Ok(1) }).await.unwrap();
    for _ in 0..5 {
        let n = calls.clone();
        let (v, stale) = c.fetch("k", Duration::ZERO, Duration::from_secs(60), async move {
            n.fetch_add(1, Ordering::SeqCst);
            Err::<i32, _>(anyhow::anyhow!("boom"))
        }).await.unwrap();
        assert_eq!((v, stale), (1, true));
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1, "tras un fallo se espera antes de reintentar");
}

struct Flaky(AtomicUsize);

#[async_trait::async_trait]
impl panel_tv::panel::CalendarSource for Flaky {
    async fn events(&self) -> panel_tv::model::Source<Vec<panel_tv::model::Event>> {
        if self.0.fetch_add(1, Ordering::SeqCst) == 0 {
            panel_tv::model::Source::Ok(vec![panel_tv::model::Event {
                title: Some("Taller".into()), start: "2030-01-01".into(), end: "2030-01-01".into(), all_day: true, location: None }])
        } else {
            panel_tv::model::Source::Error("boom".into())
        }
    }
}

#[tokio::test]
async fn stale_events_are_flagged_not_reported_ok() {
    let (mut st, _d) = state(&[]);
    st.calendar = Arc::new(Flaky(AtomicUsize::new(0)));
    let cache = st.cache.clone();
    let a = app(st);
    let get = || a.clone().oneshot(Request::get("/api/panel").body(Body::empty()).unwrap());
    let v = json_of(get().await.unwrap()).await;
    assert_eq!((v["sources"]["calendar"].as_str(), v["events"].as_array().map(|e| e.len())), (Some("ok"), Some(1)));
    cache.expire("events");
    let v = json_of(get().await.unwrap()).await;
    assert_eq!(v["sources"]["calendar"], "error", "datos viejos se marcan");
    assert_eq!(v["events"].as_array().unwrap().len(), 1, "pero se siguen mostrando");
}

#[tokio::test]
async fn slow_sources_are_queried_in_parallel() {
    let srv = MockServer::start().await;
    let slow = || ResponseTemplate::new(200).set_delay(Duration::from_millis(400));
    Mock::given(method("GET")).and(path("/api/states/media_player.sala"))
        .respond_with(slow().set_body_json(json!({"state":"idle","attributes":{}}))).mount(&srv).await;
    Mock::given(method("POST")).and(path("/v1/data_sources/ds/query"))
        .respond_with(slow().set_body_json(json!({"results":[],"has_more":false}))).mount(&srv).await;
    let (st, _d) = state(&[("HA_URL", srv.uri()), ("HA_TOKEN", "t".into()), ("HA_MEDIA_PLAYER", "media_player.sala".into()),
        ("NOTION_URL", srv.uri()), ("NOTION_TOKEN", "t".into()), ("NOTION_DATA_SOURCE", "ds".into())]);
    let t = Instant::now();
    let v = json_of(app(st).oneshot(Request::get("/api/panel").body(Body::empty()).unwrap()).await.unwrap()).await;
    assert_eq!((v["sources"]["music"].as_str(), v["sources"]["notion"].as_str()), (Some("ok"), Some("ok")));
    assert!(t.elapsed() < Duration::from_millis(700), "serial tardaría ~800 ms; tardó {:?}", t.elapsed());
}
