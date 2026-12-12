use crate::domain::Id;
use crate::api::auth::{pool_from_state, AuthUser};
use crate::mcp::proxy::{McpServerPool, ServerHealth, ServerKey};
use crate::middleware::admin::AdminUser;
use crate::plugins::capability::{McpServerEntry, McpServerTransport};
use crate::plugins::git_install;
use crate::plugins::manifest::{ExternalSource, MarketplaceRef};
use crate::plugins::placeholders::{placeholder_keys, setting_sources, SettingSource};
use crate::services::plugin_publish_service::{PluginPublishError, PluginPublishService};
use crate::services::plugin_service::{
    PluginAgentAssignment, PluginDir, PluginError, PluginInstall, PluginRow, PluginService,
    ServerTestOutcome, ServerTestResult,
};
use crate::services::plugin_settings_service::{PluginSettingsError, PluginSettingsService};
use crate::AppState;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, patch, post, put},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgPool;
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;
pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/plugin-dirs", get(list_dirs).post(add_dir))
        .route(
            "/api/plugin-dirs/{dir_id}",
            patch(move_dir).delete(remove_dir),
        )
        .route("/api/plugins", get(list_plugins))
        .route("/api/plugins/rescan", post(rescan))
        .route("/api/plugins/install", post(install))
        .route("/api/plugins/mcp-servers", post(create_mcp_server))
        .route(
            "/api/plugins/{plugin_id}",
            get(get_plugin).patch(set_enabled),
        )
        .route("/api/plugins/{plugin_id}/update", post(update))
        .route("/api/plugins/{plugin_id}/settings", put(set_settings))
        .route("/api/plugins/{plugin_id}/test", post(test_plugin))
        .route(
            "/api/plugins/{plugin_id}/skills/{skill}",
            put(set_skill_enabled),
        )
        .route(
            "/api/plugins/{plugin_id}/agents",
            get(get_plugin_agents).put(set_plugin_agents),
        )
        .route("/api/plugins/{plugin_id}/publish", post(publish_plugin))
        .route("/api/plugin-installs/{install_id}", get(get_install))
        .route(
            "/api/agents/{agent_id}/plugins",
            get(get_agent_plugins).put(set_agent_plugins),
        )
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PluginDirResponse {
    id: Id,
    path: String,
    position: i32,
    is_default: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PluginResponse {
    id: Id,
    plugin_dir_id: Id,
    rel_path: String,
    name: String,
    version: String,
    description: String,
    source: String,
    git_url: Option<String>,
    git_ref: Option<String>,
    git_commit: Option<String>,
    git_root: Option<String>,
    status: String,
    error: Option<String>,
    enabled: bool,
    marketplace: Option<MarketplaceRef>,
    external: Option<ExternalSource>,
    skills: Vec<SkillResponse>,
    mcp_servers: Vec<McpServerResponse>,
    unsupported: Vec<String>,
    settings: Vec<PluginSettingResponse>,
    agent_access: String,
    agent_ids: Vec<Id>,
    /// True when an accepted `plugin_builds` row links to this plugin.
    builder_made: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    publish_target: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SkillResponse {
    name: String,
    description: String,
    rel_path: String,
    error: Option<String>,
    enabled: bool,
}

/// Commands, env, URLs, and headers can carry secrets and are never exposed.
#[derive(Serialize)]
struct McpServerResponse {
    name: String,
    kind: String,
    health: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PluginTestResponse {
    servers: Vec<ServerTestResponse>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ServerTestResponse {
    name: String,
    kind: String,
    status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    tools: Vec<TestedToolResponse>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TestedToolResponse {
    name: String,
    exposed_name: String,
    description: String,
    read_only: bool,
}

/// Setting values are write-only; `source` comes from presence only.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PluginSettingResponse {
    key: String,
    configured: bool,
    source: &'static str,
    needs_reentry: bool,
}

#[derive(Deserialize)]
struct SettingsBody {
    values: BTreeMap<String, String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PluginInstallResponse {
    id: Id,
    plugin_dir_id: Id,
    kind: String,
    git_url: String,
    git_ref: Option<String>,
    plugin_id: Option<Id>,
    plugin_ids: Vec<Id>,
    status: String,
    error: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InstallBody {
    git_url: String,
    #[serde(rename = "ref")]
    git_ref: Option<String>,
    plugin_dir_id: Id,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateMcpServerBody {
    name: String,
    url: String,
    #[serde(default)]
    headers: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct AddDirBody {
    path: String,
}

#[derive(Deserialize)]
struct MoveDirBody {
    position: i32,
}

#[derive(Deserialize)]
struct SetEnabledBody {
    enabled: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AgentPluginsBody {
    plugin_ids: Vec<Id>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PluginAgentsBody {
    mode: String,
    agent_ids: Vec<Id>,
}

pub(crate) struct ApiError(StatusCode, String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

impl From<PluginError> for ApiError {
    fn from(err: PluginError) -> Self {
        let status = match &err {
            PluginError::NotFound | PluginError::AgentNotFound | PluginError::InstallNotFound => {
                StatusCode::NOT_FOUND
            }
            PluginError::Validation(_) => StatusCode::BAD_REQUEST,
            PluginError::Conflict(_) => StatusCode::CONFLICT,
            PluginError::Db(_) | PluginError::Io(_) | PluginError::Settings(_) => {
                tracing::error!(error = %err, "plugin request failed");
                return ApiError(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "An internal error occurred.".into(),
                );
            }
        };
        ApiError(status, err.to_string())
    }
}

impl From<PluginSettingsError> for ApiError {
    fn from(err: PluginSettingsError) -> Self {
        match err {
            PluginSettingsError::UnknownKey(_) => {
                ApiError(StatusCode::BAD_REQUEST, err.to_string())
            }
            PluginSettingsError::Secret(_) | PluginSettingsError::Db(_) => {
                tracing::error!(error = %err, "plugin settings request failed");
                ApiError(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "An internal error occurred.".into(),
                )
            }
        }
    }
}

impl From<StatusCode> for ApiError {
    fn from(status: StatusCode) -> Self {
        ApiError(status, status.canonical_reason().unwrap_or("error").into())
    }
}

impl From<PluginPublishError> for ApiError {
    fn from(err: PluginPublishError) -> Self {
        match err {
            PluginPublishError::Validation(msg) => ApiError(StatusCode::BAD_REQUEST, msg),
            PluginPublishError::Conflict(msg) => ApiError(StatusCode::CONFLICT, msg),
            PluginPublishError::Unreachable(msg) => ApiError(StatusCode::BAD_GATEWAY, msg),
            PluginPublishError::NotFound => ApiError(StatusCode::NOT_FOUND, err.to_string()),
            PluginPublishError::NotBuilderMade => {
                ApiError(StatusCode::FORBIDDEN, err.to_string())
            }
            PluginPublishError::Plugin(e) => e.into(),
            PluginPublishError::Db(_) | PluginPublishError::Io(_) => {
                tracing::error!(error = %err, "plugin publish failed");
                ApiError(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "An internal error occurred.".into(),
                )
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PublishBody {
    url: String,
    #[serde(default)]
    confirm_suffix: bool,
}

/// Refreshes the skill catalog and stops the MCP servers of plugins that are no
/// longer `ok` (missing, invalid, shadowed, or removed). The mutation has already
/// committed, so failures are logged rather than reported.
async fn sync_plugins(service: &PluginService<'_>, state: &AppState) {
    if let Err(err) = service.refresh_catalog(&state.skills).await {
        tracing::error!(error = %err, "failed to refresh plugin skill catalog");
    }
    stop_unusable_servers(service, state).await;
}

pub(crate) async fn stop_unusable_servers(service: &PluginService<'_>, state: &AppState) {
    match service.ok_plugin_ids().await {
        Ok(ok) => state.plugin_mcp.retain_plugins(&ok).await,
        Err(err) => tracing::error!(error = %err, "failed to list ok plugins"),
    }
}

fn dir_response(dir: PluginDir) -> PluginDirResponse {
    PluginDirResponse {
        id: dir.id,
        path: dir.path,
        position: dir.position,
        is_default: dir.is_default,
    }
}

/// A plugin without a manifest has no setting keys.
fn allowed_setting_keys(plugin: &PluginRow) -> BTreeSet<String> {
    plugin
        .manifest
        .as_ref()
        .map(|m| placeholder_keys(&m.mcp_servers))
        .unwrap_or_default()
}

fn server_health(mcp: &McpServerPool, plugin_id: Id, entry: &McpServerEntry) -> &'static str {
    if let McpServerTransport::Unsupported { .. } = entry.transport {
        return ServerHealth::Stopped.as_str();
    }
    mcp.health(&ServerKey {
        plugin_id,
        server: entry.name.clone(),
    })
    .as_str()
}

fn plugin_response(
    plugin: PluginRow,
    configured: &BTreeSet<String>,
    reentry: &BTreeSet<String>,
    mcp: &McpServerPool,
    agent_ids: &[Id],
    builder_made: bool,
    publish_target: Option<String>,
) -> PluginResponse {
    let entries = plugin
        .manifest
        .as_ref()
        .map(|m| m.mcp_servers.as_slice())
        .unwrap_or_default();
    let settings = setting_sources(entries, configured, &|name| std::env::var(name).ok())
        .into_iter()
        .map(|(key, source)| PluginSettingResponse {
            needs_reentry: reentry.contains(&key),
            key,
            configured: source == SettingSource::Setting,
            source: source.as_str(),
        })
        .collect();
    let disabled = &plugin.disabled_skills;
    let (skills, mcp_servers, unsupported, marketplace, external) = plugin
        .manifest
        .map(|m| {
            let skills = m
                .skills
                .into_iter()
                .map(|s| SkillResponse {
                    enabled: !disabled.contains(&s.name),
                    name: s.name,
                    description: s.description,
                    rel_path: s.rel_path,
                    error: s.error,
                })
                .collect();
            let mcp_servers = m
                .mcp_servers
                .iter()
                .map(|s| McpServerResponse {
                    name: s.name.clone(),
                    kind: s.api_kind().to_string(),
                    health: server_health(mcp, plugin.id, s),
                })
                .collect();
            let unsupported = m.unsupported.into_iter().map(|u| u.key).collect();
            (skills, mcp_servers, unsupported, m.marketplace, m.external)
        })
        .unwrap_or_default();
    PluginResponse {
        id: plugin.id,
        plugin_dir_id: plugin.plugin_dir_id,
        rel_path: plugin.rel_path,
        name: plugin.name,
        version: plugin.version,
        description: plugin.description,
        source: plugin.source,
        git_url: plugin.git_url,
        git_ref: plugin.git_ref,
        git_commit: plugin.git_commit,
        git_root: plugin.git_root,
        status: plugin.status,
        error: plugin.error,
        enabled: plugin.enabled,
        marketplace,
        external,
        skills,
        mcp_servers,
        unsupported,
        settings,
        agent_ids: if plugin.agent_access == "all" {
            Vec::new()
        } else {
            agent_ids.to_vec()
        },
        agent_access: plugin.agent_access,
        builder_made,
        publish_target,
    }
}

pub(crate) async fn single_response(
    state: &AppState,
    pool: &PgPool,
    plugin: PluginRow,
) -> Result<Json<PluginResponse>, ApiError> {
    let settings = PluginSettingsService::new(pool, &state.secret_store);
    let configured = settings.configured_keys(plugin.id).await?;
    let reentry = settings.reentry_keys(plugin.id).await?;
    let members = PluginService::new(pool)
        .explicit_members(&[plugin.id])
        .await?;
    let agent_ids = members.get(&plugin.id).cloned().unwrap_or_default();
    let publisher = publish_service(state, pool);
    let build = publisher.accepted_build_for_plugin(plugin.id).await?;
    let (builder_made, publish_target) = match build {
        Some((_, _, target)) => (true, target),
        None => (false, None),
    };
    Ok(Json(plugin_response(
        plugin,
        &configured,
        &reentry,
        &state.plugin_mcp,
        &agent_ids,
        builder_made,
        publish_target,
    )))
}

fn publish_service<'a>(state: &AppState, pool: &'a PgPool) -> PluginPublishService<'a> {
    PluginPublishService::new(
        pool,
        std::path::PathBuf::from(&state.config.agent.worktrees_path),
        state.config.plugins.allow_file_git_urls,
        Duration::from_secs(state.config.plugins.git_timeout_secs),
        state.config.git.push_enabled,
    )
}

async fn plugins_response(
    state: &AppState,
    pool: &PgPool,
    plugins: Vec<PluginRow>,
) -> Result<Json<Vec<PluginResponse>>, ApiError> {
    let settings = PluginSettingsService::new(pool, &state.secret_store);
    let configured = settings.configured_keys_by_plugin().await?;
    let reentry = settings.reentry_keys_by_plugin().await?;
    let ids: Vec<Id> = plugins.iter().map(|plugin| plugin.id).collect();
    let members = PluginService::new(pool).explicit_members(&ids).await?;
    let builder_targets = publish_service(state, pool)
        .builder_made_targets(&ids)
        .await?;
    let none = BTreeSet::new();
    let no_agents = Vec::new();
    Ok(Json(
        plugins
            .into_iter()
            .map(|p| {
                let keys = configured.get(&p.id).unwrap_or(&none);
                let again = reentry.get(&p.id).unwrap_or(&none);
                let agent_ids = members.get(&p.id).unwrap_or(&no_agents);
                let (made, target) = match builder_targets.get(&p.id) {
                    Some(t) => (true, t.clone()),
                    None => (false, None),
                };
                plugin_response(p, keys, again, &state.plugin_mcp, agent_ids, made, target)
            })
            .collect(),
    ))
}

pub(crate) fn install_response(install: PluginInstall) -> Json<PluginInstallResponse> {
    Json(PluginInstallResponse {
        id: install.id,
        plugin_dir_id: install.plugin_dir_id,
        kind: install.kind,
        git_url: install.git_url,
        git_ref: install.git_ref,
        plugin_id: install.plugin_id,
        plugin_ids: install.plugin_ids,
        status: install.status,
        error: install.error,
    })
}

/// Runs `job` in the background, then records its outcome; nothing borrowed
/// from the request may be captured. A successful update stops the MCP servers
/// of every plugin from the clone — `updated` plus those the finished install
/// records — so they restart from the new checkout; the rescan may also have
/// taken other plugins out of `ok`.
fn spawn_git_job<F>(
    state: Arc<AppState>,
    install_id: Id,
    dest_rel: String,
    updated: Vec<Id>,
    job: F,
) where
    F: Future<Output = Result<String, String>> + Send + 'static,
{
    tokio::spawn(async move {
        let result = job.await;
        let succeeded = result.is_ok();
        let Some(pool) = state.db.as_ref() else {
            return;
        };
        let service = PluginService::new(pool);
        service
            .complete_git_job(install_id, result, &dest_rel, &state.skills)
            .await;
        if succeeded && !updated.is_empty() {
            let mut stop: BTreeSet<Id> = updated.into_iter().collect();
            match service.get_install(install_id).await {
                Ok(install) => stop.extend(install.plugin_ids),
                Err(err) => tracing::error!(error = %err, "failed to read finished plugin update"),
            }
            for plugin_id in stop {
                state.plugin_mcp.stop_plugin(plugin_id).await;
            }
        }
        stop_unusable_servers(&service, &state).await;
    });
}

fn folder_name(path: &std::path::Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

async fn create_mcp_server(
    State(state): State<Arc<AppState>>,
    AdminUser(_): AdminUser,
    Json(body): Json<CreateMcpServerBody>,
) -> Result<(StatusCode, Json<PluginResponse>), ApiError> {
    let pool = pool_from_state(&state)?;
    let service = PluginService::new(pool);
    let plugin = service
        .create_mcp_server(&state.secret_store, &body.name, &body.url, body.headers)
        .await?;
    sync_plugins(&service, &state).await;
    let Json(response) = single_response(&state, pool, plugin).await?;
    Ok((StatusCode::CREATED, Json(response)))
}

async fn install(
    State(state): State<Arc<AppState>>,
    AdminUser(_): AdminUser,
    Json(body): Json<InstallBody>,
) -> Result<(StatusCode, Json<PluginInstallResponse>), ApiError> {
    let pool = pool_from_state(&state)?;
    let cfg = &state.config.plugins;
    let (install, dest) = PluginService::new(pool)
        .start_install(
            &body.git_url,
            body.git_ref.as_deref(),
            body.plugin_dir_id,
            cfg,
        )
        .await?;
    let (url, git_ref) = (install.git_url.clone(), install.git_ref.clone());
    let (allow_file, timeout) = (
        cfg.allow_file_git_urls,
        Duration::from_secs(cfg.git_timeout_secs),
    );
    let dest_rel = folder_name(&dest);
    let job = async move {
        git_install::clone(&url, git_ref.as_deref(), &dest, allow_file, timeout).await
    };
    spawn_git_job(state.clone(), install.id, dest_rel, Vec::new(), job);
    Ok((StatusCode::ACCEPTED, install_response(install)))
}

async fn update(
    State(state): State<Arc<AppState>>,
    AdminUser(_): AdminUser,
    Path(plugin_id): Path<Id>,
) -> Result<(StatusCode, Json<PluginInstallResponse>), ApiError> {
    let pool = pool_from_state(&state)?;
    let cfg = &state.config.plugins;
    let (install, root, git_root) = PluginService::new(pool).start_update(plugin_id).await?;
    let (git_ref, updated) = (install.git_ref.clone(), install.plugin_ids.clone());
    let (allow_file, timeout) = (
        cfg.allow_file_git_urls,
        Duration::from_secs(cfg.git_timeout_secs),
    );
    let job =
        async move { git_install::update(&root, git_ref.as_deref(), allow_file, timeout).await };
    spawn_git_job(state.clone(), install.id, git_root, updated, job);
    Ok((StatusCode::ACCEPTED, install_response(install)))
}

async fn get_install(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(install_id): Path<Id>,
) -> Result<Json<PluginInstallResponse>, ApiError> {
    let pool = pool_from_state(&state)?;
    let install = PluginService::new(pool).get_install(install_id).await?;
    Ok(install_response(install))
}

async fn list_dirs(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
) -> Result<Json<Vec<PluginDirResponse>>, ApiError> {
    let pool = pool_from_state(&state)?;
    let dirs = PluginService::new(pool).list_dirs().await?;
    Ok(Json(dirs.into_iter().map(dir_response).collect()))
}

async fn add_dir(
    State(state): State<Arc<AppState>>,
    AdminUser(_): AdminUser,
    Json(body): Json<AddDirBody>,
) -> Result<(StatusCode, Json<PluginDirResponse>), ApiError> {
    let pool = pool_from_state(&state)?;
    let service = PluginService::new(pool);
    let dir = service
        .add_dir(
            &body.path,
            std::path::Path::new(&state.config.plugins.marketplaces_dir),
        )
        .await?;
    sync_plugins(&service, &state).await;
    Ok((StatusCode::CREATED, Json(dir_response(dir))))
}

async fn move_dir(
    State(state): State<Arc<AppState>>,
    AdminUser(_): AdminUser,
    Path(dir_id): Path<Id>,
    Json(body): Json<MoveDirBody>,
) -> Result<Json<Vec<PluginDirResponse>>, ApiError> {
    let pool = pool_from_state(&state)?;
    let service = PluginService::new(pool);
    let dirs = service.move_dir(dir_id, body.position).await?;
    sync_plugins(&service, &state).await;
    Ok(Json(dirs.into_iter().map(dir_response).collect()))
}

async fn remove_dir(
    State(state): State<Arc<AppState>>,
    AdminUser(_): AdminUser,
    Path(dir_id): Path<Id>,
) -> Result<StatusCode, ApiError> {
    let pool = pool_from_state(&state)?;
    let service = PluginService::new(pool);
    service.remove_dir(dir_id).await?;
    sync_plugins(&service, &state).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn rescan(
    State(state): State<Arc<AppState>>,
    AdminUser(_): AdminUser,
) -> Result<Json<Vec<PluginResponse>>, ApiError> {
    let pool = pool_from_state(&state)?;
    let service = PluginService::new(pool);
    let plugins = service.rescan().await?;
    sync_plugins(&service, &state).await;
    plugins_response(&state, pool, plugins).await
}

async fn list_plugins(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
) -> Result<Json<Vec<PluginResponse>>, ApiError> {
    let pool = pool_from_state(&state)?;
    let plugins = PluginService::new(pool).list_plugins().await?;
    plugins_response(&state, pool, plugins).await
}

async fn get_plugin(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(plugin_id): Path<Id>,
) -> Result<Json<PluginResponse>, ApiError> {
    let pool = pool_from_state(&state)?;
    let plugin = PluginService::new(pool).get_plugin(plugin_id).await?;
    single_response(&state, pool, plugin).await
}

async fn set_settings(
    State(state): State<Arc<AppState>>,
    AdminUser(_): AdminUser,
    Path(plugin_id): Path<Id>,
    Json(body): Json<SettingsBody>,
) -> Result<Json<PluginResponse>, ApiError> {
    let pool = pool_from_state(&state)?;
    let plugin = PluginService::new(pool).get_plugin(plugin_id).await?;
    PluginSettingsService::new(pool, &state.secret_store)
        .set(plugin_id, &allowed_setting_keys(&plugin), body.values)
        .await?;
    single_response(&state, pool, plugin).await
}

async fn test_plugin(
    State(state): State<Arc<AppState>>,
    AdminUser(_): AdminUser,
    Path(plugin_id): Path<Id>,
) -> Result<Json<PluginTestResponse>, ApiError> {
    let pool = pool_from_state(&state)?;
    let service = PluginService::new(pool);
    let results = service
        .test_servers(plugin_id, &state.secret_store, &state.plugin_mcp)
        .await?;
    if !service.get_plugin(plugin_id).await?.enabled {
        state.plugin_mcp.stop_plugin(plugin_id).await;
    }
    Ok(Json(PluginTestResponse {
        servers: results.into_iter().map(server_test_response).collect(),
    }))
}

fn server_test_response(result: ServerTestResult) -> ServerTestResponse {
    let (status, error, tools) = match result.outcome {
        ServerTestOutcome::Ok(tools) => ("ok", None, tools),
        ServerTestOutcome::Error(error) => ("error", Some(error), Vec::new()),
        ServerTestOutcome::Unsupported { error } => ("unsupported", error, Vec::new()),
    };
    ServerTestResponse {
        name: result.name,
        kind: result.kind,
        status,
        error,
        tools: tools
            .into_iter()
            .map(|t| TestedToolResponse {
                name: t.name,
                exposed_name: t.exposed_name,
                description: t.description,
                read_only: t.read_only,
            })
            .collect(),
    }
}

async fn publish_plugin(
    State(state): State<Arc<AppState>>,
    AdminUser(_): AdminUser,
    Path(plugin_id): Path<Id>,
    Json(body): Json<PublishBody>,
) -> Result<Response, ApiError> {
    let pool = pool_from_state(&state)?;
    let plugins = PluginService::new(pool);
    let publisher = publish_service(&state, pool);
    let name = plugins.get_plugin(plugin_id).await?.name;
    match publisher
        .publish_for_plugin(plugin_id, &body.url, body.confirm_suffix, &plugins)
        .await
    {
        Ok(result) => Ok(Json(result).into_response()),
        Err(PluginPublishError::Conflict(msg)) => {
            let suggested = crate::services::plugin_publish_service::publish_branch_suffix(&name);
            Ok((
                StatusCode::CONFLICT,
                Json(json!({
                    "error": msg,
                    "suggestedBranch": suggested,
                    "status": "failed",
                })),
            )
                .into_response())
        }
        Err(err) => Err(err.into()),
    }
}

async fn set_enabled(
    State(state): State<Arc<AppState>>,
    AdminUser(_): AdminUser,
    Path(plugin_id): Path<Id>,
    Json(body): Json<SetEnabledBody>,
) -> Result<Json<PluginResponse>, ApiError> {
    let pool = pool_from_state(&state)?;
    let service = PluginService::new(pool);
    let plugin = service.set_enabled(plugin_id, body.enabled).await?;
    if !plugin.enabled {
        state.skills.remove_plugin(plugin.id).await;
        state.plugin_mcp.stop_plugin(plugin.id).await;
    }
    sync_plugins(&service, &state).await;
    single_response(&state, pool, plugin).await
}

async fn set_skill_enabled(
    State(state): State<Arc<AppState>>,
    AdminUser(_): AdminUser,
    Path((plugin_id, skill)): Path<(Id, String)>,
    Json(body): Json<SetEnabledBody>,
) -> Result<Json<PluginResponse>, ApiError> {
    let pool = pool_from_state(&state)?;
    let service = PluginService::new(pool);
    let plugin = service
        .set_skill_enabled(plugin_id, &skill, body.enabled)
        .await?;
    if let Err(err) = service.refresh_catalog(&state.skills).await {
        tracing::error!(error = %err, "failed to refresh plugin skill catalog");
    }
    single_response(&state, pool, plugin).await
}

fn assignment_body(assignment: PluginAgentAssignment) -> Json<PluginAgentsBody> {
    Json(PluginAgentsBody {
        mode: assignment.mode,
        agent_ids: assignment.agent_ids,
    })
}

async fn get_plugin_agents(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(plugin_id): Path<Id>,
) -> Result<Json<PluginAgentsBody>, ApiError> {
    let pool = pool_from_state(&state)?;
    let assignment = PluginService::new(pool)
        .plugin_assignment(plugin_id)
        .await?;
    Ok(assignment_body(assignment))
}

async fn set_plugin_agents(
    State(state): State<Arc<AppState>>,
    AdminUser(_): AdminUser,
    Path(plugin_id): Path<Id>,
    Json(body): Json<PluginAgentsBody>,
) -> Result<Json<PluginAgentsBody>, ApiError> {
    let pool = pool_from_state(&state)?;
    let assignment = PluginService::new(pool)
        .set_plugin_agents(plugin_id, &body.mode, &body.agent_ids)
        .await?;
    Ok(assignment_body(assignment))
}

async fn get_agent_plugins(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(agent_id): Path<Id>,
) -> Result<Json<AgentPluginsBody>, ApiError> {
    let pool = pool_from_state(&state)?;
    let plugin_ids = PluginService::new(pool).agent_plugin_ids(agent_id).await?;
    Ok(Json(AgentPluginsBody { plugin_ids }))
}

async fn set_agent_plugins(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(agent_id): Path<Id>,
    Json(body): Json<AgentPluginsBody>,
) -> Result<Json<AgentPluginsBody>, ApiError> {
    let pool = pool_from_state(&state)?;
    let plugin_ids = PluginService::new(pool)
        .set_agent_plugins(agent_id, &body.plugin_ids)
        .await?;
    Ok(Json(AgentPluginsBody { plugin_ids }))
}
