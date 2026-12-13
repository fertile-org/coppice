use crate::domain::Id;
use crate::api::auth::pool_from_state;
use crate::middleware::admin::AdminUser;
use crate::services::init_wizard::{
    detect_connector, team_assignment, Detection, InitError, InitInput, InitWizardService,
    MemberOverrideInput, STARTER_PRESET_ID,
};
use crate::AppState;
use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
pub fn routes() -> Router<Arc<AppState>> {
    Router::new().route("/api/init", get(preview).post(confirm))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PreviewResponse {
    preset_id: &'static str,
    status: &'static str,
    connectors: Vec<ConnectorResponse>,
    members: Vec<MemberResponse>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ConnectorResponse {
    id: String,
    display_name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MemberResponse {
    preset_key: String,
    name: String,
    role: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConfirmBody {
    preset_id: String,
    board_name: String,
    #[serde(default)]
    connector_id: Option<String>,
    #[serde(default)]
    model_provider: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    member_overrides: Vec<MemberOverrideBody>,
    repository: RepositoryBody,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MemberOverrideBody {
    preset_key: String,
    #[serde(default)]
    connector_id: Option<String>,
    #[serde(default)]
    model_provider: Option<String>,
    #[serde(default)]
    model: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RepositoryBody {
    name: String,
    local_path: String,
    remote_url: Option<String>,
    #[serde(default = "default_branch")]
    default_branch: String,
}

fn default_branch() -> String {
    "main".to_string()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ConfirmResponse {
    board_id: Id,
    repository_id: Id,
    connector_id: String,
    connector_display_name: String,
    connector_turned_on: bool,
    agents: Vec<CreatedAgentResponse>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CreatedAgentResponse {
    id: Id,
    name: String,
    preset_key: String,
}

#[derive(Serialize)]
struct ErrorBody {
    code: &'static str,
}

fn desktop_or_hide(state: &AppState) -> Result<(), StatusCode> {
    if state.config.auth.desktop_mode {
        Ok(())
    } else {
        Err(StatusCode::NOT_FOUND)
    }
}

fn error_response(status: StatusCode, code: &'static str) -> Response {
    (status, Json(ErrorBody { code })).into_response()
}

fn map_init_error(err: InitError) -> Response {
    match err {
        InitError::Checking => error_response(StatusCode::CONFLICT, "checking"),
        InitError::NoneReady => error_response(StatusCode::CONFLICT, "none_ready"),
        InitError::UnknownPreset => error_response(StatusCode::BAD_REQUEST, "unknown_preset"),
        InitError::NotGit => error_response(StatusCode::BAD_REQUEST, "not_git"),
        InitError::DuplicatePath => error_response(StatusCode::CONFLICT, "duplicate_path"),
        InitError::DuplicateBoard => error_response(StatusCode::CONFLICT, "duplicate_board"),
        InitError::Validation(_) => error_response(StatusCode::BAD_REQUEST, "validation"),
        InitError::PresetUnavailable | InitError::MissingRoster | InitError::Database(_) => {
            tracing::warn!(error = %err, "init wizard failed");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

fn connector_id_opt(value: Option<String>) -> Option<String> {
    value
        .map(|id| id.trim().to_string())
        .filter(|id| !id.is_empty())
}

async fn preview(
    State(state): State<Arc<AppState>>,
    AdminUser(_): AdminUser,
) -> Result<Response, StatusCode> {
    desktop_or_hide(&state)?;
    let pool = pool_from_state(&state)?;
    let service = InitWizardService::new(pool, &state.agent_templates);
    let members = service.team_members().await.map_err(|err| {
        tracing::warn!(error = %err, "init wizard preview failed");
        StatusCode::INTERNAL_SERVER_ERROR
    })?;
    let detection = detect_connector(|id| state.connector_probes.readiness(id));
    let (status, connectors) = match detection {
        Detection::Checking => ("checking", Vec::new()),
        Detection::NoneReady => ("none", Vec::new()),
        Detection::Ready(connectors) => (
            "ready",
            connectors
                .into_iter()
                .map(|connector| ConnectorResponse {
                    id: connector.id.to_string(),
                    display_name: connector.display_name.to_string(),
                })
                .collect(),
        ),
    };
    Ok(Json(PreviewResponse {
        preset_id: STARTER_PRESET_ID,
        status,
        connectors,
        members: members
            .into_iter()
            .map(|member| MemberResponse {
                preset_key: member.preset_key,
                name: member.name,
                role: member.role,
            })
            .collect(),
    })
    .into_response())
}

async fn confirm(
    State(state): State<Arc<AppState>>,
    AdminUser(_): AdminUser,
    Json(body): Json<ConfirmBody>,
) -> Result<Response, StatusCode> {
    desktop_or_hide(&state)?;
    let pool = pool_from_state(&state)?;
    let detection = detect_connector(|id| state.connector_probes.readiness(id));
    let chosen_id = connector_id_opt(body.connector_id);

    let (team, response_connector_id, response_display_name) = match detection {
        Detection::Checking => return Ok(map_init_error(InitError::Checking)),
        Detection::NoneReady => {
            if chosen_id.is_some() {
                return Ok(map_init_error(InitError::NoneReady));
            }
            if !body.member_overrides.is_empty() {
                return Ok(map_init_error(InitError::Validation("member_overrides")));
            }
            (None, String::new(), String::new())
        }
        Detection::Ready(connectors) => {
            let Some(chosen) = chosen_id else {
                return Ok(map_init_error(InitError::Validation("connector_id")));
            };
            let Some(connector) = connectors.iter().find(|connector| connector.id == chosen) else {
                return Ok(map_init_error(InitError::Validation("connector_id")));
            };
            for item in &body.member_overrides {
                if let Some(override_id) = connector_id_opt(item.connector_id.clone()) {
                    if !connectors.iter().any(|c| c.id == override_id) {
                        return Ok(map_init_error(InitError::Validation("connector_id")));
                    }
                }
            }
            let assignment = match team_assignment(&chosen, body.model_provider, body.model) {
                Ok(assignment) => assignment,
                Err(err) => return Ok(map_init_error(err)),
            };
            (
                Some(assignment),
                connector.id.to_string(),
                connector.display_name.to_string(),
            )
        }
    };

    let service = InitWizardService::new(pool, &state.agent_templates);
    let created = match service
        .create(
            InitInput {
                preset_id: body.preset_id,
                board_name: body.board_name,
                repo_name: body.repository.name,
                local_path: body.repository.local_path,
                remote_url: body.repository.remote_url,
                default_branch: body.repository.default_branch,
                connector_id: team.as_ref().map(|a| a.connector_id.clone()),
                model_provider: team.as_ref().and_then(|a| a.model_provider.clone()),
                model: team.as_ref().and_then(|a| a.model.clone()),
                member_overrides: body
                    .member_overrides
                    .into_iter()
                    .map(|item| MemberOverrideInput {
                        preset_key: item.preset_key,
                        connector_id: item.connector_id,
                        model_provider: item.model_provider,
                        model: item.model,
                    })
                    .collect(),
            },
            team.as_ref(),
        )
        .await
    {
        Ok(created) => created,
        Err(err) => return Ok(map_init_error(err)),
    };

    let mut connector_turned_on = false;
    for connector_id in &created.connectors_to_enable {
        match state.connectors.set_enabled(connector_id, true) {
            Ok(change) => {
                if change.changed {
                    connector_turned_on = true;
                }
            }
            Err(err) => {
                tracing::warn!(
                    error = %err,
                    connector = %connector_id,
                    "init wizard did not turn connector on"
                );
            }
        }
    }

    Ok((
        StatusCode::CREATED,
        Json(ConfirmResponse {
            board_id: created.board_id,
            repository_id: created.repository_id,
            connector_id: response_connector_id,
            connector_display_name: response_display_name,
            connector_turned_on,
            agents: created
                .agents
                .into_iter()
                .map(|agent| CreatedAgentResponse {
                    id: agent.id,
                    name: agent.name,
                    preset_key: agent.preset_key,
                })
                .collect(),
        }),
    )
        .into_response())
}
