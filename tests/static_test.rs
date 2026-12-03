use axum::body::Body;
use axum::http::{Request, StatusCode};
use panel_tv::config::Config;
use std::collections::HashMap;
use tower::ServiceExt;

fn env(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

#[test]
fn config_defaults_and_split() {
    let c = Config::from_map(&env(&[]));
    assert_eq!(c.port, 8080);
    assert_eq!(c.tz, chrono_tz::America::Santiago);
    assert_eq!(c.live_min_seconds, 43200);
    let c = Config::from_map(&env(&[("HA_CALENDARS", "a, b")]));
    assert_eq!(c.ha_calendars, vec!["a".to_string(), "b".to_string()]);
}

#[tokio::test]
async fn serves_index_at_root() {
    let app = panel_tv::web::router();
    let res = app.clone().oneshot(Request::get("/").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(res.headers()["content-type"].to_str().unwrap().starts_with("text/html"));
    let res = app.oneshot(Request::get("/nope").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}
