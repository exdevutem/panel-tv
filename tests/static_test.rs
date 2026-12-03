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

#[tokio::test]
async fn embeds_all_widget_files() {
    let app = panel_tv::web::router();
    for f in ["music", "room", "events", "birthdays", "members"] {
        let res = app.clone().oneshot(Request::get(format!("/widgets/{f}.js")).body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK, "{f}");
        assert!(res.headers()["content-type"].to_str().unwrap().contains("javascript"), "{f}");
    }
    for f in ["/core.js", "/util.js", "/demo.js", "/style.css", "/img/iso.svg", "/fonts/inter-700.woff2"] {
        let res = app.clone().oneshot(Request::get(f).body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK, "{f}");
    }
}

#[tokio::test]
async fn index_has_no_inline_script() {
    let app = panel_tv::web::router();
    let res = app.oneshot(Request::get("/").body(axum::body::Body::empty()).unwrap()).await.unwrap();
    let html = String::from_utf8(http_body_util::BodyExt::collect(res.into_body()).await.unwrap().to_bytes().to_vec()).unwrap();
    assert!(!html.contains("<script>"), "no debe haber script inline");
    assert!(html.contains(r#"type="module""#));
}
