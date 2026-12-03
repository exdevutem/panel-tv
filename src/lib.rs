pub mod cache;
pub mod config;
pub mod ha;
pub mod model;
pub mod notion;
pub mod panel;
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
}

impl AppState {
    pub fn new(cfg: config::Config, store: store::Store) -> AppState {
        let cfg = Arc::new(cfg);
        let ha = Arc::new(ha::Ha::new(cfg.clone()));
        AppState {
            notion: Arc::new(notion::Notion::new(cfg.clone())),
            calendar: Arc::new(panel::HaCalendar { cfg: cfg.clone(), ha: ha.clone() }),
            ha,
            store: Arc::new(store),
            cache: Arc::new(cache::Cache::default()),
            room: Arc::new(Mutex::new(None)),
            cfg,
        }
    }
}

pub fn app(state: AppState) -> axum::Router {
    panel::router().merge(web::router()).with_state(state)
}
