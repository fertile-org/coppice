use crate::domain::Id;
use crate::api::auth::AuthUser;
use crate::connectors_runtime::ConnectorConfigError;
use crate::middleware::admin::AdminUser;
use crate::services::connector_check_service::{
    CheckDetail, CheckError as ConnectorCheckError, ConnectorCheckService,
};
use crate::services::connector_probe_service::{
    automatic_on_connector_ids, check_connector, diagnosable, list_statuses, CheckError,
    ConnectorStatusResponse,
};
use crate::services::uncovered_model_service::{UncoveredModelError, UncoveredModelService};
use crate::AppState;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, patch, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/tools/connectors", get(list_connectors))
        .route("/api/tools/connectors/{id}", patch(set_enabled))
        .route(
            "/api/tools/connectors/{id}/uncovered-models",
            get(list_uncovered_models).put(replace_uncovered_models),
        )
        .route("/api/tools/connectors/{id}/check", post(check))
        .route("/api/tools/connectors/{id}/test", post(test_connection))
        .route("/api/tools/connector-checks/{id}", get(check_detail))
}

fn sync_enabled(state: &AppState, id: &str) -> bool {
    state
        .connectors
        .sync_readiness(automatic_on_connector_ids(&state.connector_probes));
    // sync_readiness bumps the registry generation; the health worker
    // re-evaluates agents that use this connector.
    state.connectors.is_enabled(id).unwrap_or(false)
}

async fn list_connectors(
    State(state): State<Arc<AppState>>,
    AdminUser(_admin): AdminUser,
) -> Result<Json<Vec<ConnectorStatusResponse>>, StatusCode> {
    state
        .connectors
        .sync_readiness(automatic_on_connector_ids(&state.connector_probes));
    list_statuses(&state.connector_probes, state.db.as_ref(), &|id| {
        state.connectors.is_enabled(id).unwrap_or(false)
    })
    .await
    .map(Json)
    .map_err(|err| {
        tracing::warn!(error = %err, "listing connector statuses failed");
        StatusCode::INTERNAL_SERVER_ERROR
    })
}

