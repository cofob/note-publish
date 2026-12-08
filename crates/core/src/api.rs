//! JSON API used by the Obsidian plugin (Bearer auth).

use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::auth::ApiUser;
use crate::db::{self, Share, VersionFile};
use crate::{AppState, Error, Result, random_token, sha256_hex};

pub fn routes(max_upload: usize) -> Router<AppState> {
    Router::new()
        .route("/api/me", get(me))
        .route("/api/tokens", get(tokens).post(create_token))
        .route("/api/tokens/{id}", axum::routing::delete(delete_token))
        .route("/api/shares", get(list).post(create))
        .route("/api/shares/{id}", get(show).patch(update).delete(remove))
        .route("/api/shares/{id}/versions", get(versions).post(commit))
        .route("/api/shares/{id}/versions/prepare", post(prepare))
        .route("/api/shares/{id}/versions/{n}/files", get(version_files))
        .route(
            "/api/shares/{id}/versions/{n}",
            axum::routing::delete(remove_version),
        )
        .route(
            "/api/blobs/{hash}",
            put(upload).layer(DefaultBodyLimit::max(max_upload)),
        )
}

pub fn valid_slug(s: &str) -> bool {
    (3..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn valid_history(h: &str) -> bool {
    matches!(h, "none" | "list" | "diff")
}

fn share_json(state: &AppState, s: &Share) -> Value {
    let mut v = serde_json::to_value(s).unwrap_or_default();
    v["url"] = json!(format!("{}/s/{}", state.config.public_url, s.slug));
    v
}

async fn me(ApiUser(user): ApiUser) -> Json<Value> {
    Json(json!({ "id": user.id, "name": user.name, "email": user.email }))
}

async fn list(State(state): State<AppState>, ApiUser(user): ApiUser) -> Result<Json<Vec<Value>>> {
    let shares = db::list_shares(&*state.db, user.id).await?;
    Ok(Json(shares.iter().map(|s| share_json(&state, s)).collect()))
}

#[derive(Deserialize)]
struct CreateShare {
    kind: String,
    #[serde(default)]
    encrypted: bool,
    history_mode: Option<String>,
    slug: Option<String>,
}

async fn create(
    State(state): State<AppState>,
    ApiUser(user): ApiUser,
    Json(b): Json<CreateShare>,
) -> Result<Json<Value>> {
    if !matches!(b.kind.as_str(), "note" | "folder") {
        return Err(Error::bad_request("kind must be note or folder"));
    }
    let history = b.history_mode.unwrap_or_else(|| "none".into());
    if !valid_history(&history) {
        return Err(Error::bad_request("invalid history_mode"));
    }
    let slug = b.slug.unwrap_or_else(|| random_token(8));
    if !valid_slug(&slug) {
        return Err(Error::bad_request(
            "slug must be 3-64 chars of [A-Za-z0-9_-]",
        ));
    }
    let s = db::create_share(&*state.db, user.id, &slug, &b.kind, b.encrypted, &history).await?;
    Ok(Json(share_json(&state, &s)))
}

async fn show(
    State(state): State<AppState>,
    ApiUser(user): ApiUser,
    Path(id): Path<i64>,
) -> Result<Json<Value>> {
    Ok(Json(share_json(
        &state,
        &db::own_share(&*state.db, user.id, id).await?,
    )))
}

#[derive(Deserialize)]
struct UpdateShare {
    slug: Option<String>,
    history_mode: Option<String>,
    title: Option<String>,
    description: Option<String>,
}

async fn update(
    State(state): State<AppState>,
    ApiUser(user): ApiUser,
    Path(id): Path<i64>,
    Json(b): Json<UpdateShare>,
) -> Result<Json<Value>> {
    let s = db::own_share(&*state.db, user.id, id).await?;
    let slug = b.slug.unwrap_or(s.slug);
    let history = b.history_mode.unwrap_or(s.history_mode);
    if !valid_slug(&slug) || !valid_history(&history) {
        return Err(Error::bad_request("invalid slug or history_mode"));
    }
    let title = b.title.or(s.title);
    let description = b.description.or(s.description);
    db::update_share(
        &*state.db,
        id,
        &slug,
        &history,
        title.as_deref(),
        description.as_deref(),
    )
    .await?;
    Ok(Json(share_json(
        &state,
        &db::own_share(&*state.db, user.id, id).await?,
    )))
}

async fn remove(
    State(state): State<AppState>,
    ApiUser(user): ApiUser,
    Path(id): Path<i64>,
) -> Result<StatusCode> {
    db::own_share(&*state.db, user.id, id).await?;
    db::delete_share(&*state.db, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn versions(
    State(state): State<AppState>,
    ApiUser(user): ApiUser,
    Path(id): Path<i64>,
) -> Result<Json<Value>> {
    db::own_share(&*state.db, user.id, id).await?;
    Ok(Json(json!(db::list_versions(&*state.db, id).await?)))
}

#[derive(Deserialize)]
struct VersionBody {
    files: Vec<VersionFile>,
    message: Option<String>,
    title: Option<String>,
    description: Option<String>,
}

fn validate_files(files: &[VersionFile]) -> Result<()> {
    if files.iter().filter(|f| f.role == "manifest").count() != 1 {
        return Err(Error::bad_request("exactly one manifest file is required"));
    }
    for f in files {
        let bad_path = f.path.is_empty()
            || f.path.starts_with('/')
            || f.path
                .split('/')
                .any(|p| p.is_empty() || p == "." || p == "..");
        if bad_path
            || !matches!(f.role.as_str(), "md" | "asset" | "og" | "manifest")
            || f.sha256.len() != 64
        {
            return Err(Error::bad_request(format!("invalid file entry {}", f.path)));
        }
    }
    Ok(())
}

async fn prepare(
    State(state): State<AppState>,
    ApiUser(user): ApiUser,
    Path(id): Path<i64>,
    Json(b): Json<VersionBody>,
) -> Result<Json<Value>> {
    db::own_share(&*state.db, user.id, id).await?;
    validate_files(&b.files)?;
    let mut missing = Vec::new();
    for f in &b.files {
        if !db::blob_exists(&*state.db, &f.sha256).await? && !missing.contains(&f.sha256) {
            missing.push(f.sha256.clone());
        }
    }
    Ok(Json(json!({ "missing": missing })))
}

async fn commit(
    State(state): State<AppState>,
    ApiUser(user): ApiUser,
    Path(id): Path<i64>,
    Json(b): Json<VersionBody>,
) -> Result<Json<Value>> {
    let s = db::own_share(&*state.db, user.id, id).await?;
    validate_files(&b.files)?;
    for f in &b.files {
        if !db::blob_exists(&*state.db, &f.sha256).await? {
            return Err(Error::bad_request(format!(
                "blob {} is not uploaded",
                f.sha256
            )));
        }
    }
    let number = db::create_version(&*state.db, id, b.message.as_deref(), &b.files).await?;
    if !s.is_encrypted() && (b.title.is_some() || b.description.is_some()) {
        db::update_share(
            &*state.db,
            id,
            &s.slug,
            &s.history_mode,
            b.title.as_deref(),
            b.description.as_deref(),
        )
        .await?;
    }
    Ok(Json(
        json!({ "number": number, "url": format!("{}/s/{}", state.config.public_url, s.slug) }),
    ))
}

async fn version_files(
    State(state): State<AppState>,
    ApiUser(user): ApiUser,
    Path((id, n)): Path<(i64, i64)>,
) -> Result<Json<Vec<VersionFile>>> {
    db::own_share(&*state.db, user.id, id).await?;
    let v = db::version(&*state.db, id, n)
        .await?
        .ok_or_else(Error::not_found)?;
    Ok(Json(db::version_files(&*state.db, v.id).await?))
}

async fn remove_version(
    State(state): State<AppState>,
    ApiUser(user): ApiUser,
    Path((id, n)): Path<(i64, i64)>,
) -> Result<StatusCode> {
    db::own_share(&*state.db, user.id, id).await?;
    let v = db::version(&*state.db, id, n)
        .await?
        .ok_or_else(Error::not_found)?;
    db::delete_version(&*state.db, v.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub fn blob_key(hash: &str) -> String {
    format!("blobs/{hash}")
}

async fn upload(
    State(state): State<AppState>,
    ApiUser(_): ApiUser,
    Path(hash): Path<String>,
    body: Bytes,
) -> Result<StatusCode> {
    if sha256_hex(&body) != hash {
        return Err(Error::bad_request("sha256 mismatch"));
    }
    if !db::blob_exists(&*state.db, &hash).await? {
        state.blobs.put(&blob_key(&hash), body.clone()).await?;
        let size = i64::try_from(body.len()).map_err(Error::internal)?;
        db::insert_blob(&*state.db, &hash, size).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn tokens(State(state): State<AppState>, ApiUser(user): ApiUser) -> Result<Json<Value>> {
    Ok(Json(json!(db::list_tokens(&*state.db, user.id).await?)))
}

#[derive(Deserialize)]
struct NewToken {
    name: String,
}

/// Create an API token; the secret is returned once.
async fn create_token(
    State(state): State<AppState>,
    ApiUser(user): ApiUser,
    Json(b): Json<NewToken>,
) -> Result<Json<Value>> {
    let name = b.name.trim();
    let token =
        crate::auth::new_api_token(&state, &user, if name.is_empty() { "token" } else { name })
            .await?;
    Ok(Json(json!({ "token": token })))
}

async fn delete_token(
    State(state): State<AppState>,
    ApiUser(user): ApiUser,
    Path(id): Path<i64>,
) -> Result<StatusCode> {
    db::delete_token(&*state.db, user.id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}
