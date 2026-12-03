use panel_tv::config::Config;
use panel_tv::google::{Google, GoogleCalendar, GStatus};
use panel_tv::ha::Ha;
use panel_tv::model::Source;
use panel_tv::panel::{CalendarSource, HaCalendar};
use panel_tv::store::Store;
use serde_json::json;
use std::collections::HashMap;
use std::sync::Arc;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

struct Env {
    g: Arc<Google>,
    store: Arc<Store>,
    cfg: Arc<Config>,
    _d: tempfile::TempDir,
}

fn env(srv: &MockServer, extra: &[(&str, &str)]) -> Env {
    let d = tempfile::tempdir().unwrap();
    let mut m: HashMap<String, String> = HashMap::new();
    m.insert("DATA_DIR".into(), d.path().display().to_string());
    m.insert("GOOGLE_CLIENT_ID".into(), "cid".into());
    m.insert("GOOGLE_CLIENT_SECRET".into(), "cs".into());
    m.insert("GOOGLE_TOKEN_URL".into(), format!("{}/token", srv.uri()));
    m.insert("GOOGLE_USERINFO_URL".into(), format!("{}/userinfo", srv.uri()));
    m.insert("GOOGLE_CALENDAR_URL".into(), format!("{}/calendar", srv.uri()));
    m.insert("GOOGLE_PEOPLE_URL".into(), format!("{}/people", srv.uri()));
    for (k, v) in extra {
        m.insert(k.to_string(), v.to_string());
    }
    let cfg = Arc::new(Config::from_map(&m));
    let store = Arc::new(Store::open(&cfg.data_dir).unwrap());
    let g = Arc::new(Google::new(cfg.clone(), store.clone(), reqwest::Client::new()));
    Env { g, store, cfg, _d: d }
}

async fn token_ok(srv: &MockServer) {
    Mock::given(method("POST")).and(path("/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"access_token":"at","expires_in":3600})))
        .mount(srv).await;
}

async fn userinfo(srv: &MockServer, email: &str) {
    Mock::given(method("GET")).and(path("/userinfo"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"email":email,"email_verified":true})))
        .mount(srv).await;
}

fn connected(e: &Env) {
    e.store.kv_set("google_refresh_token", "r").unwrap();
}

#[tokio::test]
async fn finish_connect_rejects_other_account() {
    let srv = MockServer::start().await;
    Mock::given(method("POST")).and(path("/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"access_token":"at","refresh_token":"r1"}))).mount(&srv).await;
    userinfo(&srv, "otro@gmail.com").await;
    let e = env(&srv, &[]);
    assert!(e.g.finish_connect("code").await.is_err());
    assert_eq!(e.g.status(), GStatus::Disconnected);
    assert!(e.store.kv_get("google_refresh_token").is_none());
}

#[tokio::test]
async fn reconnect_without_refresh_token_keeps_old() {
    let srv = MockServer::start().await;
    Mock::given(method("POST")).and(path("/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"access_token":"at","refresh_token":"r1"})))
        .up_to_n_times(1).mount(&srv).await;
    Mock::given(method("POST")).and(path("/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"access_token":"at2"}))).mount(&srv).await;
    userinfo(&srv, "EXDEV@utem.cl").await;
    let e = env(&srv, &[]);
    e.g.finish_connect("c1").await.unwrap();
    assert_eq!(e.store.kv_get("google_refresh_token").as_deref(), Some("r1"));
    assert_eq!(e.g.status(), GStatus::Connected);
    e.g.finish_connect("c2").await.unwrap();
    assert_eq!(e.store.kv_get("google_refresh_token").as_deref(), Some("r1"));
}

#[tokio::test]
async fn invalid_grant_marks_revoked_and_falls_back_to_ha() {
    let srv = MockServer::start().await;
    Mock::given(method("POST")).and(path("/token"))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({"error":"invalid_grant"}))).mount(&srv).await;
    Mock::given(method("GET")).and(path("/api/calendars/calendar.club"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {"summary":"Desde HA","start":{"dateTime":"2030-01-01T10:00:00-03:00"},"end":{"dateTime":"2030-01-01T11:00:00-03:00"}}
        ]))).mount(&srv).await;
    let e = env(&srv, &[("HA_URL", &srv.uri()), ("HA_TOKEN", "t"), ("HA_CALENDARS", "calendar.club")]);
    connected(&e);
    let cal = GoogleCalendar { google: e.g.clone(), fallback: HaCalendar { cfg: e.cfg.clone(), ha: Arc::new(Ha::new(e.cfg.clone())) } };
    match cal.events().await {
        Source::Ok(v) => assert_eq!(v[0].title.as_deref(), Some("Desde HA")),
        other => panic!("se esperaba HA, llegó {:?}", other.status()),
    }
    assert_eq!(e.g.status(), GStatus::Revoked);
}

async fn people_mocks(srv: &MockServer, connections: serde_json::Value) {
    Mock::given(method("GET")).and(path("/people/contactGroups"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"contactGroups":[
            {"resourceName":"contactGroups/1","name":"Miembro Activo"},
            {"resourceName":"contactGroups/2","name":"Trainee"},
            {"resourceName":"contactGroups/3","name":"Veterano"},
            {"resourceName":"contactGroups/9","name":"Proveedores"},
            {"resourceName":"contactGroups/myContacts","name":"myContacts"}
        ]}))).mount(srv).await;
    Mock::given(method("GET")).and(path("/people/people/me/connections"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"connections": connections}))).mount(srv).await;
}

