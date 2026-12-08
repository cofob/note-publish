//! Native server: SQLite + S3-compatible or filesystem blob storage.

mod http;
mod sqlite;
mod store;

use std::sync::Arc;
use std::time::Duration;

use axum::http::{StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use note_publish_core::{AppState, Config, gc, log, router};
use object_store::ObjectStore;
use rust_embed::RustEmbed;
use tower_http::compression::CompressionLayer;
use tower_http::compression::predicate::{DefaultPredicate, NotForContentType, Predicate};

/// `SvelteKit` build (`bun run build` in `web/`): `_app/`, `assets/`, `favicon.svg`.
#[derive(RustEmbed)]
#[folder = "../../web/build"]
#[allow_missing = true]
struct Assets;

async fn asset(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    match Assets::get(path) {
        Some(file) => {
            let mime = mime_guess::from_path(path).first_or_octet_stream();
            // Hashed build files never change.
            let cache = if path.starts_with("_app/immutable/") {
                "public, max-age=31536000, immutable"
            } else {
                "public, max-age=3600"
            };
            (
                [
                    (header::CONTENT_TYPE, mime.as_ref().to_string()),
                    (header::CACHE_CONTROL, cache.into()),
                ],
                file.data,
            )
                .into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Brotli/gzip for text, scripts and WASM; not for media or encrypted blobs.
fn compression() -> CompressionLayer<impl tower_http::compression::Predicate> {
    let predicate = DefaultPredicate::new()
        .and(NotForContentType::const_new("application/octet-stream"))
        .and(NotForContentType::const_new("video/"))
        .and(NotForContentType::const_new("audio/"));
    CompressionLayer::new().compress_when(predicate)
}

fn env(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|v| !v.is_empty())
}

fn blob_store() -> Result<Arc<dyn ObjectStore>, String> {
    match env("STORAGE").as_deref().unwrap_or("fs") {
        "fs" => {
            let dir = env("STORAGE_PATH").unwrap_or_else(|| "data/blobs".into());
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            Ok(Arc::new(
                object_store::local::LocalFileSystem::new_with_prefix(dir)
                    .map_err(|e| e.to_string())?,
            ))
        }
        // Reads AWS_ACCESS_KEY_ID, AWS_SECRET_ACCESS_KEY, AWS_REGION, AWS_ENDPOINT, AWS_BUCKET, ...
        "s3" => Ok(Arc::new(
            object_store::aws::AmazonS3Builder::from_env()
                .build()
                .map_err(|e| e.to_string())?,
        )),
        other => Err(format!("unknown STORAGE={other}, expected fs or s3")),
    }
}

#[tokio::main]
async fn main() -> Result<(), String> {
    let config = Config::from_env(env)?;
    let db_path = env("DATABASE_PATH").unwrap_or_else(|| "data/db.sqlite".into());
    if let Some(dir) = std::path::Path::new(&db_path).parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let state = AppState {
        db: Arc::new(sqlite::Sqlite::open(&db_path).map_err(|e| e.message)?),
        blobs: Arc::new(store::Store(blob_store()?)),
        http: Arc::new(http::Client(reqwest::Client::new())),
        config: Arc::new(config),
    };

    let gc_state = state.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(3600));
        loop {
            tick.tick().await;
            match gc(&gc_state).await {
                Ok(0) => {}
                Ok(n) => log(&format!("gc: removed {n} blobs")),
                Err(e) => log(&format!("gc failed: {}", e.message)),
            }
        }
    });

    let app = router(state)
        .route("/_app/{*path}", get(asset))
        .route("/assets/{*path}", get(asset))
        .route("/favicon.svg", get(asset))
        .layer(compression());
    let bind = env("BIND").unwrap_or_else(|| "0.0.0.0:8080".into());
    let listener = tokio::net::TcpListener::bind(&bind)
        .await
        .map_err(|e| e.to_string())?;
    log(&format!("listening on {bind}"));
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            tokio::signal::ctrl_c().await.ok();
        })
        .await
        .map_err(|e| e.to_string())
}
