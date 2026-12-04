use crate::config::Config;
use crate::model::{Event, Room, Source};
use crate::{notion, AppState};
use async_trait::async_trait;
use axum::{
    extract::State,
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use chrono::Utc;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

#[async_trait]
pub trait CalendarSource: Send + Sync {
    async fn events(&self) -> Source<Vec<Event>>;
}

pub struct HaCalendar {
    pub cfg: Arc<Config>,
    pub ha: Arc<crate::ha::Ha>,
}

#[async_trait]
impl CalendarSource for HaCalendar {
    async fn events(&self) -> Source<Vec<Event>> {
        if self.cfg.ha_token.is_empty() || self.cfg.ha_calendars.is_empty() {
            return Source::Off;
        }
        match self.ha.events(&self.cfg.tz).await {
            Ok(v) => Source::Ok(v),
            Err(e) => Source::Error(e.to_string()),
        }
    }
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/panel", get(panel))
        .route("/api/art", get(art))
        .route("/api/room", post(set_room))
}

fn to_source<T>(r: anyhow::Result<T>) -> Source<T> {
    match r {
        Ok(v) => Source::Ok(v),
        Err(e) => {
            tracing::error!("fuente con error: {e:#}");
            Source::Error(e.to_string())
        }
    }
}

const EVENTS_MAX_STALE: Duration = Duration::from_secs(3600);
const NOTION_MAX_STALE: Duration = Duration::from_secs(24 * 3600);

async fn panel(State(st): State<AppState>) -> Response {
    let cfg = &st.cfg;
    let ha_on = !cfg.ha_token.is_empty();

    let music = async {
        if ha_on && !cfg.ha_media_player.is_empty() { to_source(st.ha.music().await) } else { Source::Off }
    };
    let room = async {
        if ha_on && !cfg.ha_room_entity.is_empty() {
            to_source(st.ha.room().await)
        } else {
            match st.room.lock().unwrap().clone() {
                Some(r) => Source::Ok(r),
                None => Source::Off,
            }
        }
    };
    // Eventos: si la fuente falla se muestran los últimos datos buenos (máx. 1 h) pero con estado "error"
    let events = async {
        let cal = st.calendar.clone();
        match st
            .cache
            .fetch("events", Duration::from_secs(60), EVENTS_MAX_STALE, async move {
                match cal.events().await {
                    Source::Ok(v) => Ok(Some(v)),
                    Source::Off => Ok(None),
                    Source::Error(e) => {
                        tracing::error!("calendario: {e}");
                        Err(anyhow::anyhow!(e))
                    }
                }
            })
            .await
        {
            Ok((Some(v), false)) => (Some(v), "ok"),
            Ok((Some(v), true)) => (Some(v), "error"),
            Ok((None, _)) => (None, "off"),
            Err(_) => (None, "error"),
        }
    };
    let notion_part = async {
        if cfg.notion_token.is_empty() {
            return (Value::Null, Value::Null, "off");
        }
        let n = st.notion.clone();
        match st.cache.fetch("notion", Duration::from_secs(600), NOTION_MAX_STALE, async move { n.query().await }).await {
            Ok((rows, stale)) => {
                let (b, m) = notion::parse_notion(&rows, Utc::now().with_timezone(&cfg.tz).date_naive());
                (json!(b), json!(m), if stale { "error" } else { "ok" })
            }
            Err(e) => {
                tracing::error!("notion: {e:#}");
                (Value::Null, Value::Null, "error")
            }
        }
    };
    // Las fuentes se consultan en paralelo: una lenta no retrasa a las demás
    let (music, room, (events, events_status), (birthdays, members, notion_status)) =
        tokio::join!(music, room, events, notion_part);

    let widgets = st.store.widgets().unwrap_or_default();
    let body = json!({
        "ts": Utc::now().to_rfc3339(),
        "music": music.data(),
        "room": room.data(),
        "events": events,
        "birthdays": birthdays,
        "members": members,
        "widgets": widgets,
        "sources": {
            "music": music.status(), "room": room.status(),
            "calendar": events_status, "notion": notion_status,
        },
    });
    ([(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
}

async fn art(State(st): State<AppState>) -> Response {
    if st.cfg.ha_token.is_empty() || st.cfg.ha_media_player.is_empty() {
        return StatusCode::NOT_FOUND.into_response();
    }
    match st.ha.art().await {
        Ok((bytes, ctype)) => ([(header::CONTENT_TYPE, ctype), (header::CACHE_CONTROL, "no-store".into())], bytes).into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn set_room(State(st): State<AppState>, headers: HeaderMap, body: axum::body::Bytes) -> Response {
    let key = &st.cfg.panel_key;
    if !key.is_empty() && headers.get("x-panel-key").and_then(|v| v.to_str().ok()) != Some(key.as_str()) {
        return (StatusCode::UNAUTHORIZED, Json(json!({"error": "clave inválida"}))).into_response();
    }
    let count = serde_json::from_slice::<Value>(&body).ok().and_then(|v| v["count"].as_i64()).filter(|c| (0..=999).contains(c));
    let Some(count) = count else {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": "se espera {\"count\": <entero>}"}))).into_response();
    };
    *st.room.lock().unwrap() = Some(Room { count, ts: Some(Utc::now().to_rfc3339()) });
    Json(json!({"ok": true, "count": count})).into_response()
}
