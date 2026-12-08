//! Public share viewer: `/s/{slug}[/-/v/{n}][/note path]`, files, og image, history, diffs.

use std::collections::{BTreeSet, HashMap};

use axum::Json;
use axum::Router;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use render::Manifest;
use serde::Serialize;
use serde_json::{Value, json};

use crate::auth::MaybeUser;
use crate::db::{self, Share, Version, VersionFile};
use crate::page::{self, Og};
use crate::{AppState, Error, Result, render};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/s/{slug}", get(root))
        .route("/s/{slug}/{*rest}", get(rest))
        .route("/api/view/{slug}", get(api_root))
        .route("/api/view/{slug}/{*rest}", get(api_rest))
}

#[derive(Debug, PartialEq)]
enum Target {
    Note(String),
    File(String),
    Og,
    Manifest,
    History,
    Diff(i64, i64),
}

/// Split the URL tail into an optional version and a target. Service paths live under `-/`.
fn parse(rest: &str) -> Option<(Option<i64>, Target)> {
    let (version, rest) = match rest.strip_prefix("-/v/") {
        Some(r) => {
            let (n, tail) = r.split_once('/').unwrap_or((r, ""));
            (Some(n.parse().ok()?), tail)
        }
        None => (None, rest),
    };
    let target = match rest.strip_prefix("-/") {
        None => Target::Note(rest.trim_end_matches('/').to_string()),
        Some(svc) if svc.starts_with("f/") => Target::File(svc[2..].to_string()),
        Some(svc) => match svc.split('/').collect::<Vec<_>>().as_slice() {
            ["og.png"] => Target::Og,
            ["manifest"] => Target::Manifest,
            ["history"] if version.is_none() => Target::History,
            ["diff", a, b] if version.is_none() => Target::Diff(a.parse().ok()?, b.parse().ok()?),
            _ => return None,
        },
    };
    Some((version, target))
}

async fn root(
    state: State<AppState>,
    user: MaybeUser,
    Path(slug): Path<String>,
    headers: HeaderMap,
) -> Result<Response> {
    serve(state, user, slug, String::new(), headers).await
}

async fn rest(
    state: State<AppState>,
    user: MaybeUser,
    Path((slug, rest)): Path<(String, String)>,
    headers: HeaderMap,
) -> Result<Response> {
    serve(state, user, slug, rest, headers).await
}

/// Page data for in-app navigation (same data the shell embeds on first load).
async fn api_root(State(state): State<AppState>, Path(slug): Path<String>) -> Result<Json<Value>> {
    Ok(Json(view(&state, &slug, "").await?.data))
}

async fn api_rest(
    State(state): State<AppState>,
    Path((slug, rest)): Path<(String, String)>,
) -> Result<Json<Value>> {
    Ok(Json(view(&state, &slug, &rest).await?.data))
}

/// The page view for a URL tail; files are not pages.
async fn view(state: &AppState, slug: &str, rest: &str) -> Result<View> {
    match parse(rest).ok_or_else(Error::not_found)? {
        (_, Target::History) => history_view(state, slug).await,
        (_, Target::Diff(a, b)) => diff_view(state, slug, a, b).await,
        (number, Target::Note(path)) => {
            let ctx = load(state, slug, number).await?;
            note_view(state, &ctx, &path).await
        }
        _ => Err(Error::not_found()),
    }
}

struct Ctx {
    share: Share,
    version: Version,
    /// Viewing a pinned (non-latest) version.
    pinned: bool,
    base: String,
}

async fn load(state: &AppState, slug: &str, number: Option<i64>) -> Result<Ctx> {
    let share = db::share_by_slug(&*state.db, slug)
        .await?
        .ok_or_else(Error::not_found)?;
    let latest = share.latest.ok_or_else(Error::not_found)?;
    let n = number.unwrap_or(latest);
    if n != latest && share.history_mode == "none" {
        return Err(Error::not_found());
    }
    let version = db::version(&*state.db, share.id, n)
        .await?
        .ok_or_else(Error::not_found)?;
    let base = match number {
        Some(n) => format!("/s/{slug}/-/v/{n}"),
        None => format!("/s/{slug}"),
    };
    Ok(Ctx {
        pinned: number.is_some(),
        share,
        version,
        base,
    })
}