fn person(email: Option<&str>, groups: &[&str]) -> serde_json::Value {
    json!({
        "emailAddresses": email.map(|e| vec![json!({"value": e})]).unwrap_or_default(),
        "memberships": groups.iter().map(|g| json!({"contactGroupMembership":{"contactGroupResourceName": format!("contactGroups/{g}")}})).collect::<Vec<_>>()
    })
}

#[tokio::test]
async fn contacts_in_two_groups_map_both() {
    let srv = MockServer::start().await;
    token_ok(&srv).await;
    people_mocks(&srv, json!([person(Some("Ana@X.cl"), &["2", "3"])])).await;
    let e = env(&srv, &[]);
    connected(&e);
    e.g.sync_contacts().await.unwrap();
    e.store.set_group_enabled("Veterano", true).unwrap();
    assert!(e.store.is_member_enabled("ana@x.cl"));
    e.store.set_group_enabled("Veterano", false).unwrap();
    e.store.set_group_enabled("Trainee", true).unwrap();
    assert!(e.store.is_member_enabled("ana@x.cl"));
}

#[tokio::test]
async fn ignores_labels_outside_the_three_groups() {
    let srv = MockServer::start().await;
    token_ok(&srv).await;
    people_mocks(&srv, json!([person(Some("bea@x.cl"), &["9"])])).await;
    let e = env(&srv, &[]);
    connected(&e);
    e.g.sync_contacts().await.unwrap();
    let names: Vec<_> = e.store.groups().unwrap().into_iter().map(|g| g.name).collect();
    assert_eq!(names, ["Miembro Activo", "Trainee", "Veterano"]);
    for g in &names {
        e.store.set_group_enabled(g, true).unwrap();
    }
    assert!(!e.store.is_member_enabled("bea@x.cl"));
}

#[tokio::test]
async fn contacts_without_email_are_skipped() {
    let srv = MockServer::start().await;
    token_ok(&srv).await;
    people_mocks(&srv, json!([person(None, &["1"]), person(Some("cris@x.cl"), &["1"])])).await;
    let e = env(&srv, &[]);
    connected(&e);
    e.g.sync_contacts().await.unwrap();
    e.store.set_group_enabled("Miembro Activo", true).unwrap();
    assert!(e.store.is_member_enabled("cris@x.cl"));
}

#[tokio::test]
async fn all_day_event_end_is_inclusive() {
    let srv = MockServer::start().await;
    token_ok(&srv).await;
    Mock::given(method("GET")).and(path("/calendar/calendars/primary/events"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"items":[
            {"summary":"Hackatón","start":{"date":"2030-03-01"},"end":{"date":"2030-03-03"},"location":"Lab"}
        ]}))).mount(&srv).await;
    let e = env(&srv, &[]);
    connected(&e);
    let v = e.g.events().await.unwrap();
    assert_eq!(v.len(), 1);
    assert!(v[0].all_day);
    assert_eq!((v[0].start.as_str(), v[0].end.as_str()), ("2030-03-01", "2030-03-02"));
}

#[tokio::test]
async fn empty_calendar_returns_empty_list() {
    let srv = MockServer::start().await;
    token_ok(&srv).await;
    Mock::given(method("GET")).and(path("/calendar/calendars/primary/events"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"kind":"calendar#events"}))).mount(&srv).await;
    let e = env(&srv, &[]);
    connected(&e);
    assert!(e.g.events().await.unwrap().is_empty());
}

#[tokio::test]
async fn disconnect_forgets_everything() {
    let srv = MockServer::start().await;
    let e = env(&srv, &[]);
    connected(&e);
    e.store.kv_set("google_calendars", "[\"x\"]").unwrap();
    e.g.disconnect().unwrap();
    assert_eq!(e.g.status(), GStatus::Disconnected);
    assert!(e.store.kv_get("google_calendars").is_none());
}
