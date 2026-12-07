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
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use std::sync::Arc;

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route(
            "/api/tickets/{ticket_id}/browser-sign-ins",
            get(list_for_ticket),
        )
        .route("/api/browser-sign-ins/{id}/done", post(done))
        .route("/api/browser-sign-ins/{id}/cancel", post(cancel))
        .route("/api/browser-sign-ins/hand-back", post(hand_back))
}

async fn list_for_ticket(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(ticket_id): Path<Id>,
) -> Result<Json<Vec<SignInCard>>, StatusCode> {
    let pool = pool_from_state(&state)?;
    let cards = BrowserSignInService::new(pool)
        .list_pending_for_ticket(ticket_id)
        .await
        .map_err(status_for)?;
    Ok(Json(cards))
}

async fn done(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(id): Path<Id>,
) -> Result<StatusCode, StatusCode> {
    let pool = pool_from_state(&state)?;
    let dispatch = BrowserSignInService::new(pool)
        .complete(id)
        .await
        .map_err(status_for)?;
    publish_dispatch(&state, pool, &dispatch).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn cancel(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(id): Path<Id>,
) -> Result<StatusCode, StatusCode> {
    let pool = pool_from_state(&state)?;
    let dispatch = BrowserSignInService::new(pool)
        .cancel(id)
        .await
        .map_err(status_for)?;
    publish_dispatch(&state, pool, &dispatch).await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct HandBackBody {
    url: String,
}

async fn hand_back(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Json(body): Json<HandBackBody>,
) -> Result<StatusCode, StatusCode> {
    let pool = pool_from_state(&state)?;
    let dispatch = BrowserSignInService::new(pool)
        .hand_back(&body.url)
        .await
        .map_err(status_for)?;
    publish_dispatch(&state, pool, &dispatch).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn publish_dispatch(state: &AppState, pool: &sqlx::PgPool, dispatch: &SignInDispatch) {
    let tickets = TicketService::new(pool);
    for ticket_id in &dispatch.ticket_ids {
        if let Ok(ticket) = tickets.get(*ticket_id).await {
            publish_ticket_updated(&state.event_bus, &ticket);
        }
    }
}

fn status_for(err: SignInError) -> StatusCode {
    match err {
        SignInError::NotFound => StatusCode::NOT_FOUND,
        SignInError::Validation(_) => StatusCode::BAD_REQUEST,
        SignInError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
    }
}
