//! OIDC login (auth code + PKCE), web sessions, API bearer tokens, plugin login.

use askama::Template;
use axum::extract::{FromRequestParts, Query, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Deserialize;
use serde_json::Value;

use crate::db::{self, User};
use crate::{AppState, Error, Result, now, random_token, sha256_hex};

const SESSION_COOKIE: &str = "np_session";
const SESSION_TTL: i64 = 30 * 86400;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/login", get(login))
        .route("/auth/callback", get(callback))
        .route("/logout", post(logout))
        .route("/auth/plugin", get(plugin_page).post(plugin_authorize))
}

/// Logged-in web user. Rejection redirects to the login page.
pub struct WebUser(pub User);

/// User authenticated by `Authorization: Bearer <api token>` or by the web session.
pub struct ApiUser(pub User);

/// Optional web user, never rejects.
pub struct MaybeUser(pub Option<User>);

fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|c| c.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.to_string())
}

async fn session_user(state: &AppState, headers: &HeaderMap) -> Result<Option<User>> {
    match cookie(headers, SESSION_COOKIE) {
        Some(token) => db::session_user(&*state.db, &sha256_hex(token.as_bytes())).await,
        None => Ok(None),
    }
}

impl FromRequestParts<AppState> for MaybeUser {
    type Rejection = Error;
    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self> {
        Ok(MaybeUser(session_user(state, &parts.headers).await?))
    }
}

impl FromRequestParts<AppState> for WebUser {
    type Rejection = Response;
    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> std::result::Result<Self, Response> {
        match session_user(state, &parts.headers).await {
            Ok(Some(u)) => Ok(WebUser(u)),
            Ok(None) => {
                let back = parts
                    .uri
                    .path_and_query()
                    .map_or("/", axum::http::uri::PathAndQuery::as_str);
                Err(
                    Redirect::to(&format!("/login?return_to={}", urlencoding::encode(back)))
                        .into_response(),
                )
            }
            Err(e) => Err(e.into_response()),
        }
    }
}

impl FromRequestParts<AppState> for ApiUser {
    type Rejection = Error;
    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self> {
        let bearer = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "));
        // The web editor calls the API with its session cookie.
        let Some(token) = bearer else {
            check_origin(state, &parts.headers)?;
            return session_user(state, &parts.headers)
                .await?
                .map(ApiUser)
                .ok_or_else(|| Error::new(StatusCode::UNAUTHORIZED, "missing bearer token"));
        };
        db::token_user(&*state.db, &sha256_hex(token.trim().as_bytes()))
            .await?
            .map(ApiUser)
            .ok_or_else(|| Error::new(StatusCode::UNAUTHORIZED, "invalid token"))
    }
}

/// Reject cross-site form posts (in addition to SameSite=Lax cookies).
pub fn check_origin(state: &AppState, headers: &HeaderMap) -> Result<()> {
    match headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
        Some(o) if o != state.config.public_url => {
            Err(Error::new(StatusCode::FORBIDDEN, "bad origin"))
        }
        _ => Ok(()),
    }
}

fn safe_return(to: Option<&str>) -> String {
    match to {
        Some(t) if t.starts_with('/') && !t.starts_with("//") && !t.starts_with("/\\") => {
            t.to_string()
        }
        _ => "/dashboard".into(),
    }
}

async fn discovery(state: &AppState) -> Result<Value> {
    state
        .http
        .get_json(&format!(
            "{}/.well-known/openid-configuration",
            state.config.oidc_issuer
        ))
        .await
}

fn redirect_uri(state: &AppState) -> String {
    format!("{}/auth/callback", state.config.public_url)
}

#[derive(Deserialize)]
struct LoginQuery {
    return_to: Option<String>,
}

async fn login(State(state): State<AppState>, Query(q): Query<LoginQuery>) -> Result<Redirect> {
    let disc = discovery(&state).await?;
    let endpoint = disc["authorization_endpoint"]
        .as_str()
        .ok_or_else(|| Error::internal("no authorization_endpoint"))?;
    let (st, verifier, nonce) = (random_token(24), random_token(32), random_token(16));
    db::save_oidc_state(
        &*state.db,
        &st,
        &verifier,
        &nonce,
        &safe_return(q.return_to.as_deref()),
    )
    .await?;
    let challenge =
        URL_SAFE_NO_PAD.encode(<sha2::Sha256 as sha2::Digest>::digest(verifier.as_bytes()));
    let url = format!(
        "{endpoint}?response_type=code&scope=openid%20profile%20email&client_id={}&redirect_uri={}&state={st}&nonce={nonce}&code_challenge={challenge}&code_challenge_method=S256",
        urlencoding::encode(&state.config.oidc_client_id),
        urlencoding::encode(&redirect_uri(&state)),
    );
    Ok(Redirect::to(&url))
}

/// Decode JWT claims without signature check. Only for tokens received directly
/// from the token endpoint over TLS (OIDC Core 3.1.3.7, confidential client).
fn jwt_claims(jwt: &str) -> Result<Value> {
    let payload = jwt
        .split('.')
        .nth(1)
        .ok_or_else(|| Error::bad_request("malformed jwt"))?;
    let bytes = URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .map_err(Error::internal)?;
    serde_json::from_slice(&bytes).map_err(Error::internal)
}

fn claim_path<'a>(v: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').try_fold(v, |v, k| v.get(k))
}

pub fn has_role(claims: &Value, claim: &str, client_id: &str, role: &str) -> bool {
    claim_path(claims, &claim.replace("{client_id}", client_id))
        .and_then(Value::as_array)
        .is_some_and(|roles| roles.iter().any(|r| r.as_str() == Some(role)))
}

