//! Public share viewer: `/s/{slug}[/-/v/{n}][/note path]`, files, og image, history, diffs.

use std::collections::{BTreeSet, HashMap};

use askama::Template;
use axum::Router;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use render::Manifest;

use crate::db::{self, Share, Version, VersionFile};
use crate::page;
use crate::{AppState, Error, Result, render};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/s/{slug}", get(root))
        .route("/s/{slug}/{*rest}", get(rest))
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
    Path(slug): Path<String>,
    headers: HeaderMap,
) -> Result<Response> {
    serve(state, slug, String::new(), headers).await
}

async fn rest(
    state: State<AppState>,
    Path((slug, rest)): Path<(String, String)>,
    headers: HeaderMap,
) -> Result<Response> {
    serve(state, slug, rest, headers).await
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
    slug: String,
    rest: String,
    headers: HeaderMap,
) -> Result<Response> {
    let (number, target) = parse(&rest).ok_or_else(Error::not_found)?;
    match target {
        Target::History => return history(&state, &slug).await,
        Target::Diff(a, b) => return diff(&state, &slug, a, b).await,
        _ => {}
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
        Target::Note(_) if ctx.share.is_encrypted() => encrypted_page(&state, &ctx),
        Target::Note(path) => note_page(&state, &ctx, &path, file("og").await.is_ok()).await,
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

pub struct TreeItem {
    pub name: String,
    pub href: String,
    pub depth: usize,
    pub active: bool,
    pub folder: bool,
}

/// Flat, indented file tree of all notes in a folder share.
fn tree(m: &Manifest, base: &str, current: &str) -> Vec<TreeItem> {
    let mut paths: Vec<&str> = m.notes().map(|f| f.path.as_str()).collect();
    paths.sort_by_key(|p| p.to_lowercase());
    let mut items = Vec::new();
    let mut folders = BTreeSet::new();
    for p in paths {
        let parts: Vec<&str> = p.split('/').collect();
        for d in 1..parts.len() {
            let folder = parts[..d].join("/");
            if folders.insert(folder) {
                items.push(TreeItem {
                    name: parts[d - 1].into(),
                    href: String::new(),
                    depth: d - 1,
                    active: false,
                    folder: true,
                });
            }
        }
        let f = m.file(p).expect("listed note");
        items.push(TreeItem {
            name: parts[parts.len() - 1].trim_end_matches(".md").into(),
            href: render::note_url(m, base, f),
            depth: parts.len() - 1,
            active: p == current,
            folder: false,
        });
    }
    items
}

pub struct Og {
    pub title: String,
    pub description: String,
    pub url: String,
    pub image: Option<String>,
}

#[derive(Template)]
#[template(path = "note.html")]
struct NoteTpl<'a> {
    site: &'a str,
    og: Og,
    slug: &'a str,
    base: &'a str,
    content: String,
    tree: Vec<TreeItem>,
    version: &'a Version,
    pinned: bool,
    history: &'a str,
    encrypted: bool,
    /// Storage id of the shown note (plain shares; encrypted pages find it in the browser).
    note_id: String,
}

async fn note_page(state: &AppState, ctx: &Ctx, path: &str, has_og: bool) -> Result<Response> {
    let m = manifest(state, ctx.version.id).await?;
    let path = urlencoding::decode(path).map_err(Error::internal)?;
    let entry = m.note_by_slug(&path).ok_or_else(Error::not_found)?.clone();
    let notes = load_notes(state, ctx.version.id, &m, &entry.path).await?;
    let content = render::render_note(&m, &ctx.base, &entry.path, &|p| notes.get(p).cloned());
    let is_index = entry.path == m.index;
    let name = entry
        .path
        .rsplit('/')
        .next()
        .unwrap_or(&entry.path)
        .trim_end_matches(".md")
        .to_string();
    let cfg = &state.config;
    let title = if is_index {
        ctx.share.title.clone().unwrap_or(m.title.clone())
    } else {
        name
    };
    let description = match (&ctx.share.description, is_index) {
        (Some(d), true) => d.clone(),
        _ => render::excerpt(notes.get(&entry.path).map_or("", String::as_str), 200),
    };
    let og = Og {
        title,
        description,
        url: format!(
            "{}{}",
            cfg.public_url,
            render::note_url(&m, &format!("/s/{}", ctx.share.slug), &entry)
        ),
        image: has_og.then(|| format!("{}{}/-/og.png", cfg.public_url, ctx.base)),
    };
    let tree = if ctx.share.kind == "folder" {
        tree(&m, &ctx.base, &entry.path)
    } else {
        Vec::new()
    };
    page::render(NoteTpl {
        site: &cfg.site_name,
        og,
        slug: &ctx.share.slug,
        base: &ctx.base,
        content,
        tree,
        version: &ctx.version,
        pinned: ctx.pinned,
        history: &ctx.share.history_mode,
        encrypted: false,
        note_id: entry.id.clone(),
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

fn encrypted_page(state: &AppState, ctx: &Ctx) -> Result<Response> {
    page::render(NoteTpl {
        site: &state.config.site_name,
        og: encrypted_og(state, &ctx.share),
        slug: &ctx.share.slug,
        base: &ctx.base,
        content: String::new(),
        tree: Vec::new(),
        version: &ctx.version,
        pinned: ctx.pinned,
        history: &ctx.share.history_mode,
        encrypted: true,
        note_id: String::new(),
    })
}

#[derive(Template)]
#[template(path = "history.html")]
struct HistoryTpl<'a> {
    site: &'a str,
    og: Og,
    slug: &'a str,
    versions: Vec<Version>,
    diff: bool,
}

async fn history(state: &AppState, slug: &str) -> Result<Response> {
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
    page::render(HistoryTpl {
        site: &state.config.site_name,
        og,
        slug,
        versions,
        diff: share.history_mode == "diff",
    })
}

pub struct FileDiff {
    pub path: String,
    pub html: String,
}

#[derive(Template)]
#[template(path = "diff.html")]
struct DiffTpl<'a> {
    site: &'a str,
    og: Og,
    slug: &'a str,
    a: i64,
    b: i64,
    files: Vec<FileDiff>,
    encrypted: bool,
}

async fn diff(state: &AppState, slug: &str, a: i64, b: i64) -> Result<Response> {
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
    let mut files = Vec::new();
    let og = if share.is_encrypted() {
        encrypted_og(state, &share)
    } else {
        let (ma, mb) = (manifest(state, va.id).await?, manifest(state, vb.id).await?);
        let paths: BTreeSet<&str> = ma
            .notes()
            .chain(mb.notes())
            .map(|f| f.path.as_str())
            .collect();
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
        Og {
            title: format!(
                "Changes {a} → {b} · {}",
                share.title.clone().unwrap_or_else(|| slug.into())
            ),
            description: String::new(),
            url: format!("{}/s/{slug}/-/diff/{a}/{b}", state.config.public_url),
            image: None,
        }
    };
    page::render(DiffTpl {
        site: &state.config.site_name,
        og,
        slug,
        a,
        b,
        files,
        encrypted: share.is_encrypted(),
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
