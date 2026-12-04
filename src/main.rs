use panel_tv::{app, config::Config, AppState};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    if std::env::args().nth(1).as_deref() == Some("healthcheck") {
        // Usado por HEALTHCHECK del Dockerfile: la imagen no trae curl
        let port = std::env::var("PORT").unwrap_or_else(|_| "8080".into());
        let ok = reqwest::get(format!("http://127.0.0.1:{port}/")).await.map(|r| r.status().is_success()).unwrap_or(false);
        std::process::exit(if ok { 0 } else { 1 });
    }
    match std::env::args().nth(1).as_deref() {
        Some(cmd @ ("install-service" | "uninstall-service")) => {
            let rest: Vec<String> = std::env::args().skip(2).collect();
            let res = if cmd == "install-service" { panel_tv::service::install(&rest) } else { panel_tv::service::uninstall(&rest) };
            if let Err(e) = res {
                eprintln!("error: {e:#}");
                std::process::exit(1);
            }
            return Ok(());
        }
        _ => {}
    }
    Config::load_dotenv();
    // LOG_LEVEL: off | error (por defecto) | warn | info | debug | trace
    let level = std::env::var("LOG_LEVEL").ok().and_then(|v| v.trim().parse::<tracing::level_filters::LevelFilter>().ok()).unwrap_or(tracing::level_filters::LevelFilter::ERROR);
    tracing_subscriber::fmt().with_max_level(level).init();
    let cfg = Config::from_env();
    let port = cfg.port;
    let store = panel_tv::store::Store::open(&cfg.data_dir)?;
    let state = AppState::new(cfg, store);
    panel_tv::notion::spawn_access_sync(state.notion.clone(), state.store.clone());
    let addr = format!("0.0.0.0:{port}");
    tracing::info!("Panel ExDev en http://{addr}/");
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    axum::serve(listener, app(state)).await?;
    Ok(())
}