async fn check(
    State(state): State<Arc<AppState>>,
    AdminUser(_admin): AdminUser,
    Path(id): Path<String>,
) -> Result<Json<ConnectorStatusResponse>, StatusCode> {
    check_connector(
        &state.connector_probes,
        &state.connectors.config(),
        state.db.as_ref(),
        &id,
        &|connector_id| sync_enabled(&state, connector_id),
    )
    .await
    .map(Json)
    .map_err(|err| match err {
        CheckError::NotFound => StatusCode::NOT_FOUND,
        CheckError::ProbeFailed => StatusCode::INTERNAL_SERVER_ERROR,
        CheckError::Db(err) => {
            tracing::warn!(error = %err, "connector check failed");
            StatusCode::INTERNAL_SERVER_ERROR
        }
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TestConnectionRequest {
    agent_id: Id,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct TestConnectionResponse {
    check_id: Id,
    run_id: Id,
}

async fn test_connection(
    State(state): State<Arc<AppState>>,
    AdminUser(admin): AdminUser,
    Path(id): Path<String>,
    Json(body): Json<TestConnectionRequest>,
) -> Result<Json<TestConnectionResponse>, StatusCode> {
    if diagnosable(&id).is_none() {
        return Err(StatusCode::NOT_FOUND);
    }
    let pool = state.db.as_ref().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let live = state.connectors.config();
    let probes = state.connector_probes.clone();
    let probe_id = id.clone();
    tokio::spawn(async move {
        probes.refresh(&live, &probe_id).await;
    });
    let (check_id, run_id) = ConnectorCheckService::new(pool)
        .start(
            &state.connectors.config(),
            &id,
            body.agent_id,
            admin.user.id,
        )
        .await
        .map_err(check_error_status)?;
    Ok(Json(TestConnectionResponse { check_id, run_id }))
}

#[derive(Debug, Deserialize)]
struct SetEnabledBody {
    enabled: bool,
}

async fn set_enabled(
    State(state): State<Arc<AppState>>,
    AdminUser(_admin): AdminUser,
    Path(id): Path<String>,
    Json(body): Json<SetEnabledBody>,
) -> Result<Json<ConnectorStatusResponse>, StatusCode> {
    match coppice_connectors::get(&id) {
        Some(descriptor) if descriptor.id == coppice_connectors::MOCK => {
            return Err(StatusCode::BAD_REQUEST);
        }
        Some(_) => {}
        None => return Err(StatusCode::NOT_FOUND),
    }
    state
        .connectors
        .set_enabled(&id, body.enabled)
        .map_err(|err| match err {
            ConnectorConfigError::Unknown => StatusCode::NOT_FOUND,
            ConnectorConfigError::Mock => StatusCode::BAD_REQUEST,
            ConnectorConfigError::Toml(message) => {
                tracing::warn!(%message, "connector config toml rejected");
                StatusCode::INTERNAL_SERVER_ERROR
            }
            ConnectorConfigError::Io(err) => {
                tracing::warn!(error = %err, "connector config write failed");
                StatusCode::INTERNAL_SERVER_ERROR
            }
        })?;
    state
        .connectors
        .sync_readiness(automatic_on_connector_ids(&state.connector_probes));
    list_statuses(
        &state.connector_probes,
        state.db.as_ref(),
        &|connector_id| state.connectors.is_enabled(connector_id).unwrap_or(false),
    )
    .await
    .map_err(|err| {
        tracing::warn!(error = %err, "listing connector statuses failed");
        StatusCode::INTERNAL_SERVER_ERROR
    })?
    .into_iter()
    .find(|status| status.id == id)
    .map(Json)
    .ok_or(StatusCode::NOT_FOUND)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct UncoveredModelsResponse {
    model_ids: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UncoveredModelsBody {
    model_ids: Vec<String>,
}

async fn list_uncovered_models(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(id): Path<String>,
) -> Result<Json<UncoveredModelsResponse>, StatusCode> {
    let pool = state.db.as_ref().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let model_ids = UncoveredModelService::new(pool)
        .list(&id)
        .await
        .map_err(uncovered_error_status)?;
    Ok(Json(UncoveredModelsResponse { model_ids }))
}

async fn replace_uncovered_models(
    State(state): State<Arc<AppState>>,
    AdminUser(_admin): AdminUser,
    Path(id): Path<String>,
    Json(body): Json<UncoveredModelsBody>,
) -> Result<Json<UncoveredModelsResponse>, StatusCode> {
    let pool = state.db.as_ref().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let model_ids = UncoveredModelService::new(pool)
        .replace(&id, &body.model_ids)
        .await
        .map_err(uncovered_error_status)?;
    Ok(Json(UncoveredModelsResponse { model_ids }))
}

fn uncovered_error_status(err: UncoveredModelError) -> StatusCode {
    match err {
        UncoveredModelError::UnknownConnector => StatusCode::NOT_FOUND,
        UncoveredModelError::InvalidModelId => StatusCode::BAD_REQUEST,
        UncoveredModelError::Database(err) => {
            tracing::warn!(error = %err, "uncovered model update failed");
            StatusCode::INTERNAL_SERVER_ERROR
        }
    }
}

async fn check_detail(
    State(state): State<Arc<AppState>>,
    AdminUser(_admin): AdminUser,
    Path(id): Path<Id>,
) -> Result<Json<CheckDetail>, StatusCode> {
    let pool = state.db.as_ref().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    ConnectorCheckService::new(pool)
        .get(id)
        .await
        .map(Json)
        .map_err(check_error_status)
}

fn check_error_status(err: ConnectorCheckError) -> StatusCode {
    match err {
        ConnectorCheckError::ActiveCheck => StatusCode::CONFLICT,
        ConnectorCheckError::WrongConnector | ConnectorCheckError::Disabled => {
            StatusCode::BAD_REQUEST
        }
        ConnectorCheckError::UnknownConnector
        | ConnectorCheckError::AgentNotFound
        | ConnectorCheckError::NotFound => StatusCode::NOT_FOUND,
        other => {
            tracing::warn!(error = %other, "connector check request failed");
            StatusCode::INTERNAL_SERVER_ERROR
        }
    }
}