async fn serve(
    State(state): State<AppState>,
    MaybeUser(user): MaybeUser,
    slug: String,
    rest: String,
    headers: HeaderMap,
) -> Result<Response> {
    let (number, target) = parse(&rest).ok_or_else(Error::not_found)?;
    if matches!(target, Target::Note(_) | Target::History | Target::Diff(..)) {
        let v = view(&state, &slug, &rest).await?;
        // Encrypted notes need the manifest and the WASM renderer: fetch them during boot.
        if v.data["view"] == "note" && v.data["share"]["encrypted"] == true {
            let manifest = format!("{}/-/manifest", v.data["base"].as_str().unwrap_or_default());
            let preload = [manifest.as_str(), page::WASM_URL];
            let head = page::Head {
                title: &v.title,
                og: Some(&v.og),
                preload: &preload,
            };
            return Ok(page::shell_with(&state, user.as_ref(), &head, &v.data));
        }
        return Ok(page::shell(
            &state,
            user.as_ref(),
            StatusCode::OK,
            &v.title,
            Some(&v.og),
            &v.data,
        ));
    }
    let ctx = load(&state, &slug, number).await?;
    let file = |role| role_file(&state, ctx.version.id, role);
    match target {
        Target::File(id) => {
            let f = db::version_file(&*state.db, ctx.version.id, &id)
                .await?
                .ok_or_else(Error::not_found)?;
            if !matches!(f.role.as_str(), "md" | "asset") {
                return Err(Error::not_found());
            }
            send_file(&state, &f, ctx.pinned, ctx.share.is_encrypted(), &headers).await
        }
        Target::Og => send_file(&state, &file("og").await?, ctx.pinned, false, &headers).await,
        Target::Manifest => {
            send_file(&state, &file("manifest").await?, ctx.pinned, true, &headers).await
        }
        _ => Err(Error::not_found()),
    }
}

async fn role_file(state: &AppState, version_id: i64, role: &str) -> Result<VersionFile> {
    db::version_file_by_role(&*state.db, version_id, role)
        .await?
        .ok_or_else(Error::not_found)
}

fn parse_range(headers: &HeaderMap) -> Option<(u64, Option<u64>)> {
    let v = headers
        .get(header::RANGE)?
        .to_str()
        .ok()?
        .strip_prefix("bytes=")?;
    let (a, b) = v.split_once('-')?;
    let start: u64 = a.parse().ok()?;
    let end: Option<u64> = if b.is_empty() {
        None
    } else {
        Some(b.parse().ok()?)
    };
    if end.is_some_and(|e| e < start) {
        return None;
    }
    Some((start, end.map(|e| e - start + 1)))
}

async fn send_file(
    state: &AppState,
    f: &VersionFile,
    pinned: bool,
    opaque: bool,
    headers: &HeaderMap,
) -> Result<Response> {
    let etag = format!("\"{}\"", f.sha256);
    if headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        == Some(etag.as_str())
    {
        return Ok(StatusCode::NOT_MODIFIED.into_response());
    }
    let range = parse_range(headers);
    let blob = state
        .blobs
        .get(&crate::api::blob_key(&f.sha256), range)
        .await?
        .ok_or_else(Error::not_found)?;
    let mime = if opaque {
        "application/octet-stream"
    } else {
        f.mime.as_str()
    };
    let inline = !opaque
        && [
            "image/",
            "video/",
            "audio/",
            "application/pdf",
            "text/plain",
        ]
        .iter()
        .any(|p| mime.starts_with(p));
    let name = f.path.rsplit('/').next().unwrap_or("file").replace('"', "");
    let disposition = if inline {
        "inline".to_string()
    } else {
        format!(
            "attachment; filename=\"{name}\"; filename*=UTF-8''{}",
            urlencoding::encode(&name)
        )
    };
    let cache = if pinned {
        "public, max-age=31536000, immutable"
    } else {
        "public, max-age=60"
    };
    let len = blob.bytes.len() as u64;
    let mut res = (
        [
            (header::CONTENT_TYPE, mime.to_string()),
            (header::CONTENT_DISPOSITION, disposition),
            (header::CACHE_CONTROL, cache.to_string()),
            (header::ETAG, etag),
            (header::ACCEPT_RANGES, "bytes".to_string()),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
            (header::CONTENT_SECURITY_POLICY, "sandbox; default-src 'none'; img-src 'self'; media-src 'self'; style-src 'unsafe-inline'".to_string()),
        ],
        blob.bytes,
    )
        .into_response();
    if range.is_some() {
        *res.status_mut() = StatusCode::PARTIAL_CONTENT;
        let end = blob.offset + len.saturating_sub(1);
        let value = format!("bytes {}-{end}/{}", blob.offset, blob.size);
        res.headers_mut().insert(
            header::CONTENT_RANGE,
            value.parse().map_err(Error::internal)?,
        );
    }
    Ok(res)
}

async fn blob_text(state: &AppState, f: &VersionFile) -> Result<String> {
    let blob = state
        .blobs
        .get(&crate::api::blob_key(&f.sha256), None)
        .await?
        .ok_or_else(|| Error::internal(format!("missing blob {}", f.sha256)))?;
    String::from_utf8(blob.bytes.to_vec()).map_err(Error::internal)
}

