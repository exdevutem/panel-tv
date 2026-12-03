use axum::{
    extract::Path,
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "web/"]
struct Assets;

async fn index() -> Response {
    serve("index.html")
}

async fn asset(Path(path): Path<String>) -> Response {
    serve(&path)
}

pub fn serve(path: &str) -> Response {
    let path = path.trim_start_matches('/');
    let path = if path.ends_with('/') { format!("{path}index.html") } else { path.to_string() };
    match Assets::get(&path) {
        Some(f) => {
            let mime = mime_guess::from_path(&path).first_or_octet_stream();
            let ctype = if mime.type_() == "text" || mime.subtype() == "javascript" {
                format!("{}; charset=utf-8", mime)
            } else {
                mime.to_string()
            };
            ([(header::CONTENT_TYPE, ctype), (header::CACHE_CONTROL, "no-store".into())], f.data.into_owned())
                .into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Rutas estáticas: `/` y `/{*path}` (el panel de la TV y `/admin/*` la UI).
pub fn router<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new().route("/", get(index)).route("/*path", get(asset))
}
