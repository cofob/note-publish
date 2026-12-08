//! Platform-independent application: storage traits, HTTP routes, templates.
//! Native server and Cloudflare Worker provide `Sql`, `BlobStore` and `Http` impls.

use std::sync::Arc;

use axum::Router;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use serde_json::Value;

mod api;
mod auth;
mod dash;
pub mod db;
pub mod page;
mod view;

pub use note_publish_render as render;

/// SQL parameter. Both backends are SQLite dialect (native SQLite and D1).
#[derive(Debug, Clone)]
pub enum Param {
    Null,
    Int(i64),
    Text(String),
}

impl From<i64> for Param {
    fn from(v: i64) -> Self {
        Param::Int(v)
    }
}
impl From<&str> for Param {
    fn from(v: &str) -> Self {
        Param::Text(v.into())
    }
}
impl From<String> for Param {
    fn from(v: String) -> Self {
        Param::Text(v)
    }
}
impl<T: Into<Param>> From<Option<T>> for Param {
    fn from(v: Option<T>) -> Self {
        v.map_or(Param::Null, Into::into)
    }
}

#[async_trait::async_trait]
pub trait Sql: Send + Sync {
    /// Rows as JSON objects (column name → value).
    async fn query(&self, sql: &str, params: Vec<Param>) -> Result<Vec<Value>>;
    /// Returns the number of changed rows.
    async fn execute(&self, sql: &str, params: Vec<Param>) -> Result<u64>;
}

pub struct Blob {
    pub bytes: Bytes,
    /// Full object size.
    pub size: u64,
    /// Byte offset of `bytes` when a range was requested.
    pub offset: u64,
}

#[async_trait::async_trait]
pub trait BlobStore: Send + Sync {
    async fn put(&self, key: &str, bytes: Bytes) -> Result<()>;
    /// `range` is `(offset, length)`.
    async fn get(&self, key: &str, range: Option<(u64, Option<u64>)>) -> Result<Option<Blob>>;
    async fn delete(&self, key: &str) -> Result<()>;
}

#[async_trait::async_trait]
pub trait Http: Send + Sync {
    async fn get_json(&self, url: &str) -> Result<Value>;
    async fn post_form(&self, url: &str, form: &[(&str, &str)]) -> Result<Value>;
}

#[derive(Debug, Clone)]
pub struct Config {
    /// Public base URL without trailing slash, e.g. `https://note.cofob.dev`.
    pub public_url: String,
    pub site_name: String,
    /// Brand on generated og:image cards.
    pub og_brand: String,
    pub oidc_issuer: String,
    pub oidc_client_id: String,
    pub oidc_client_secret: String,
    /// Dot path to a string array claim; `{client_id}` is replaced.
    pub oidc_role_claim: String,
    pub oidc_role: String,
    pub max_upload_bytes: usize,
}

impl Config {
    /// Read config from any key/value source (process env or Worker vars/secrets).
    pub fn from_env(get: impl Fn(&str) -> Option<String>) -> std::result::Result<Self, String> {
        let req = |k: &str| get(k).ok_or_else(|| format!("missing config {k}"));
        Ok(Config {
            public_url: req("PUBLIC_URL")?.trim_end_matches('/').to_string(),
            site_name: get("SITE_NAME").unwrap_or_else(|| "cofob share".into()),
            og_brand: get("OG_BRAND").unwrap_or_else(|| "cfb shr".into()),
            oidc_issuer: req("OIDC_ISSUER")?.trim_end_matches('/').to_string(),
            oidc_client_id: req("OIDC_CLIENT_ID")?,
            oidc_client_secret: req("OIDC_CLIENT_SECRET")?,
            oidc_role_claim: get("OIDC_ROLE_CLAIM")
                .unwrap_or_else(|| "resource_access.{client_id}.roles".into()),
            oidc_role: get("OIDC_ROLE").unwrap_or_else(|| "publisher".into()),
            max_upload_bytes: get("MAX_UPLOAD_BYTES")
                .and_then(|v| v.parse().ok())
                .unwrap_or(100 << 20),
        })
    }
}

#[derive(Clone)]
pub struct AppState {
    pub db: Arc<dyn Sql>,
    pub blobs: Arc<dyn BlobStore>,
    pub http: Arc<dyn Http>,
    pub config: Arc<Config>,
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .merge(auth::routes())
        .merge(dash::routes())
        .merge(api::routes(state.config.max_upload_bytes))
        .merge(view::routes())
        .fallback(|| async { Error::not_found() })
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            page::html_errors,
        ))
        .with_state(state)
}

/// Delete blobs that no version references. Run periodically (cron on Workers).
pub async fn gc(state: &AppState) -> Result<usize> {
    let hashes = db::orphan_blobs(&*state.db).await?;
    for h in &hashes {
        state.blobs.delete(&api::blob_key(h)).await?;
        db::delete_blob_row(&*state.db, h).await?;
    }
    Ok(hashes.len())
}

