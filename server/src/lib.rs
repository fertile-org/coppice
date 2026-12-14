pub mod agent_templates;
pub mod api;
pub mod config;
pub mod connectors_runtime;
pub mod copy;
pub mod crypto;
pub mod db;
#[cfg(unix)]
pub mod desktop;
pub mod domain;
pub mod events;
pub mod host_env;
pub mod knowledge;
pub mod logs;
pub mod mcp;
pub mod middleware;
pub mod plugins;
pub mod process_tree;
pub mod providers;
pub mod sandbox;
pub mod serve;
pub mod services;
pub mod sessions;
pub mod static_web;
pub mod storage;
pub mod util;
pub mod workers;

use axum::Router;
use sqlx::PgPool;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use storage::AttachmentStore;

pub use config::AppConfig;

#[derive(Clone)]
pub struct AppState {
    pub config: AppConfig,
    /// Connection string for new backup commands and the next Postgres password change.
    /// Updated when Replace keys changes the database password. Clones share it.
    pub database_url: Arc<RwLock<String>>,
    pub db: Option<PgPool>,
    pub attachments: AttachmentStore,
    /// Connector enablement and the provider registry. Rebuilt when a connector
    /// is turned on or off, without restarting the process.
    pub connectors: Arc<crate::connectors_runtime::ConnectorsRuntime>,
    pub agent_health: Arc<crate::services::agent_health::AgentHealthRegistry>,
    pub run_streams: Arc<crate::sessions::run_registry::RunStreamRegistry>,
    pub event_bus: Arc<crate::events::bus::EventBus>,
    pub opencode_runs: Arc<crate::sessions::opencode_run_server::OpenCodeRunServers>,
    pub agent_templates: HashMap<String, String>,
    pub secret_store: crate::crypto::SecretStore,
    pub skills: Arc<crate::plugins::skills::SkillCatalog>,
    pub tools: Arc<crate::mcp::registry::ToolRegistry>,
    /// Shared desktop browser bridge client (same Arc as in `tools`), when env is set.
    pub browser: Option<Arc<crate::mcp::browser_source::BrowserToolSource>>,
    pub plugin_mcp: Arc<crate::mcp::proxy::McpServerPool>,
    pub connector_probes: Arc<crate::services::connector_probe_service::ConnectorProbes>,
    /// Shared per-connector in-flight counts. `AppState` is `Clone`; workers
    /// must see the same counters.
    pub connector_slots: Arc<crate::workers::connector_slots::ConnectorSlots>,
    /// Parsed marketplace catalogs, shared across list/refresh.
    pub marketplace: Arc<crate::services::marketplace_service::MarketplaceCatalog>,
    /// One lock per repo id, held across a ticket merge and the push after it.
    pub git_chain_locks: crate::services::git_chain::GitChainLocks,
    /// Folder-name → disk size for the Repositories → Worktrees tab.
    pub worktree_sizes: Arc<crate::services::worktree_admin_service::WorktreeSizeCache>,
    /// Live agent job worker cap (`agent.worker_count`); resized on Settings save.
    pub worker_pool: Arc<crate::workers::WorkerPool>,
}

impl AppState {
    pub fn worker_pool_from_config(config: &AppConfig) -> Arc<crate::workers::WorkerPool> {
        crate::workers::WorkerPool::new(config.agent.worker_count)
    }

    pub fn share_database_url(url: &str) -> Arc<RwLock<String>> {
        Arc::new(RwLock::new(url.to_string()))
    }

    pub fn database_url(&self) -> String {
        self.database_url
            .read()
            .unwrap_or_else(|err| err.into_inner())
            .clone()
    }

    pub fn set_database_url(&self, url: String) {
        *self
            .database_url
            .write()
            .unwrap_or_else(|err| err.into_inner()) = url;
    }

    pub fn attachment_store_from_config(config: &AppConfig) -> AttachmentStore {
        AttachmentStore::new(
            &config.storage.artifacts_dir,
            config.storage.max_upload_bytes,
        )
    }

    pub fn connector_registry_from_config(
        config: &AppConfig,
        opencode_runs: Arc<crate::sessions::opencode_run_server::OpenCodeRunServers>,
    ) -> Arc<crate::providers::ConnectorRegistry> {
        Arc::new(crate::providers::ConnectorRegistry::from_config(
            config,
            opencode_runs,
        ))
    }

