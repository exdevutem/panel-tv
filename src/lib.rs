pub mod cache;
pub mod config;
pub mod ha;
pub mod model;
pub mod notion;
pub mod panel;
pub mod service;
pub mod store;
pub mod web;

use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct AppState {
    pub cfg: Arc<config::Config>,
    pub store: Arc<store::Store>,
    pub ha: Arc<ha::Ha>,
    pub notion: Arc<notion::Notion>,
    pub cache: Arc<cache::Cache>,
    pub room: Arc<Mutex<Option<model::Room>>>,
    pub calendar: Arc<dyn panel::CalendarSource>,
    pub google: Arc<google::Google>,
    pub http: reqwest::Client,
    pub secret: Arc<String>,
}

impl AppState {
    pub fn new(cfg: config::Config, store: store::Store) -> AppState {
        let cfg = Arc::new(cfg);
        let ha = Arc::new(ha::Ha::new(cfg.clone()));
        // Sin SESSION_SECRET se genera uno y se persiste, para que las sesiones sobrevivan a un reinicio.
        let secret = if !cfg.session_secret.is_empty() {
            cfg.session_secret.clone()
        } else {
            store.kv_get("session_secret").unwrap_or_else(|| {
                let s = auth::random_token() + &auth::random_token();
                let _ = store.kv_set("session_secret", &s);
                s
            })
        };
        let store = Arc::new(store);
        let http = reqwest::Client::builder().timeout(std::time::Duration::from_secs(15)).build().unwrap();
        let google = Arc::new(google::Google::new(cfg.clone(), store.clone(), http.clone()));
        AppState {
            notion: Arc::new(notion::Notion::new(cfg.clone())),
            calendar: Arc::new(google::GoogleCalendar {
                google: google.clone(),
                fallback: panel::HaCalendar { cfg: cfg.clone(), ha: ha.clone() },
            }),
            google,
            ha,
            store,
            cache: Arc::new(cache::Cache::default()),
            room: Arc::new(Mutex::new(None)),
            http,
            secret: Arc::new(secret),
            cfg,
        }
    }
}

pub fn app(state: AppState) -> axum::Router {
    panel::router()
        .merge(auth::router())
        .merge(admin::router())
        .merge(web::router())
        .layer(axum::middleware::from_fn_with_state(state.clone(), auth::check_origin))
        .with_state(state)
}
pub mod auth;
pub mod session;
pub mod google;
pub mod admin;
