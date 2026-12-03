use panel_tv::{app, config::Config, AppState};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt::init();
    let cfg = Config::from_env();
    let port = cfg.port;
    let store = panel_tv::store::Store::open(&cfg.data_dir)?;
    let state = AppState::new(cfg, store);
    let addr = format!("0.0.0.0:{port}");
    tracing::info!("Panel ExDev en http://{addr}/");
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    axum::serve(listener, app(state)).await?;
    Ok(())
}
