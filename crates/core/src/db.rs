//! Typed queries over the `Sql` trait. All SQL lives here.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::{Error, Param, Result, Sql, now};

async fn all<T: DeserializeOwned>(db: &dyn Sql, sql: &str, params: Vec<Param>) -> Result<Vec<T>> {
    db.query(sql, params)
        .await?
        .into_iter()
        .map(|row| serde_json::from_value(row).map_err(Error::internal))
        .collect()
}

async fn one<T: DeserializeOwned>(
    db: &dyn Sql,
    sql: &str,
    params: Vec<Param>,
) -> Result<Option<T>> {
    Ok(all(db, sql, params).await?.into_iter().next())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct User {
    pub id: i64,
    pub sub: String,
    pub name: String,
    pub email: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Share {
    pub id: i64,
    pub user_id: i64,
    pub slug: String,
    pub kind: String,
    pub encrypted: i64,
    pub history_mode: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(default)]
    pub latest: Option<i64>,
}

impl Share {
    pub fn is_encrypted(&self) -> bool {
        self.encrypted != 0
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Version {
    pub id: i64,
    pub number: i64,
    pub message: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionFile {
    pub path: String,
    #[serde(alias = "blob_hash")]
    pub sha256: String,
    pub size: i64,
    pub mime: String,
    pub role: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiToken {
    pub id: i64,
    pub name: String,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OidcState {
    pub pkce_verifier: String,
    pub nonce: String,
    pub return_to: String,
}

// --- users, sessions, tokens -------------------------------------------------

pub async fn upsert_user(db: &dyn Sql, sub: &str, name: &str, email: Option<&str>) -> Result<User> {
    db.execute(
        "INSERT INTO users (sub, name, email, created_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(sub) DO UPDATE SET name = excluded.name, email = excluded.email",
        vec![sub.into(), name.into(), email.into(), now().into()],
    )
    .await?;
    one(
        db,
        "SELECT id, sub, name, email FROM users WHERE sub = ?1",
        vec![sub.into()],
    )
    .await?
    .ok_or_else(|| Error::internal("user upsert failed"))
}

pub async fn create_session(db: &dyn Sql, token_hash: &str, user_id: i64, ttl: i64) -> Result<()> {
    db.execute(
        "INSERT INTO sessions (token_hash, user_id, expires_at) VALUES (?1, ?2, ?3)",
        vec![token_hash.into(), user_id.into(), (now() + ttl).into()],
    )
    .await
    .map(drop)
}

pub async fn session_user(db: &dyn Sql, token_hash: &str) -> Result<Option<User>> {
    one(
        db,
        "SELECT u.id, u.sub, u.name, u.email FROM sessions s JOIN users u ON u.id = s.user_id
         WHERE s.token_hash = ?1 AND s.expires_at > ?2",
        vec![token_hash.into(), now().into()],
    )
    .await
}

pub async fn delete_session(db: &dyn Sql, token_hash: &str) -> Result<()> {
    db.execute(
        "DELETE FROM sessions WHERE token_hash = ?1",
        vec![token_hash.into()],
    )
    .await
    .map(drop)
}

pub async fn create_token(db: &dyn Sql, user_id: i64, name: &str, token_hash: &str) -> Result<()> {
    db.execute(
        "INSERT INTO api_tokens (user_id, name, token_hash, created_at) VALUES (?1, ?2, ?3, ?4)",
        vec![user_id.into(), name.into(), token_hash.into(), now().into()],
    )
    .await
    .map(drop)
}

pub async fn token_user(db: &dyn Sql, token_hash: &str) -> Result<Option<User>> {
    let user = one(
        db,
        "SELECT u.id, u.sub, u.name, u.email FROM api_tokens t JOIN users u ON u.id = t.user_id
         WHERE t.token_hash = ?1",
        vec![token_hash.into()],
    )
    .await?;
    if user.is_some() {
        db.execute(
            "UPDATE api_tokens SET last_used_at = ?1 WHERE token_hash = ?2",
            vec![now().into(), token_hash.into()],
        )
        .await?;
    }
    Ok(user)
}

pub async fn list_tokens(db: &dyn Sql, user_id: i64) -> Result<Vec<ApiToken>> {
    all(
        db,
        "SELECT id, name, created_at, last_used_at FROM api_tokens WHERE user_id = ?1 ORDER BY id DESC",
        vec![user_id.into()],
    )
    .await
}

pub async fn delete_token(db: &dyn Sql, user_id: i64, id: i64) -> Result<()> {
    db.execute(
        "DELETE FROM api_tokens WHERE id = ?1 AND user_id = ?2",
        vec![id.into(), user_id.into()],
    )
    .await
    .map(drop)
}

pub async fn save_oidc_state(
    db: &dyn Sql,
    state: &str,
    verifier: &str,
    nonce: &str,
    return_to: &str,
) -> Result<()> {
    db.execute(
        "DELETE FROM oidc_states WHERE expires_at < ?1",
        vec![now().into()],
    )
    .await?;
    db.execute(
        "INSERT INTO oidc_states (state, pkce_verifier, nonce, return_to, expires_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        vec![state.into(), verifier.into(), nonce.into(), return_to.into(), (now() + 600).into()],
    )
    .await
    .map(drop)
}

pub async fn take_oidc_state(db: &dyn Sql, state: &str) -> Result<Option<OidcState>> {
    let s = one(
        db,
        "SELECT pkce_verifier, nonce, return_to FROM oidc_states WHERE state = ?1 AND expires_at > ?2",
        vec![state.into(), now().into()],
    )
    .await?;
    db.execute(
        "DELETE FROM oidc_states WHERE state = ?1",
        vec![state.into()],
    )
    .await?;
    Ok(s)
}

// --- shares --------------------------------------------------------------------

const SHARE_COLS: &str = "s.id, s.user_id, s.slug, s.kind, s.encrypted, s.history_mode, s.title, s.description,
    s.created_at, s.updated_at, (SELECT MAX(number) FROM versions v WHERE v.share_id = s.id) AS latest";

pub async fn share_by_slug(db: &dyn Sql, slug: &str) -> Result<Option<Share>> {
    one(
        db,
        &format!("SELECT {SHARE_COLS} FROM shares s WHERE s.slug = ?1"),
        vec![slug.into()],
    )
    .await
}

/// Share owned by `user_id`, or 404.
pub async fn own_share(db: &dyn Sql, user_id: i64, id: i64) -> Result<Share> {
    one(
        db,
        &format!("SELECT {SHARE_COLS} FROM shares s WHERE s.id = ?1 AND s.user_id = ?2"),
        vec![id.into(), user_id.into()],
    )
    .await?
    .ok_or_else(Error::not_found)
}

pub async fn list_shares(db: &dyn Sql, user_id: i64) -> Result<Vec<Share>> {
    all(
        db,
        &format!(
            "SELECT {SHARE_COLS} FROM shares s WHERE s.user_id = ?1 ORDER BY s.updated_at DESC"
        ),
        vec![user_id.into()],
    )
    .await
}

pub async fn create_share(
    db: &dyn Sql,
    user_id: i64,
    slug: &str,
    kind: &str,
    encrypted: bool,
    history_mode: &str,
) -> Result<Share> {
    let t = now();
    db.execute(
        "INSERT INTO shares (user_id, slug, kind, encrypted, history_mode, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
        vec![
            user_id.into(),
            slug.into(),
            kind.into(),
            i64::from(encrypted).into(),
            history_mode.into(),
            t.into(),
        ],
    )
    .await
    .map_err(|e| {
        if e.message.contains("UNIQUE") {
            Error::new(axum::http::StatusCode::CONFLICT, "slug is taken")
        } else {
            e
        }
    })?;
    share_by_slug(db, slug)
        .await?
        .ok_or_else(|| Error::internal("share insert failed"))
}

pub async fn update_share(
    db: &dyn Sql,
    id: i64,
    slug: &str,
    history_mode: &str,
    title: Option<&str>,
    description: Option<&str>,
) -> Result<()> {
    db.execute(
        "UPDATE shares SET slug = ?1, history_mode = ?2, title = ?3, description = ?4, updated_at = ?5 WHERE id = ?6",
        vec![slug.into(), history_mode.into(), title.into(), description.into(), now().into(), id.into()],
    )
    .await
    .map_err(|e| if e.message.contains("UNIQUE") { Error::new(axum::http::StatusCode::CONFLICT, "slug is taken") } else { e })
    .map(drop)
}

pub async fn delete_share(db: &dyn Sql, id: i64) -> Result<()> {
    // D1 does not enforce ON DELETE CASCADE without PRAGMA, so delete children explicitly.
    db.execute(
        "DELETE FROM version_files WHERE version_id IN (SELECT id FROM versions WHERE share_id = ?1)",
        vec![id.into()],
    )
    .await?;
    db.execute("DELETE FROM versions WHERE share_id = ?1", vec![id.into()])
        .await?;
    db.execute("DELETE FROM shares WHERE id = ?1", vec![id.into()])
        .await
        .map(drop)
}

// --- versions ------------------------------------------------------------------

pub async fn list_versions(db: &dyn Sql, share_id: i64) -> Result<Vec<Version>> {
    all(
        db,
        "SELECT id, number, message, created_at FROM versions WHERE share_id = ?1 ORDER BY number DESC",
        vec![share_id.into()],
    )
    .await
}

pub async fn version(db: &dyn Sql, share_id: i64, number: i64) -> Result<Option<Version>> {
    one(
        db,
        "SELECT id, number, message, created_at FROM versions WHERE share_id = ?1 AND number = ?2",
        vec![share_id.into(), number.into()],
    )
    .await
}

pub async fn create_version(
    db: &dyn Sql,
    share_id: i64,
    message: Option<&str>,
    files: &[VersionFile],
) -> Result<i64> {
    let number = one::<serde_json::Value>(
        db,
        "SELECT COALESCE(MAX(number), 0) + 1 AS n FROM versions WHERE share_id = ?1",
        vec![share_id.into()],
    )
    .await?
    .and_then(|v| v["n"].as_i64())
    .unwrap_or(1);
    db.execute(
        "INSERT INTO versions (share_id, number, message, created_at) VALUES (?1, ?2, ?3, ?4)",
        vec![share_id.into(), number.into(), message.into(), now().into()],
    )
    .await?;
    let v = version(db, share_id, number)
        .await?
        .ok_or_else(|| Error::internal("version insert failed"))?;
    for f in files {
        db.execute(
            "INSERT INTO version_files (version_id, path, blob_hash, size, mime, role) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            vec![v.id.into(), f.path.as_str().into(), f.sha256.as_str().into(), f.size.into(), f.mime.as_str().into(), f.role.as_str().into()],
        )
        .await?;
    }
    db.execute(
        "UPDATE shares SET updated_at = ?1 WHERE id = ?2",
        vec![now().into(), share_id.into()],
    )
    .await?;
    Ok(number)
}

pub async fn delete_version(db: &dyn Sql, version_id: i64) -> Result<()> {
    db.execute(
        "DELETE FROM version_files WHERE version_id = ?1",
        vec![version_id.into()],
    )
    .await?;
    db.execute(
        "DELETE FROM versions WHERE id = ?1",
        vec![version_id.into()],
    )
    .await
    .map(drop)
}

pub async fn version_file(
    db: &dyn Sql,
    version_id: i64,
    path: &str,
) -> Result<Option<VersionFile>> {
    one(
        db,
        "SELECT path, blob_hash, size, mime, role FROM version_files WHERE version_id = ?1 AND path = ?2",
        vec![version_id.into(), path.into()],
    )
    .await
}

pub async fn version_files(db: &dyn Sql, version_id: i64) -> Result<Vec<VersionFile>> {
    all(
        db,
        "SELECT path, blob_hash, size, mime, role FROM version_files WHERE version_id = ?1",
        vec![version_id.into()],
    )
    .await
}

pub async fn version_file_by_role(
    db: &dyn Sql,
    version_id: i64,
    role: &str,
) -> Result<Option<VersionFile>> {
    one(
        db,
        "SELECT path, blob_hash, size, mime, role FROM version_files WHERE version_id = ?1 AND role = ?2",
        vec![version_id.into(), role.into()],
    )
    .await
}

// --- blobs ---------------------------------------------------------------------

pub async fn blob_exists(db: &dyn Sql, hash: &str) -> Result<bool> {
    Ok(!db
        .query(
            "SELECT 1 AS x FROM blobs WHERE hash = ?1",
            vec![hash.into()],
        )
        .await?
        .is_empty())
}

pub async fn insert_blob(db: &dyn Sql, hash: &str, size: i64) -> Result<()> {
    db.execute(
        "INSERT OR IGNORE INTO blobs (hash, size, created_at) VALUES (?1, ?2, ?3)",
        vec![hash.into(), size.into(), now().into()],
    )
    .await
    .map(drop)
}

/// Blobs not referenced by any version and older than one day (uploads in flight are newer).
pub async fn orphan_blobs(db: &dyn Sql) -> Result<Vec<String>> {
    let rows: Vec<serde_json::Value> = all(
        db,
        "SELECT hash FROM blobs b WHERE b.created_at < ?1
         AND NOT EXISTS (SELECT 1 FROM version_files f WHERE f.blob_hash = b.hash) LIMIT 500",
        vec![(now() - 86400).into()],
    )
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|r| r["hash"].as_str().map(String::from))
        .collect())
}

pub async fn delete_blob_row(db: &dyn Sql, hash: &str) -> Result<()> {
    db.execute("DELETE FROM blobs WHERE hash = ?1", vec![hash.into()])
        .await
        .map(drop)
}