#[derive(Debug)]
pub struct Error {
    pub status: StatusCode,
    pub message: String,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Error {
            status,
            message: message.into(),
        }
    }
    pub fn internal(e: impl std::fmt::Display) -> Self {
        Error::new(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
    }
    pub fn not_found() -> Self {
        Error::new(StatusCode::NOT_FOUND, "not found")
    }
    pub fn bad_request(m: impl Into<String>) -> Self {
        Error::new(StatusCode::BAD_REQUEST, m)
    }
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        if self.status.is_server_error() {
            log(&format!("error: {}", self.message));
        }
        (
            self.status,
            axum::Json(serde_json::json!({ "error": self.message })),
        )
            .into_response()
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = console, js_name = log)]
    fn console_log(s: &str);
}

pub fn log(msg: &str) {
    #[cfg(target_arch = "wasm32")]
    console_log(msg);
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("{msg}");
}

/// Unix time in seconds.
pub fn now() -> i64 {
    // Milliseconds since epoch always fit into i64.
    #[cfg(target_arch = "wasm32")]
    #[allow(clippy::cast_possible_truncation)]
    return (js_sys::Date::now() / 1000.0) as i64;
    #[cfg(not(target_arch = "wasm32"))]
    return std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));
}

/// Random URL-safe token with `bytes` bytes of entropy.
pub fn random_token(bytes: usize) -> String {
    use base64::Engine;
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).expect("system RNG");
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(buf)
}

pub fn sha256_hex(data: &[u8]) -> String {
    use sha2::Digest;
    hex::encode(sha2::Sha256::digest(data))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, header};
    use tower::ServiceExt;

    /// Every dependency fails, as when the database is down.
    struct Down;

    #[async_trait::async_trait]
    impl Sql for Down {
        async fn query(&self, _: &str, _: Vec<Param>) -> Result<Vec<Value>> {
            Err(Error::internal("db down"))
        }
        async fn execute(&self, _: &str, _: Vec<Param>) -> Result<u64> {
            Err(Error::internal("db down"))
        }
    }

    #[async_trait::async_trait]
    impl BlobStore for Down {
        async fn put(&self, _: &str, _: Bytes) -> Result<()> {
            Err(Error::internal("down"))
        }
        async fn get(&self, _: &str, _: Option<(u64, Option<u64>)>) -> Result<Option<Blob>> {
            Err(Error::internal("down"))
        }
        async fn delete(&self, _: &str) -> Result<()> {
            Err(Error::internal("down"))
        }
    }

    #[async_trait::async_trait]
    impl Http for Down {
        async fn get_json(&self, _: &str) -> Result<Value> {
            Err(Error::internal("down"))
        }
        async fn post_form(&self, _: &str, _: &[(&str, &str)]) -> Result<Value> {
            Err(Error::internal("down"))
        }
    }

    fn app() -> Router {
        let config = Config::from_env(|k| match k {
            "PUBLIC_URL" => Some("http://test".into()),
            "OIDC_ISSUER" | "OIDC_CLIENT_ID" | "OIDC_CLIENT_SECRET" => Some("x".into()),
            _ => None,
        })
        .expect("config");
        router(AppState {
            db: Arc::new(Down),
            blobs: Arc::new(Down),
            http: Arc::new(Down),
            config: Arc::new(config),
        })
    }

    async fn get(path: &str, accept: &str) -> (StatusCode, String, String) {
        let req = Request::get(path)
            .header(header::ACCEPT, accept)
            .body(Body::empty())
            .expect("request");
        let res = app().oneshot(req).await.expect("response");
        let kind = res
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let status = res.status();
        let body = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .expect("body");
        (status, kind, String::from_utf8_lossy(&body).into_owned())
    }

    #[tokio::test]
    async fn server_error_page_for_browsers() {
        let (status, kind, body) = get("/s/abc", "text/html").await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert!(kind.starts_with("text/html"), "{kind}");
        assert!(
            body.contains(r#""status":500"#) && !body.contains("db down"),
            "{body}"
        );
    }

    #[tokio::test]
    async fn json_for_scripts_and_api() {
        let (status, kind, _) = get("/s/abc", "*/*").await;
        assert_eq!(
            (status, kind.as_str()),
            (StatusCode::INTERNAL_SERVER_ERROR, "application/json")
        );
        let (status, kind, _) = get("/api/shares", "text/html").await;
        assert_eq!(
            (status, kind.as_str()),
            (StatusCode::UNAUTHORIZED, "application/json")
        );
    }

    #[tokio::test]
    async fn not_found_and_rejections_as_pages() {
        let (status, _, body) = get("/nope", "text/html").await;
        assert!(status == StatusCode::NOT_FOUND && body.contains(r#""status":404"#));
        // axum's own rejections (here 405 with an empty body) also become a page.
        let (status, kind, body) = get("/logout", "text/html").await;
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
        assert!(
            kind.starts_with("text/html") && body.contains(r#""status":405"#),
            "{body}"
        );
    }
}
