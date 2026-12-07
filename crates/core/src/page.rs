//! HTML response helpers: security headers and the pre-paint theme script.

use std::sync::LazyLock;

use axum::http::header;
use axum::response::{IntoResponse, Response};
use base64::Engine;

use crate::{Error, Result};

/// Applies the saved theme before first paint (same key as the design system: `cf-theme`).
pub const THEME_JS: &str = r#"(()=>{try{var p=localStorage.getItem("cf-theme")||"system",d=p==="dark"||(p==="system"&&matchMedia("(prefers-color-scheme: dark)").matches),r=document.documentElement;r.dataset.theme=d?"dark":"light";r.dataset.themePreference=p;r.style.colorScheme=d?"dark":"light"}catch(e){}})()"#;

static CSP: LazyLock<String> = LazyLock::new(|| {
    use sha2::Digest;
    let hash =
        base64::engine::general_purpose::STANDARD.encode(sha2::Sha256::digest(THEME_JS.as_bytes()));
    format!(
        "default-src 'self'; script-src 'self' 'wasm-unsafe-eval' 'sha256-{hash}'; style-src 'self' 'unsafe-inline'; \
         img-src 'self' blob: data: https:; media-src 'self' blob: https:; font-src 'self' data:; \
         connect-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'"
    )
});

/// Render an askama template into an HTML response with security headers.
pub fn render(tpl: impl askama::Template) -> Result<Response> {
    let html = tpl.render().map_err(Error::internal)?;
    Ok((
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CONTENT_SECURITY_POLICY, CSP.as_str()),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::REFERRER_POLICY, "same-origin"),
        ],
        html,
    )
        .into_response())
}

/// Format unix seconds as a UTC date. Generic over `Borrow` because askama passes references.
pub fn date(ts: impl std::borrow::Borrow<i64>) -> String {
    // Civil date from unix seconds (UTC), no time crate needed.
    let ts = *ts.borrow();
    let days = ts.div_euclid(86400);
    let secs = ts.rem_euclid(86400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02} UTC",
        secs / 3600,
        secs % 3600 / 60
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn date() {
        assert_eq!(super::date(0), "1970-01-01 00:00 UTC");
        assert_eq!(super::date(1_800_000_000), "2027-01-15 08:00 UTC");
    }
}

#[derive(askama::Template)]
#[template(path = "error.html")]
struct ErrorTpl<'a> {
    site: &'a str,
    status: u16,
    title: &'a str,
    message: &'a str,
}

/// Error page in the site layout. Server errors get a generic text, not internal details.
pub fn error_page(site: &str, status: axum::http::StatusCode, detail: &str) -> Response {
    let (title, message) = match status.as_u16() {
        404 => (
            "Page not found",
            "This page does not exist or the share was removed.",
        ),
        401 => ("Sign in required", "Log in to continue."),
        403 => ("Access denied", detail),
        413 => (
            "File is too large",
            "The upload is larger than the server accepts.",
        ),
        400..=499 => ("Something is wrong with the request", detail),
        _ => (
            "Something went wrong",
            "The server could not handle this request. Try again later.",
        ),
    };
    let tpl = ErrorTpl {
        site,
        status: status.as_u16(),
        title,
        message,
    };
    match render(tpl) {
        Ok(mut page) => {
            *page.status_mut() = status;
            page
        }
        Err(_) => (status, title.to_string()).into_response(),
    }
}

/// Turn error responses (JSON from handlers, plain text from axum rejections) into an error
/// page for browser navigation. API calls and fetches by scripts keep the original response.
pub async fn html_errors(
    axum::extract::State(state): axum::extract::State<crate::AppState>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let wants_html = !req.uri().path().starts_with("/api/")
        && req
            .headers()
            .get(header::ACCEPT)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.contains("text/html"));
    let res = next.run(req).await;
    let status = res.status();
    let is_html = res
        .headers()
        .get(header::CONTENT_TYPE)
        .is_some_and(|v| v.as_bytes().starts_with(b"text/html"));
    if !wants_html || is_html || !(status.is_client_error() || status.is_server_error()) {
        return res;
    }
    let body = axum::body::to_bytes(res.into_body(), 64 * 1024)
        .await
        .unwrap_or_default();
    let detail = serde_json::from_slice::<serde_json::Value>(&body)
        .ok()
        .and_then(|v| v["error"].as_str().map(String::from))
        .unwrap_or_else(|| String::from_utf8_lossy(&body).chars().take(300).collect());
    error_page(&state.config.site_name, status, detail.trim())
}
