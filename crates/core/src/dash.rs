//! Browser routes served by the `SvelteKit` shell. Pages that need an account log in first;
//! their data comes from the JSON API.

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::get;
use serde_json::Value;

use crate::AppState;
use crate::auth::{MaybeUser, WebUser};
use crate::page::shell;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/", get(public))
        .route("/dashboard", get(private))
        .route("/dashboard/new", get(private))
        .route("/dashboard/tokens", get(private))
        .route("/dashboard/shares/{id}/edit", get(private))
}

async fn public(State(state): State<AppState>, MaybeUser(user): MaybeUser) -> Response {
    shell(
        &state,
        user.as_ref(),
        StatusCode::OK,
        "",
        None,
        &Value::Null,
    )
}

async fn private(State(state): State<AppState>, WebUser(user): WebUser) -> Response {
    shell(&state, Some(&user), StatusCode::OK, "", None, &Value::Null)
}