    pub fn connectors_runtime(
        config: &AppConfig,
        opencode_runs: Arc<crate::sessions::opencode_run_server::OpenCodeRunServers>,
    ) -> Arc<crate::connectors_runtime::ConnectorsRuntime> {
        Arc::new(crate::connectors_runtime::ConnectorsRuntime::new(
            config.clone(),
            opencode_runs,
            None,
        ))
    }

    pub fn test_opencode_runs() -> Arc<crate::sessions::opencode_run_server::OpenCodeRunServers> {
        crate::sessions::opencode_run_server::OpenCodeRunServers::new(
            crate::providers::descriptor(coppice_connectors::OPENCODE)
                .expect("opencode descriptor")
                .binary
                .into(),
            "127.0.0.1".into(),
        )
    }

    /// Writes the embedded built-in plugins into `config.mcp.builtin_plugins_dir`
    /// and loads the skill catalog from there. Called once at startup.
    pub fn builtin_skills_from_config(
        config: &AppConfig,
    ) -> anyhow::Result<Arc<crate::plugins::skills::SkillCatalog>> {
        let dir = std::path::Path::new(&config.mcp.builtin_plugins_dir);
        crate::plugins::builtin::materialize_builtin(dir).map_err(|e| {
            anyhow::anyhow!("failed to write built-in plugins to {}: {e}", dir.display())
        })?;
        Ok(Arc::new(crate::plugins::skills::load_builtin(dir)?))
    }

    /// Records the default plugin dir and the built-in plugin dir (fatal on
    /// failure), scans all plugin dirs and loads enabled plugin skills; scan
    /// failures are logged so the server still starts.
    pub async fn init_plugins(
        db: &PgPool,
        config: &AppConfig,
        skills: &crate::plugins::skills::SkillCatalog,
    ) -> anyhow::Result<()> {
        let service = crate::services::plugin_service::PluginService::new(db);
        service
            .ensure_default_dir(
                &config.plugins.dir,
                std::path::Path::new(&config.plugins.marketplaces_dir),
            )
            .await
            .map_err(|e| {
                anyhow::anyhow!(
                    "failed to set up default plugin dir {}: {e}",
                    config.plugins.dir
                )
            })?;
        let builtin = service
            .ensure_dir(&config.mcp.builtin_plugins_dir)
            .await
            .map_err(|e| {
                anyhow::anyhow!(
                    "failed to register built-in plugin dir {}: {e}",
                    config.mcp.builtin_plugins_dir
                )
            })?;
        if let Err(err) = service.rescan_with_builtin(Some(builtin.id)).await {
            tracing::warn!(error = %err, "plugin scan failed");
        }
        if let Err(err) = service.refresh_catalog(skills).await {
            tracing::warn!(error = %err, "loading plugin skills failed");
        }
        Ok(())
    }

    /// Seeds the built-in Coppice marketplace source and refreshes its catalog
    /// in `plugins.marketplaces_dir`. Fails when that cache sits inside the
    /// default or any registered plugin dir. Call after `init_plugins`, which
    /// creates the default dir.
    pub async fn init_marketplace(db: &PgPool, config: &AppConfig) -> anyhow::Result<()> {
        let cache = std::path::Path::new(&config.plugins.marketplaces_dir);
        std::fs::create_dir_all(cache).map_err(|e| {
            anyhow::anyhow!("failed to create marketplaces dir {}: {e}", cache.display())
        })?;
        crate::services::marketplace_service::MarketplaceService::new(db)
            .seed_builtin(cache)
            .await
            .map_err(|e| anyhow::anyhow!("failed to seed marketplace: {e}"))
    }

    /// Built-in skills materialized once into a process-lifetime temp dir, so
    /// tests never write into the repo or a configured plugins dir.
    pub fn test_skills() -> Arc<crate::plugins::skills::SkillCatalog> {
        static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
        let dir = DIR.get_or_init(|| {
            let dir = tempfile::tempdir().expect("builtin plugins tempdir");
            crate::plugins::builtin::materialize_builtin(dir.path()).expect("materialize builtins");
            dir
        });
        Arc::new(crate::plugins::skills::load_builtin(dir.path()).expect("load builtins"))
    }

    pub fn plugin_mcp_from_config(config: &AppConfig) -> Arc<crate::mcp::proxy::McpServerPool> {
        let pool_config = crate::mcp::proxy::PoolConfig::from_plugins(&config.plugins);
        let call_timeout = std::time::Duration::from_secs(config.mcp.call_timeout_secs);
        if pool_config.idle_shutdown < call_timeout {
            tracing::warn!(
                idle_shutdown_secs = pool_config.idle_shutdown.as_secs(),
                call_timeout_secs = call_timeout.as_secs(),
                "plugins.mcp_idle_shutdown_secs is below mcp.call_timeout_secs; \
                 idle plugin MCP servers may be stopped during a long tool call"
            );
        }
        Arc::new(crate::mcp::proxy::McpServerPool::new(
            crate::mcp::proxy::Transports::builtin(),
            pool_config,
        ))
    }

