//! The `SvelteKit` shell: one HTML page for every browser route, with og tags and page data.

use std::fmt::Write;
use std::sync::LazyLock;

use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use serde_json::{Value, json};
use sha2::Digest;

use crate::AppState;
use crate::db::User;

static SHELL: &str = include_str!(concat!(env!("OUT_DIR"), "/shell.html"));
const MARKER: &str = "<!--np:head-->";

/// CSP allowing exactly the inline scripts of the shell (theme and `SvelteKit` start-up).
static CSP: LazyLock<String> = LazyLock::new(|| {
    let mut hashes = String::new();
    let mut rest = SHELL;
    while let Some(i) = rest.find("<script") {
        let tag_end = rest[i..].find('>').map_or(rest.len(), |e| i + e + 1);
        let tag = &rest[i..tag_end];
        let close = rest[tag_end..]
            .find("</script>")
            .map_or(rest.len(), |e| tag_end + e);
        if !tag.contains(" src=") && !tag.contains("application/json") {
            let digest = sha2::Sha256::digest(&rest.as_bytes()[tag_end..close]);
            let hash = base64::engine::general_purpose::STANDARD.encode(digest);
            let _ = write!(hashes, " 'sha256-{hash}'");
        }
        rest = &rest[close..];
    }
    format!(
        "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'{hashes}; style-src 'self' 'unsafe-inline'; \
         img-src 'self' blob: data: https:; media-src 'self' blob: https:; font-src 'self' data:; \
         connect-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'"
    )
});

/// URL of the WASM renderer in the frontend build (empty without a build).
pub const WASM_URL: &str = env!("NP_WASM_URL");

/// Open Graph tags of a page.
pub struct Og {
    pub title: String,
    pub description: String,
    pub url: String,
    pub image: Option<String>,
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn meta(head: &mut String, attr: &str, key: &str, value: &str) {
    let _ = write!(head, "<meta {attr}=\"{key}\" content=\"{}\">", esc(value));
}

/// Head of a shell page: title, og tags and URLs to fetch while the app boots.
#[derive(Default)]
pub struct Head<'a> {
    pub title: &'a str,
    pub og: Option<&'a Og>,
    pub preload: &'a [&'a str],
}

/// The shell page with `<title>`, og tags and the data of the first page
/// (`<script type="application/json" id="np-data">`).
pub fn shell(
    state: &AppState,
    user: Option<&User>,
    status: StatusCode,
    title: &str,
    og: Option<&Og>,
    page: &Value,
) -> Response {
    let head = Head {
        title,
        og,
        preload: &[],
    };
    render_shell(
        &state.config.site_name,
        &state.config.og_brand,
        user,
        status,
        &head,
        page,
    )
}

/// Like [`shell`] for an OK page with a custom head (e.g. preloads).
pub fn shell_with(state: &AppState, user: Option<&User>, head: &Head, page: &Value) -> Response {
    render_shell(
        &state.config.site_name,
        &state.config.og_brand,
        user,
        StatusCode::OK,
        head,
        page,
    )
}

/// 500 page for when the app cannot start (no config), e.g. a broken Worker setup.
pub fn setup_error_page() -> Response {
    let page = json!({ "error": { "status": 500, "message": "" } });
    let head = Head {
        title: "Error 500",
        ..Head::default()
    };
    render_shell(
        "cofob share",
        "cfb shr",
        None,
        StatusCode::INTERNAL_SERVER_ERROR,
        &head,
        &page,
    )
}

fn render_shell(
    site: &str,
    og_brand: &str,
    user: Option<&User>,
    status: StatusCode,
    head_info: &Head,
    page: &Value,
) -> Response {
    let Head { title, og, preload } = *head_info;
    let full_title = if title.is_empty() {
        site.to_string()
    } else {
        format!("{title} · {site}")
    };
    let mut head = format!("<title>{}</title>", esc(&full_title));
    if let Some(og) = og {
        meta(&mut head, "name", "robots", "noindex, nofollow");
        meta(&mut head, "name", "description", &og.description);
        meta(&mut head, "property", "og:type", "article");
        meta(&mut head, "property", "og:site_name", site);
        meta(&mut head, "property", "og:title", &og.title);
        meta(&mut head, "property", "og:description", &og.description);
        meta(&mut head, "property", "og:url", &og.url);
        if let Some(image) = &og.image {
            meta(&mut head, "property", "og:image", image);
            meta(&mut head, "property", "og:image:width", "1200");
            meta(&mut head, "property", "og:image:height", "630");
            meta(&mut head, "name", "twitter:card", "summary_large_image");
        } else {
            meta(&mut head, "name", "twitter:card", "summary");
        }
    }
    for url in preload.iter().filter(|u| !u.is_empty()) {
        let _ = write!(
            head,
            "<link rel=\"preload\" href=\"{}\" as=\"fetch\" crossorigin>",
            esc(url)
        );
    }
    let data = json!({
        "site": site,
        "ogBrand": og_brand,
        "user": user.map(|u| json!({ "name": u.name })),
        "page": page,
    });
    // `<` is escaped so the JSON cannot close the script element.
    let data = data.to_string().replace('<', "\\u003c");
    let _ = write!(
        head,
        "<script type=\"application/json\" id=\"np-data\">{data}</script>"
    );
    let html = SHELL.replacen(MARKER, &head, 1);
    (
        status,
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CONTENT_SECURITY_POLICY, CSP.as_str()),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::REFERRER_POLICY, "same-origin"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        html,
    )
        .into_response()
}

/// Error page: the shell with an error the frontend renders. Server errors carry no details.
pub fn error_page(state: &AppState, status: StatusCode, detail: &str) -> Response {
    let message = if status.is_server_error() { "" } else { detail };
    let page = json!({ "error": { "status": status.as_u16(), "message": message } });
    shell(
        state,
        None,
        status,
        &format!("Error {}", status.as_u16()),
        None,
        &page,
    )
}

/// Turn error responses (JSON from handlers, plain text from axum rejections) into the error
/// page for browser navigation. API calls and fetches by scripts keep the original response.
pub async fn html_errors(
    axum::extract::State(state): axum::extract::State<AppState>,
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
    let detail = serde_json::from_slice::<Value>(&body)
        .ok()
        .and_then(|v| v["error"].as_str().map(String::from))
        .unwrap_or_else(|| String::from_utf8_lossy(&body).chars().take(300).collect());
    error_page(&state, status, detail.trim())
}