async fn manifest(state: &AppState, version_id: i64) -> Result<Manifest> {
    let f = db::version_file_by_role(&*state.db, version_id, "manifest")
        .await?
        .ok_or_else(Error::not_found)?;
    serde_json::from_str(&blob_text(state, &f).await?).map_err(Error::internal)
}

/// Load a note and the notes it transcludes (up to 3 levels).
async fn load_notes(
    state: &AppState,
    version_id: i64,
    m: &Manifest,
    path: &str,
) -> Result<HashMap<String, String>> {
    let mut notes = HashMap::new();
    let mut queue = vec![path.to_string()];
    for _ in 0..4 {
        let mut next = Vec::new();
        for p in queue.drain(..) {
            if notes.contains_key(&p) {
                continue;
            }
            let Some(entry) = m.file(&p) else { continue };
            let Some(f) = db::version_file(&*state.db, version_id, &entry.id).await? else {
                continue;
            };
            let md = blob_text(state, &f).await?;
            next.extend(render::note_deps(m, &p, &md));
            notes.insert(p, md);
        }
        queue = next;
    }
    Ok(notes)
}

/// One entry of the flat, indented file tree of a folder share.
#[derive(Serialize)]
pub struct TreeItem {
    pub name: String,
    pub href: String,
    pub depth: usize,
    pub folder: bool,
}

/// File tree of all notes in a folder share.
fn tree(m: &Manifest, base: &str) -> Vec<TreeItem> {
    let mut paths: Vec<&str> = m.notes().map(|f| f.path.as_str()).collect();
    paths.sort_by_key(|p| p.to_lowercase());
    let mut items = Vec::new();
    let mut folders = BTreeSet::new();
    for p in paths {
        let parts: Vec<&str> = p.split('/').collect();
        for d in 1..parts.len() {
            if folders.insert(parts[..d].join("/")) {
                items.push(TreeItem {
                    name: parts[d - 1].into(),
                    href: String::new(),
                    depth: d - 1,
                    folder: true,
                });
            }
        }
        let f = m.file(p).expect("listed note");
        items.push(TreeItem {
            name: parts[parts.len() - 1].trim_end_matches(".md").into(),
            href: render::note_url(m, base, f),
            depth: parts.len() - 1,
            folder: false,
        });
    }
    items
}

/// A viewer page: head tags for the shell and the data the frontend renders.
pub struct View {
    pub title: String,
    pub og: Og,
    pub data: Value,
}

fn share_json(share: &Share) -> Value {
    json!({
        "slug": share.slug,
        "kind": share.kind,
        "encrypted": share.is_encrypted(),
        "history_mode": share.history_mode,
        "title": share.title,
    })
}

fn encrypted_og(state: &AppState, share: &Share) -> Og {
    Og {
        title: "Encrypted note".into(),
        description: "This note is end-to-end encrypted. Open the full link to read it.".into(),
        url: format!("{}/s/{}", state.config.public_url, share.slug),
        image: None,
    }
}

async fn note_view(state: &AppState, ctx: &Ctx, path: &str) -> Result<View> {
    let mut data = json!({
        "view": "note",
        "share": share_json(&ctx.share),
        "version": ctx.version,
        "pinned": ctx.pinned,
        "base": ctx.base,
        "note": null,
        "tree": [],
    });
    if ctx.share.is_encrypted() {
        return Ok(View {
            title: "Encrypted note".into(),
            og: encrypted_og(state, &ctx.share),
            data,
        });
    }
    let m = manifest(state, ctx.version.id).await?;
    data["share"]["title"] = json!(ctx.share.title.as_ref().unwrap_or(&m.title));
    let path = urlencoding::decode(path).map_err(Error::internal)?;
    let entry = m.note_by_slug(&path).ok_or_else(Error::not_found)?.clone();
    let notes = load_notes(state, ctx.version.id, &m, &entry.path).await?;
    let html = render::render_note(&m, &ctx.base, &entry.path, &|p| notes.get(p).cloned());
    let is_index = entry.path == m.index;
    let title = if is_index {
        ctx.share.title.clone().unwrap_or(m.title.clone())
    } else {
        let name = entry.path.rsplit('/').next().unwrap_or(&entry.path);
        name.trim_end_matches(".md").to_string()
    };
    let description = match (&ctx.share.description, is_index) {
        (Some(d), true) => d.clone(),
        _ => render::excerpt(notes.get(&entry.path).map_or("", String::as_str), 200),
    };
    let cfg = &state.config;
    let has_og = role_file(state, ctx.version.id, "og").await.is_ok();
    let og = Og {
        title: title.clone(),
        description,
        url: format!(
            "{}{}",
            cfg.public_url,
            render::note_url(&m, &format!("/s/{}", ctx.share.slug), &entry)
        ),
        image: has_og.then(|| format!("{}{}/-/og.png", cfg.public_url, ctx.base)),
    };
    data["note"] = json!({ "id": entry.id, "path": entry.path, "title": title, "html": html });
    if ctx.share.kind == "folder" {
        data["tree"] = json!(tree(&m, &ctx.base));
    }
    Ok(View { title, og, data })
}

