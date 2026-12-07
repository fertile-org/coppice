use crate::api::auth::{pool_from_state, AuthUser};
use crate::domain::Id;
use crate::events::publish::publish_ticket_updated;
use crate::services::browser_sign_in_service::{
    BrowserSignInService, SignInCard, SignInDispatch, SignInError,
};
use crate::services::ticket_service::TicketService;
use crate::AppState;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route(
            "/api/tickets/{ticket_id}/browser-sign-ins",
            get(list_for_ticket),
        )
        .route("/api/browser-sign-ins/{id}/done", post(done))
        .route("/api/browser-sign-ins/{id}/cancel", post(cancel))
        .route("/api/browser-sign-ins/{id}/dismiss", post(dismiss))
        .route("/api/browser-sign-ins/hand-back", post(hand_back))
}

async fn list_for_ticket(
    State(state): State<Arc<AppState>>,
    AuthUser { user, .. }: AuthUser,
    Path(ticket_id): Path<Id>,
) -> Result<Json<Vec<SignInCard>>, ApiError> {
    let pool = pool_from_state(&state).map_err(ApiError::Status)?;
    let _ = user;
    let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM tickets WHERE id = $1)")
        .bind(ticket_id)
        .fetch_one(pool)
        .await
        .map_err(|_| ApiError::Status(StatusCode::INTERNAL_SERVER_ERROR))?;
    if !exists {
        return Err(ApiError::Status(StatusCode::NOT_FOUND));
    }
    let cards = BrowserSignInService::new(pool)
        .list_pending_for_ticket(ticket_id)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(cards))
}

async fn done(
    State(state): State<Arc<AppState>>,
    AuthUser { user, .. }: AuthUser,
    Path(id): Path<Id>,
) -> Result<StatusCode, ApiError> {
    let pool = pool_from_state(&state).map_err(ApiError::Status)?;
    let dispatch = BrowserSignInService::new(pool)
        .complete(id, user.id)
        .await
        .map_err(ApiError::from)?;
    publish_dispatch(&state, pool, &dispatch).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn cancel(
    State(state): State<Arc<AppState>>,
    AuthUser { user, .. }: AuthUser,
    Path(id): Path<Id>,
) -> Result<StatusCode, ApiError> {
    let pool = pool_from_state(&state).map_err(ApiError::Status)?;
    let dispatch = BrowserSignInService::new(pool)
        .cancel(id, user.id)
        .await
        .map_err(ApiError::from)?;
    publish_dispatch(&state, pool, &dispatch).await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct HandBackBody {
    url: String,
}

async fn hand_back(
    State(state): State<Arc<AppState>>,
    AuthUser { user, .. }: AuthUser,
    Json(body): Json<HandBackBody>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = pool_from_state(&state).map_err(ApiError::Status)?;
    let dispatch = BrowserSignInService::new(pool)
        .hand_back(&body.url, user.id)
        .await
        .map_err(ApiError::from)?;
    publish_dispatch(&state, pool, &dispatch).await;
    Ok(Json(
        json!({ "matched": dispatch.matched, "pending": dispatch.pending }),
    ))
}

async fn dismiss(
    State(state): State<Arc<AppState>>,
    AuthUser { user, .. }: AuthUser,
    Path(id): Path<Id>,
) -> Result<StatusCode, ApiError> {
    let pool = pool_from_state(&state).map_err(ApiError::Status)?;
    BrowserSignInService::new(pool)
        .dismiss(id, user.id)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

enum ApiError {
    Status(StatusCode),
    Gone { state: &'static str },
}

impl From<SignInError> for ApiError {
    fn from(err: SignInError) -> Self {
        match err {
            SignInError::Gone { state } => Self::Gone { state },
            SignInError::NotFound => Self::Gone { state: "handled" },
            SignInError::Forbidden => Self::Status(StatusCode::FORBIDDEN),
            SignInError::Validation(_) => Self::Status(StatusCode::BAD_REQUEST),
            SignInError::Internal(_) => Self::Status(StatusCode::INTERNAL_SERVER_ERROR),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        match self {
            Self::Status(code) => code.into_response(),
            Self::Gone { state } => {
                (StatusCode::NOT_FOUND, Json(json!({ "state": state }))).into_response()
            }
        }
    }
}

async fn publish_dispatch(state: &AppState, pool: &sqlx::PgPool, dispatch: &SignInDispatch) {
    let tickets = TicketService::new(pool);
    for ticket_id in &dispatch.ticket_ids {
        if let Ok(ticket) = tickets.get(*ticket_id).await {
            publish_ticket_updated(&state.event_bus, &ticket);
        }
    }
}
