use crate::auth::{random_token, set_cookie, RequireAdmin, RequireMember, STATE_COOKIE};
use crate::session::sign_payload;
use crate::store::WidgetCfg;
use crate::AppState;
use axum::{
    extract::{Path, State},
    http::{header, StatusCode},
    response::{AppendHeaders, IntoResponse, Redirect, Response},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/admin", get(page))
        .route("/admin/", get(page))
        .route("/admin/api/state", get(state))
        .route("/admin/api/widgets", post(set_widgets))
        .route("/admin/api/groups/:name", post(set_group))
        .route("/admin/api/calendars", post(set_calendars))
        .route("/admin/connect", post(connect))
        .route("/admin/api/disconnect", post(disconnect))
        .route("/admin/api/refresh-members", post(refresh_members))
}

fn err(code: StatusCode, msg: impl ToString) -> Response {
    (code, Json(json!({"error": msg.to_string()}))).into_response()
}

async fn page(_: RequireMember) -> Response {
    crate::web::serve("admin/index.html")
}

async fn state(RequireMember(a): RequireMember, State(st): State<AppState>) -> Response {
    let mut v = json!({
        "email": a.email,
        "role": a.role.as_str(),
        "widgets": st.store.widgets().unwrap_or_default(),
    });
    if a.role == crate::auth::Role::Admin {
        let calendars = if st.google.status() == crate::google::GStatus::Connected {
            st.google.calendars().await.unwrap_or_default()
        } else {
            vec![]
        };
        v["groups"] = json!(st.store.groups().unwrap_or_default());
        v["notion"] = json!({"configured": !st.cfg.notion_token.is_empty()});
        v["google"] = json!({"status": st.google.status(), "account": st.google.account()});
        v["calendars"] = json!(calendars);
    }
    Json(v).into_response()
}

#[derive(Deserialize)]
struct WidgetsBody {
    widgets: Vec<WidgetCfg>,
}

async fn set_widgets(_: RequireMember, State(st): State<AppState>, Json(b): Json<WidgetsBody>) -> Response {
    match st.store.set_widgets(&b.widgets) {
        Ok(()) => Json(json!({"ok": true, "widgets": st.store.widgets().unwrap_or_default()})).into_response(),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

#[derive(Deserialize)]
struct EnabledBody {
    enabled: bool,
}

async fn set_group(_: RequireAdmin, State(st): State<AppState>, Path(name): Path<String>, Json(b): Json<EnabledBody>) -> Response {
    match st.store.set_group_enabled(&name, b.enabled) {
        Ok(true) => Json(json!({"ok": true})).into_response(),
        Ok(false) => err(StatusCode::NOT_FOUND, "grupo no encontrado"),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

#[derive(Deserialize)]
struct CalendarsBody {
    selected: Vec<String>,
}

async fn set_calendars(_: RequireAdmin, State(st): State<AppState>, Json(b): Json<CalendarsBody>) -> Response {
    match st.google.set_selected_calendars(&b.selected) {
        Ok(()) => {
            st.cache.clear("events");
            Json(json!({"ok": true})).into_response()
        }
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn connect(_: RequireAdmin, State(st): State<AppState>) -> Response {
    let state = format!("connect:{}", random_token());
    let cookie = set_cookie(&st.cfg, STATE_COOKIE, &sign_payload(&state, &st.secret), 600);
    (AppendHeaders([(header::SET_COOKIE, cookie)]), Redirect::to(&st.google.connect_url(&state))).into_response()
}

async fn disconnect(_: RequireAdmin, State(st): State<AppState>) -> Response {
    match st.google.disconnect() {
        Ok(()) => {
            st.cache.clear("events");
            Json(json!({"ok": true})).into_response()
        }
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn refresh_members(_: RequireAdmin, State(st): State<AppState>) -> Response {
    if st.cfg.notion_token.is_empty() {
        return err(StatusCode::BAD_REQUEST, "Notion no está configurado (NOTION_TOKEN)");
    }
    match st.notion.sync_access(&st.store).await {
        Ok(()) => Json::<Value>(json!({"ok": true, "groups": st.store.groups().unwrap_or_default()})).into_response(),
        Err(e) => err(StatusCode::BAD_GATEWAY, e),
    }
}