#[derive(Deserialize)]
struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

async fn callback(
    State(state): State<AppState>,
    Query(q): Query<CallbackQuery>,
) -> Result<Response> {
    if let Some(e) = q.error {
        return Err(Error::bad_request(format!("login failed: {e}")));
    }
    let (Some(code), Some(st)) = (q.code, q.state) else {
        return Err(Error::bad_request("missing code"));
    };
    let saved = db::take_oidc_state(&*state.db, &st)
        .await?
        .ok_or_else(|| Error::bad_request("expired login"))?;
    let disc = discovery(&state).await?;
    let token_endpoint = disc["token_endpoint"]
        .as_str()
        .ok_or_else(|| Error::internal("no token_endpoint"))?;
    let cfg = &state.config;
    let redirect = redirect_uri(&state);
    let tokens = state
        .http
        .post_form(
            token_endpoint,
            &[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("redirect_uri", &redirect),
                ("client_id", &cfg.oidc_client_id),
                ("client_secret", &cfg.oidc_client_secret),
                ("code_verifier", &saved.pkce_verifier),
            ],
        )
        .await?;
    let id = jwt_claims(
        tokens["id_token"]
            .as_str()
            .ok_or_else(|| Error::internal("no id_token"))?,
    )?;
    let aud_ok = match &id["aud"] {
        Value::String(a) => *a == cfg.oidc_client_id,
        Value::Array(a) => a.iter().any(|x| x.as_str() == Some(&cfg.oidc_client_id)),
        _ => false,
    };
    if id["iss"].as_str() != Some(&cfg.oidc_issuer)
        || !aud_ok
        || id["exp"].as_i64().unwrap_or(0) < now()
        || id["nonce"].as_str() != Some(&saved.nonce)
    {
        return Err(Error::new(StatusCode::UNAUTHORIZED, "invalid id_token"));
    }
    let access = tokens["access_token"]
        .as_str()
        .map(jwt_claims)
        .transpose()
        .ok()
        .flatten()
        .unwrap_or(Value::Null);
    let allowed = [&id, &access]
        .iter()
        .any(|c| has_role(c, &cfg.oidc_role_claim, &cfg.oidc_client_id, &cfg.oidc_role));
    if !allowed {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            format!("role '{}' is required", cfg.oidc_role),
        ));
    }
    let sub = id["sub"]
        .as_str()
        .ok_or_else(|| Error::internal("no sub"))?;
    let name = id["preferred_username"]
        .as_str()
        .or(id["name"].as_str())
        .unwrap_or(sub);
    let user = db::upsert_user(&*state.db, sub, name, id["email"].as_str()).await?;
    let token = random_token(32);
    db::create_session(
        &*state.db,
        &sha256_hex(token.as_bytes()),
        user.id,
        SESSION_TTL,
    )
    .await?;
    let cookie = format!(
        "{SESSION_COOKIE}={token}; Path=/; HttpOnly; Secure; SameSite=Lax; Max-Age={SESSION_TTL}"
    );
    Ok((
        [(header::SET_COOKIE, cookie)],
        Redirect::to(&saved.return_to),
    )
        .into_response())
}

async fn logout(State(state): State<AppState>, headers: HeaderMap) -> Result<Response> {
    check_origin(&state, &headers)?;
    if let Some(token) = cookie(&headers, SESSION_COOKIE) {
        db::delete_session(&*state.db, &sha256_hex(token.as_bytes())).await?;
    }
    let clear = format!("{SESSION_COOKIE}=; Path=/; HttpOnly; Secure; SameSite=Lax; Max-Age=0");
    Ok(([(header::SET_COOKIE, clear)], Redirect::to("/")).into_response())
}

#[derive(Template)]
#[template(path = "authorize.html")]
struct AuthorizeTpl<'a> {
    site: &'a str,
    user: Option<&'a User>,
    state: &'a str,
}

#[derive(Deserialize)]
struct PluginQuery {
    state: String,
}

async fn plugin_page(
    State(state): State<AppState>,
    WebUser(user): WebUser,
    Query(q): Query<PluginQuery>,
) -> Result<Html<String>> {
    let tpl = AuthorizeTpl {
        site: &state.config.site_name,
        user: Some(&user),
        state: &q.state,
    };
    Ok(Html(tpl.render().map_err(Error::internal)?))
}

#[derive(Deserialize)]
struct PluginForm {
    state: String,
    name: Option<String>,
}

async fn plugin_authorize(
    State(state): State<AppState>,
    WebUser(user): WebUser,
    headers: HeaderMap,
    Form(f): Form<PluginForm>,
) -> Result<Response> {
    check_origin(&state, &headers)?;
    let token = new_api_token(&state, &user, f.name.as_deref().unwrap_or("Obsidian")).await?;
    let url = format!(
        "obsidian://note-publish?token={}&state={}&server={}",
        urlencoding::encode(&token),
        urlencoding::encode(&f.state),
        urlencoding::encode(&state.config.public_url)
    );
    // `Redirect` refuses non-http schemes in some clients; a 303 with Location works for obsidian://.
    Ok((StatusCode::SEE_OTHER, [(header::LOCATION, url)]).into_response())
}

pub async fn new_api_token(state: &AppState, user: &User, name: &str) -> Result<String> {
    let token = format!("np_{}", random_token(32));
    db::create_token(&*state.db, user.id, name, &sha256_hex(token.as_bytes())).await?;
    Ok(token)
}
