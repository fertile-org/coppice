use crate::api::auth::AuthUser;
use crate::services::github_auth::{self, GithubLoginSnapshot};
use axum::{
    extract::Path,
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use std::sync::Arc;

use crate::AppState;

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/github/login", post(start_github_login))
        .route(
            "/api/github/login/{login_id}",
            get(poll_github_login).delete(cancel_github_login),
        )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StartLoginBody {
    host: Option<String>,
}

async fn start_github_login(
    AuthUser { .. }: AuthUser,
    Json(body): Json<StartLoginBody>,
) -> Result<Json<GithubLoginSnapshot>, StatusCode> {
    let host = body
        .host
        .as_deref()
        .map(str::trim)
        .filter(|host| !host.is_empty())
        .unwrap_or("github.com");
    Ok(Json(github_auth::start_login_async(host).await))
}

async fn poll_github_login(
    AuthUser { .. }: AuthUser,
    Path(login_id): Path<String>,
) -> Result<Json<GithubLoginSnapshot>, StatusCode> {
    github_auth::poll_login_async(&login_id)
        .await
        .map(Json)
        .ok_or(StatusCode::NOT_FOUND)
}

async fn cancel_github_login(
    AuthUser { .. }: AuthUser,
    Path(login_id): Path<String>,
) -> StatusCode {
    github_auth::cancel_login(&login_id);
    StatusCode::NO_CONTENT
}