    pub fn list_timeout_from_config(config: &AppConfig) -> std::time::Duration {
        config.plugins.mcp_list_timeout()
    }

    /// MCP gateway router over the core, skill, and (with a database) plugin MCP tool sources.
    pub fn build_tool_registry(
        db: Option<&PgPool>,
        secret_store: &crate::crypto::SecretStore,
        plugin_mcp: Arc<crate::mcp::proxy::McpServerPool>,
        list_timeout: std::time::Duration,
    ) -> (
        Arc<crate::mcp::registry::ToolRegistry>,
        Option<Arc<crate::mcp::browser_source::BrowserToolSource>>,
    ) {
        use crate::mcp::source::{CoreToolSource, SkillToolSource, ToolSource};
        let mut sources: Vec<Arc<dyn ToolSource>> =
            vec![Arc::new(CoreToolSource), Arc::new(SkillToolSource)];
        let browser =
            crate::mcp::browser_source::BrowserToolSource::from_env(db.cloned());
        if let Some(ref browser) = browser {
            sources.push(browser.clone());
        }
        if let Some(db) = db {
            sources.push(Arc::new(crate::mcp::design_source::DesignToolSource {
                pool: db.clone(),
            }));
            let catalog =
                crate::mcp::proxy::DbPluginServerCatalog::new(db.clone(), secret_store.clone());
            sources.push(Arc::new(crate::mcp::proxy::PluginMcpSource::new(
                plugin_mcp,
                Arc::new(catalog),
                list_timeout * 4 / 5,
            )));
        }
        (
            Arc::new(crate::mcp::registry::ToolRegistry::new(sources).with_list_timeout(list_timeout)),
            browser,
        )
    }

    pub fn load_agent_templates() -> HashMap<String, String> {
        let dir = crate::agent_templates::templates_dir();
        let mut map =
            crate::agent_templates::load(&dir).expect("failed to load agent_templates from disk");
        // Packaged installs can lag the source tree after a new preset lands.
        let source = crate::agent_templates::templates_dir_from(None);
        if source != dir {
            if let Ok(extra) = crate::agent_templates::load(&source) {
                for (key, body) in extra {
                    map.entry(key).or_insert(body);
                }
            }
        }
        map
    }
}

pub async fn test_state() -> Arc<AppState> {
    let config = AppConfig::load_defaults().expect("test config");
    let secret_store = crate::crypto::SecretStore::from_master_key(&config.secrets.master_key);
    let opencode_runs = AppState::test_opencode_runs();
    let plugin_mcp = AppState::plugin_mcp_from_config(&config);
    let (tools, browser) = AppState::build_tool_registry(
        None,
        &secret_store,
        plugin_mcp.clone(),
        AppState::list_timeout_from_config(&config),
    );
    Arc::new(AppState {
        attachments: AppState::attachment_store_from_config(&config),
        connectors: AppState::connectors_runtime(&config, opencode_runs.clone()),
        agent_health: Arc::new(crate::services::agent_health::AgentHealthRegistry::new()),
        run_streams: Arc::new(
            crate::sessions::run_registry::RunStreamRegistry::with_artifacts(
                config.storage.artifacts_dir.clone(),
                config.storage.effective_run_console_max_bytes(),
            ),
        ),
        event_bus: Arc::new(crate::events::bus::EventBus::new()),
        opencode_runs,
        agent_templates: AppState::load_agent_templates(),
        secret_store,
        skills: AppState::test_skills(),
        tools,
        browser,
        plugin_mcp,
        connector_probes: Arc::new(
            crate::services::connector_probe_service::ConnectorProbes::new(),
        ),
        connector_slots: Arc::new(crate::workers::connector_slots::ConnectorSlots::new()),
        marketplace: Arc::new(crate::services::marketplace_service::MarketplaceCatalog::new()),
        git_chain_locks: Default::default(),
        worktree_sizes: Arc::new(crate::services::worktree_admin_service::WorktreeSizeCache::new()),
        worker_pool: AppState::worker_pool_from_config(&config),
        config: config.clone(),
        database_url: AppState::share_database_url(&config.database.url),
        db: None,
    })
}

pub fn app(state: Arc<AppState>) -> Router {
    api::router(state)
}
