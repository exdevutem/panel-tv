pub mod config;
pub mod web;

use std::sync::Arc;

#[derive(Clone)]
pub struct AppState {
    pub cfg: Arc<config::Config>,
}

pub fn app(state: AppState) -> axum::Router {
    web::router().with_state(state)
}
pub mod store;
pub mod ha;
pub mod model;
pub mod notion;
