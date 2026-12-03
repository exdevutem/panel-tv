use chrono::NaiveDate;
use panel_tv::config::Config;
use panel_tv::ha::{music_from_state, normalize_ha_event};
use panel_tv::notion::{parse_notion, short_name, Notion};
use serde_json::json;
use std::collections::HashMap;
use std::sync::Arc;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn row(name: &str, bd: Option<&str>, roles: &[&str], created: &str) -> serde_json::Value {
    json!({
        "created_time": created,
        "properties": {
            "Nombre": {"title": [{"plain_text": name}]},
            "Cumpleaños": {"date": bd.map(|b| json!({"start": b}))},
            "Puesto de trabajo": {"multi_select": roles.iter().map(|r| json!({"name": r})).collect::<Vec<_>>()},
        }
    })
}

fn day(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

#[test]
fn short_name_drops_middle_names() {
    assert_eq!(short_name("Nicolás Leonardo Soto Mardones"), "Nicolás Soto");
    assert_eq!(short_name("Ana Pérez"), "Ana Pérez");
    assert_eq!(short_name("Ana"), "Ana");
}

#[test]
fn inactive_members_are_skipped() {
    let rows = vec![
        row("Ana Pérez", None, &["Inactivo"], "2024-01-01T00:00:00Z"),
        row("Beto Soto", None, &["Dev"], "2024-02-01T00:00:00Z"),
    ];
    let (_, members) = parse_notion(&rows, day(2025, 1, 10));
    assert_eq!(members.len(), 1);
    assert_eq!(members[0].name, "Beto Soto");
    assert_eq!(members[0].role, "Dev");
}

#[test]
fn birthday_feb29_non_leap_uses_feb28() {
    let rows = vec![row("Ana Pérez", Some("2000-02-29"), &[], "2024-01-01T00:00:00Z")];
    let (b, _) = parse_notion(&rows, day(2025, 1, 10));
    assert_eq!((b[0].month, b[0].day, b[0].days), (2, 29, 49));
}

#[test]
fn birthdays_sorted_by_days_until() {
    let rows = vec![
        row("Zeta Uno", Some("1990-12-01"), &[], "2024-01-01T00:00:00Z"),
        row("Alfa Dos", Some("1990-01-12"), &[], "2024-01-01T00:00:00Z"),
        row("Pasado Tres", Some("1990-01-09"), &[], "2024-01-01T00:00:00Z"),
    ];
    let (b, _) = parse_notion(&rows, day(2025, 1, 10));
    let names: Vec<_> = b.iter().map(|x| x.name.as_str()).collect();
    assert_eq!(names, ["Alfa Dos", "Zeta Uno", "Pasado Tres"]);
    assert_eq!(b[0].days, 2);
}

#[test]
fn members_are_newest_first_and_capped_at_8() {
    let rows: Vec<_> = (1..=10).map(|i| row(&format!("N{i} A"), None, &[], &format!("2024-01-{i:02}T00:00:00Z"))).collect();
    let (_, m) = parse_notion(&rows, day(2025, 1, 10));
    assert_eq!(m.len(), 8);
    assert_eq!(m[0].name, "N10 A");
}

#[test]
fn live_stream_clears_duration_and_position() {
    let st = json!({"state":"playing","attributes":{"media_title":"Radio","media_duration":99999,"media_position":88888}});
    let m = music_from_state(&st, 43200);
    assert!(m.live);
    assert!(m.duration.is_none() && m.position.is_none());
    let st = json!({"state":"playing","attributes":{"media_title":"Song","media_duration":200,"media_position":10}});
    let m = music_from_state(&st, 43200);
    assert!(!m.live);
    assert_eq!(m.duration, Some(200.0));
}

#[test]
fn remote_art_url_passthrough_local_art_uses_api_art() {
    let st = json!({"state":"playing","attributes":{"media_title":"A B","entity_picture":"https://i.ytimg.com/x.jpg"}});
    assert_eq!(music_from_state(&st, 1).art.as_deref(), Some("https://i.ytimg.com/x.jpg"));
    let st = json!({"state":"playing","attributes":{"media_title":"A B","entity_picture":"/api/media_player_proxy/x"}});
    assert_eq!(music_from_state(&st, 1).art.as_deref(), Some("/api/art?v=A%20B"));
    let st = json!({"state":"idle","attributes":{}});
    assert_eq!(music_from_state(&st, 1).art, None);
}

#[test]
fn ha_all_day_end_is_inclusive() {
    let e = normalize_ha_event(&json!({"summary":"Taller","start":{"date":"2025-03-01"},"end":{"date":"2025-03-03"}}));
    assert!(e.all_day);
    assert_eq!(e.end, "2025-03-02");
    let e = normalize_ha_event(&json!({"summary":"Reunión","start":{"dateTime":"2025-03-01T10:00:00-03:00"},"end":{"dateTime":"2025-03-01T11:00:00-03:00"},"location":"Sala"}));
    assert!(!e.all_day);
    assert_eq!(e.location.as_deref(), Some("Sala"));
}

#[tokio::test]
async fn notion_query_follows_pagination() {
    let srv = MockServer::start().await;
    let p = "/v1/data_sources/ds1/query";
    Mock::given(method("POST")).and(path(p))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"results":[{"id":"1"}],"has_more":true,"next_cursor":"c2"})))
        .up_to_n_times(1).mount(&srv).await;
    Mock::given(method("POST")).and(path(p))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"results":[{"id":"2"}],"has_more":false})))
        .mount(&srv).await;
    let env: HashMap<String, String> = [("NOTION_URL", srv.uri()), ("NOTION_TOKEN", "t".into()), ("NOTION_DATA_SOURCE", "ds1".into())]
        .into_iter().map(|(k, v)| (k.to_string(), v)).collect();
    let n = Notion::new(Arc::new(Config::from_map(&env)));
    let rows = n.query().await.unwrap();
    assert_eq!(rows.len(), 2);
}