async fn history_view(state: &AppState, slug: &str) -> Result<View> {
    let share = db::share_by_slug(&*state.db, slug)
        .await?
        .ok_or_else(Error::not_found)?;
    if share.history_mode == "none" {
        return Err(Error::not_found());
    }
    let versions = db::list_versions(&*state.db, share.id).await?;
    let og = if share.is_encrypted() {
        encrypted_og(state, &share)
    } else {
        Og {
            title: format!(
                "History · {}",
                share.title.clone().unwrap_or_else(|| slug.into())
            ),
            description: String::new(),
            url: format!("{}/s/{slug}/-/history", state.config.public_url),
            image: None,
        }
    };
    Ok(View {
        title: og.title.clone(),
        og,
        data: json!({ "view": "history", "share": share_json(&share), "versions": versions }),
    })
}

#[derive(Serialize)]
pub struct FileDiff {
    pub path: String,
    pub html: String,
}

async fn diff_view(state: &AppState, slug: &str, a: i64, b: i64) -> Result<View> {
    let share = db::share_by_slug(&*state.db, slug)
        .await?
        .ok_or_else(Error::not_found)?;
    if share.history_mode != "diff" {
        return Err(Error::not_found());
    }
    let va = db::version(&*state.db, share.id, a)
        .await?
        .ok_or_else(Error::not_found)?;
    let vb = db::version(&*state.db, share.id, b)
        .await?
        .ok_or_else(Error::not_found)?;
    let mut data =
        json!({ "view": "diff", "share": share_json(&share), "a": a, "b": b, "files": null });
    if share.is_encrypted() {
        return Ok(View {
            title: "Encrypted note".into(),
            og: encrypted_og(state, &share),
            data,
        });
    }
    let (ma, mb) = (manifest(state, va.id).await?, manifest(state, vb.id).await?);
    let paths: BTreeSet<&str> = ma
        .notes()
        .chain(mb.notes())
        .map(|f| f.path.as_str())
        .collect();
    let mut files = Vec::new();
    for p in paths {
        let text = |m: &Manifest, vid: i64| {
            let id = m.file(p).map(|f| f.id.clone());
            async move {
                match id {
                    Some(id) => match db::version_file(&*state.db, vid, &id).await? {
                        Some(f) => blob_text(state, &f).await,
                        None => Ok(String::new()),
                    },
                    None => Ok(String::new()),
                }
            }
        };
        let (ta, tb) = (text(&ma, va.id).await?, text(&mb, vb.id).await?);
        if ta != tb {
            files.push(FileDiff {
                path: p.to_string(),
                html: render::diff_html(&ta, &tb),
            });
        }
    }
    data["files"] = json!(files);
    let title = format!(
        "Changes {a} → {b} · {}",
        share.title.clone().unwrap_or_else(|| slug.into())
    );
    Ok(View {
        og: Og {
            title: title.clone(),
            description: String::new(),
            url: format!("{}/s/{slug}/-/diff/{a}/{b}", state.config.public_url),
            image: None,
        },
        title,
        data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_targets() {
        assert_eq!(parse(""), Some((None, Target::Note(String::new()))));
        assert_eq!(
            parse("Folder/Note"),
            Some((None, Target::Note("Folder/Note".into())))
        );
        assert_eq!(
            parse("-/v/3/Folder/Note"),
            Some((Some(3), Target::Note("Folder/Note".into())))
        );
        assert_eq!(parse("-/v/3"), Some((Some(3), Target::Note(String::new()))));
        assert_eq!(
            parse("-/f/a/b.png"),
            Some((None, Target::File("a/b.png".into())))
        );
        assert_eq!(
            parse("-/v/2/-/f/x"),
            Some((Some(2), Target::File("x".into())))
        );
        assert_eq!(parse("-/og.png"), Some((None, Target::Og)));
        assert_eq!(parse("-/history"), Some((None, Target::History)));
        assert_eq!(parse("-/diff/1/2"), Some((None, Target::Diff(1, 2))));
        assert_eq!(parse("-/v/x"), None);
        assert_eq!(parse("-/nope"), None);
    }
}
