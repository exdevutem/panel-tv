use panel_tv::{app, config::Config, AppState};
use std::sync::Arc;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt::init();
    let cfg = Arc::new(Config::from_env());
    let addr = format!("0.0.0.0:{}", cfg.port);
    tracing::info!("Panel ExDev en http://{addr}/");
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    axum::serve(listener, app(AppState { cfg })).await?;
    Ok(())
}
