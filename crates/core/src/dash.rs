//! Landing page and dashboard (shares and API tokens).

use askama::Template;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use serde::Deserialize;

use crate::auth::{MaybeUser, WebUser, check_origin, new_api_token};
use crate::db::{self, ApiToken, Share, User};
use crate::page;
use crate::{AppState, Error, Result};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/", get(index))
        .route("/dashboard", get(dashboard))
        .route("/dashboard/new", get(new_note))
        .route("/dashboard/shares/{id}", post(update_share))
        .route("/dashboard/shares/{id}/edit", get(edit_note))
        .route("/dashboard/shares/{id}/delete", post(delete_share))
        .route("/dashboard/tokens", get(tokens).post(create_token))
        .route("/dashboard/tokens/{id}/delete", post(delete_token))
}

#[derive(Template)]
#[template(path = "index.html")]
struct IndexTpl<'a> {
    site: &'a str,
    user: Option<&'a User>,
}

async fn index(State(state): State<AppState>, MaybeUser(user): MaybeUser) -> Result<Response> {
    page::render(IndexTpl {
        site: &state.config.site_name,
        user: user.as_ref(),
    })
}

#[derive(Template)]
#[template(path = "dashboard.html")]
struct DashboardTpl<'a> {
    site: &'a str,
    user: Option<&'a User>,
    shares: Vec<Share>,
}

async fn dashboard(State(state): State<AppState>, WebUser(user): WebUser) -> Result<Response> {
    let shares = db::list_shares(&*state.db, user.id).await?;
    page::render(DashboardTpl {
        site: &state.config.site_name,
        user: Some(&user),
        shares,
    })
}

#[derive(Deserialize)]
struct ShareForm {
    slug: String,
    history_mode: String,
}

async fn update_share(
    State(state): State<AppState>,
    WebUser(user): WebUser,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(f): Form<ShareForm>,
) -> Result<Redirect> {
    check_origin(&state, &headers)?;
    let s = db::own_share(&*state.db, user.id, id).await?;
    if !crate::api::valid_slug(&f.slug)
        || !matches!(f.history_mode.as_str(), "none" | "list" | "diff")
    {
        return Err(Error::bad_request("invalid slug or history mode"));
    }
    db::update_share(
        &*state.db,
        id,
        &f.slug,
        &f.history_mode,
        s.title.as_deref(),
        s.description.as_deref(),
    )
    .await?;
    Ok(Redirect::to("/dashboard"))
}

async fn delete_share(
    State(state): State<AppState>,
    WebUser(user): WebUser,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> Result<Redirect> {
    check_origin(&state, &headers)?;
    db::own_share(&*state.db, user.id, id).await?;
    db::delete_share(&*state.db, id).await?;
    Ok(Redirect::to("/dashboard"))
}

#[derive(Template)]
#[template(path = "tokens.html")]
struct TokensTpl<'a> {
    site: &'a str,
    user: Option<&'a User>,
    tokens: Vec<ApiToken>,
    created: Option<String>,
}

async fn tokens(State(state): State<AppState>, WebUser(user): WebUser) -> Result<Response> {
    let tokens = db::list_tokens(&*state.db, user.id).await?;
    page::render(TokensTpl {
        site: &state.config.site_name,
        user: Some(&user),
        tokens,
        created: None,
    })
}

#[derive(Deserialize)]
struct TokenForm {
    name: String,
}

async fn create_token(
    State(state): State<AppState>,
    WebUser(user): WebUser,
    headers: HeaderMap,
    Form(f): Form<TokenForm>,
) -> Result<Response> {
    check_origin(&state, &headers)?;
    let name = if f.name.trim().is_empty() {
        "token"
    } else {
        f.name.trim()
    };
    let token = new_api_token(&state, &user, name).await?;
    let tokens = db::list_tokens(&*state.db, user.id).await?;
    page::render(TokensTpl {
        site: &state.config.site_name,
        user: Some(&user),
        tokens,
        created: Some(token),
    })
}

async fn delete_token(
    State(state): State<AppState>,
    WebUser(user): WebUser,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> Result<Response> {
    check_origin(&state, &headers)?;
    db::delete_token(&*state.db, user.id, id).await?;
    Ok(Redirect::to("/dashboard/tokens").into_response())
}

#[derive(Template)]
#[template(path = "editor.html")]
struct EditorTpl<'a> {
    site: &'a str,
    og_brand: &'a str,
    user: Option<&'a User>,
    share: Option<Share>,
}

async fn new_note(State(state): State<AppState>, WebUser(user): WebUser) -> Result<Response> {
    page::render(EditorTpl {
        site: &state.config.site_name,
        og_brand: &state.config.og_brand,
        user: Some(&user),
        share: None,
    })
}

async fn edit_note(
    State(state): State<AppState>,
    WebUser(user): WebUser,
    Path(id): Path<i64>,
) -> Result<Response> {
    let share = db::own_share(&*state.db, user.id, id).await?;
    if share.kind != "note" {
        return Err(Error::bad_request(
            "folders can only be published from Obsidian",
        ));
    }
    page::render(EditorTpl {
        site: &state.config.site_name,
        og_brand: &state.config.og_brand,
        user: Some(&user),
        share: Some(share),
    })
}
