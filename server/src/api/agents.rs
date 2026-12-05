use crate::domain::Id;
use crate::api::auth::{pool_from_state, AuthUser};
use crate::connectors_runtime::ConnectorConfigError;
use crate::domain::agent::{Agent, AgentPreset, ThinkingLevel};
use crate::services::agent_health::{health_status_to_str, AgentHealthRegistry};
use crate::services::agent_service::{AgentError, AgentService};
use crate::AppState;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::get,
    Json, Router,
};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use time::format_description::well_known::Rfc3339;
pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/agent-presets", get(list_presets))
        .route("/api/agents", get(list_agents).post(create_agent))
        .route(
            "/api/agents/{agent_id}",
            get(get_agent).patch(update_agent).delete(delete_agent),
        )
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PresetResponse {
    id: Id,
    key: String,
    role: String,
    responsibilities: Vec<String>,
    system_prompt_template: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AgentResponse {
    id: Id,
    name: String,
    role: String,
    responsibilities: Vec<String>,
    system_prompt: String,
    connector: String,
    model_provider: Option<String>,
    model: Option<String>,
    thinking_level: Option<&'static str>,
    browser_actions_enabled: bool,
    browser_site_allowlist: Vec<String>,
    health: String,
    health_detail: Option<String>,
    enabled: bool,
    preset_source: Option<String>,
    created_at: String,
    updated_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    connector_turned_on: Option<ConnectorTurnedOnResponse>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ConnectorTurnedOnResponse {
    id: String,
    display_name: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PresetListResponse {
    items: Vec<PresetResponse>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AgentListResponse {
    items: Vec<AgentResponse>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateAgentBody {
    name: String,
    preset_id: Option<Id>,
    role: Option<String>,
    responsibilities: Option<Vec<String>>,
    system_prompt: Option<String>,
    connector: Option<String>,
    model_provider: Option<String>,
    model: Option<String>,
    thinking_level: Option<String>,
    browser_actions_enabled: Option<bool>,
    browser_site_allowlist: Option<Vec<String>>,
    enabled: Option<bool>,
}

fn deserialize_present_nullable<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Some(Option::<T>::deserialize(deserializer)?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateAgentBody {
    name: Option<String>,
    role: Option<String>,
    responsibilities: Option<Vec<String>>,
    system_prompt: Option<String>,
    connector: Option<String>,
    /// Missing keeps the saved provider. JSON `null` or `""` clears it.
    #[serde(default, deserialize_with = "deserialize_present_nullable")]
    model_provider: Option<Option<String>>,
    /// Missing keeps the saved model. JSON `null` or `""` clears it.
    #[serde(default, deserialize_with = "deserialize_present_nullable")]
    model: Option<Option<String>>,
    /// Missing keeps the saved level. JSON `null` or `""` clears it.
    #[serde(default, deserialize_with = "deserialize_present_nullable")]
    thinking_level: Option<Option<String>>,
    browser_actions_enabled: Option<bool>,
    browser_site_allowlist: Option<Vec<String>>,
    enabled: Option<bool>,
}

fn preset_to_response(preset: AgentPreset, templates: &HashMap<String, String>) -> PresetResponse {
    let system_prompt_template = templates.get(&preset.key).cloned().unwrap_or_default();
    PresetResponse {
        id: preset.id,
        key: preset.key,
        role: preset.role,
        responsibilities: preset.responsibilities,
        system_prompt_template,
    }
}

fn agent_to_response(agent: Agent, health: &AgentHealthRegistry) -> AgentResponse {
    agent_to_response_with_turn_on(agent, health, None)
}

fn agent_to_response_with_turn_on(
    agent: Agent,
    health: &AgentHealthRegistry,
    connector_turned_on: Option<ConnectorTurnedOnResponse>,
) -> AgentResponse {
    let record = health.get(agent.id);
    AgentResponse {
        id: agent.id,
        name: agent.name,
        role: agent.role,
        responsibilities: agent.responsibilities,
        system_prompt: agent.system_prompt,
        connector: agent.connector,
        model_provider: agent.model_provider,
        model: agent.model,
        thinking_level: agent.thinking_level.map(ThinkingLevel::as_str),
        browser_actions_enabled: agent.browser_actions_enabled,
        browser_site_allowlist: agent.browser_site_allowlist,
        health: health_status_to_str(record.status).into(),
        health_detail: record.detail,
        enabled: agent.enabled,
        preset_source: agent.preset_source,
        created_at: agent.created_at.format(&Rfc3339).unwrap_or_default(),
        updated_at: agent.updated_at.format(&Rfc3339).unwrap_or_default(),
        connector_turned_on,
    }
}

/// Turn a real connector on when an agent is saved with it. Mock and unknown
/// ids are left alone. `None` means nothing was switched on.
fn turn_on_for_save(
    state: &AppState,
    connector: Option<&str>,
) -> Result<Option<ConnectorTurnedOnResponse>, StatusCode> {
    let Some(id) = connector else {
        return Ok(None);
    };
    let Some(descriptor) = coppice_connectors::get(id) else {
        return Ok(None);
    };
    if descriptor.id == coppice_connectors::MOCK {
        return Ok(None);
    }
    match state.connectors.set_enabled(descriptor.id, true) {
        Ok(change) if change.changed => Ok(Some(ConnectorTurnedOnResponse {
            id: change.id.to_string(),
            display_name: change.display_name,
        })),
        Ok(_) => Ok(None),
        Err(ConnectorConfigError::Unknown | ConnectorConfigError::Mock) => Ok(None),
        Err(err) => {
            tracing::warn!(error = %err, connector = descriptor.id, "failed to turn connector on");
            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

fn map_error(err: AgentError) -> StatusCode {
    match err {
        AgentError::AgentNotFound | AgentError::PresetNotFound => StatusCode::NOT_FOUND,
        AgentError::Validation(_) => StatusCode::BAD_REQUEST,
        AgentError::KnowledgeProvenanceConflict => StatusCode::CONFLICT,
        AgentError::Database(_) => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

async fn list_presets(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
) -> Result<Json<PresetListResponse>, StatusCode> {
    let pool = pool_from_state(&state)?;
    let service = AgentService::new(pool);
    let presets = service.list_presets().await.map_err(map_error)?;
    Ok(Json(PresetListResponse {
        items: presets
            .into_iter()
            .map(|p| preset_to_response(p, &state.agent_templates))
            .collect(),
    }))
}

async fn list_agents(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
) -> Result<Json<AgentListResponse>, StatusCode> {
    let pool = pool_from_state(&state)?;
    let service = AgentService::new(pool);
    let agents = service.list_agents().await.map_err(map_error)?;
    Ok(Json(AgentListResponse {
        items: agents
            .into_iter()
            .map(|agent| agent_to_response(agent, &state.agent_health))
            .collect(),
    }))
}

async fn create_agent(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Json(body): Json<CreateAgentBody>,
) -> Result<(StatusCode, Json<AgentResponse>), StatusCode> {
    let pool = pool_from_state(&state)?;
    let service = AgentService::new(pool);
    let turned_on = turn_on_for_save(&state, body.connector.as_deref())?;

    let agent = if let Some(preset_id) = body.preset_id {
        let preset = service.get_preset(preset_id).await.map_err(map_error)?;
        let default_prompt = state
            .agent_templates
            .get(&preset.key)
            .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
        let system_prompt = body
            .system_prompt
            .as_deref()
            .unwrap_or(default_prompt.as_str());
        service
            .create_from_preset(
                preset_id,
                &body.name,
                system_prompt,
                body.connector.as_deref(),
                body.model_provider.as_deref(),
                body.model.as_deref(),
                body.thinking_level.as_deref(),
                body.enabled,
            )
            .await
            .map_err(map_error)?
    } else {
        let role = body.role.as_deref().ok_or(StatusCode::BAD_REQUEST)?;
        let system_prompt = body
            .system_prompt
            .as_deref()
            .ok_or(StatusCode::BAD_REQUEST)?;
        service
            .create(
                &body.name,
                role,
                body.responsibilities.as_deref().unwrap_or(&[]),
                system_prompt,
                body.connector.as_deref(),
                body.model_provider.as_deref(),
                body.model.as_deref(),
                body.thinking_level.as_deref(),
                body.enabled,
            )
            .await
            .map_err(map_error)?
    };

    // Create ignores browser fields in the insert (DB defaults). Apply them via update when set.
    let agent = if body.browser_actions_enabled.is_some() || body.browser_site_allowlist.is_some() {
        service
            .update(
                agent.id,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                body.browser_actions_enabled,
                body.browser_site_allowlist.as_deref(),
                None,
            )
            .await
            .map_err(map_error)?
    } else {
        agent
    };

    Ok((
        StatusCode::CREATED,
        Json(agent_to_response_with_turn_on(
            agent,
            &state.agent_health,
            turned_on,
        )),
    ))
}

async fn get_agent(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(agent_id): Path<Id>,
) -> Result<Json<AgentResponse>, StatusCode> {
    let pool = pool_from_state(&state)?;
    let service = AgentService::new(pool);
    let agent = service.get(agent_id).await.map_err(map_error)?;
    Ok(Json(agent_to_response(agent, &state.agent_health)))
}

async fn update_agent(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(agent_id): Path<Id>,
    Json(body): Json<UpdateAgentBody>,
) -> Result<Json<AgentResponse>, StatusCode> {
    let pool = pool_from_state(&state)?;
    let service = AgentService::new(pool);
    let turned_on = if body.connector.is_some() {
        turn_on_for_save(&state, body.connector.as_deref())?
    } else {
        None
    };
    let agent = service
        .update(
            agent_id,
            body.name.as_deref(),
            body.role.as_deref(),
            body.responsibilities.as_deref(),
            body.system_prompt.as_deref(),
            body.connector.as_deref(),
            body.model_provider.as_ref().map(|value| value.as_deref()),
            body.model.as_ref().map(|value| value.as_deref()),
            body.thinking_level.as_ref().map(|value| value.as_deref()),
            body.browser_actions_enabled,
            body.browser_site_allowlist.as_deref(),
            body.enabled,
        )
        .await
        .map_err(map_error)?;
    Ok(Json(agent_to_response_with_turn_on(
        agent,
        &state.agent_health,
        turned_on,
    )))
}

async fn delete_agent(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(agent_id): Path<Id>,
) -> Result<StatusCode, StatusCode> {
    let pool = pool_from_state(&state)?;
    let service = AgentService::new(pool);
    service.delete(agent_id).await.map_err(map_error)?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::UpdateAgentBody;

    #[test]
    fn null_model_fields_are_present_and_clear() {
        let body: UpdateAgentBody =
            serde_json::from_str(r#"{"model":null,"modelProvider":null}"#).unwrap();
        assert_eq!(body.model, Some(None));
        assert_eq!(body.model_provider, Some(None));
    }

    #[test]
    fn omitted_model_fields_stay_absent() {
        let body: UpdateAgentBody = serde_json::from_str(r#"{"name":"Ada"}"#).unwrap();
        assert_eq!(body.model, None);
        assert_eq!(body.model_provider, None);
        assert_eq!(body.name.as_deref(), Some("Ada"));
    }

    #[test]
    fn blank_model_fields_are_present() {
        let body: UpdateAgentBody =
            serde_json::from_str(r#"{"model":"","modelProvider":"  "}"#).unwrap();
        assert_eq!(body.model, Some(Some(String::new())));
        assert_eq!(body.model_provider, Some(Some("  ".to_string())));
    }
}
