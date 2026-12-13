use crate::domain::Id;
use std::future::Future;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use crate::domain::comment::{AuthorType, CommentIntent};
use crate::domain::substatus::{Substatus, TicketStatus};
use crate::events::{mark_run_interrupted, publish_ticket_updated};
use crate::services::comment_service::CommentService;
use crate::services::restart_service::{self, RestartService};
use crate::services::run_orchestrator::RunOrchestrator;
use crate::services::run_service::RunService;
use crate::services::ticket_service::TicketService;
use crate::{AppConfig, AppState};

/// Ticket comment left when a run is stopped because Coppice quit, including
/// a crash discovered on the next launch.
pub const RUN_STOPPED_BECAUSE_QUIT: &str = "This run was stopped because Coppice quit.";

/// One-line Failed reason when Coppice quit mid-run.
pub const QUIT_FAILED_REASON: &str = "The run stopped when Coppice quit";

/// One-line Failed reason when the server process restarted mid-run.
pub const RESTART_FAILED_REASON: &str = "The run stopped when the server restarted";

/// Stored as `interrupted: Coppice quit` on a graceful SIGTERM/SIGINT shutdown.
pub const GRACEFUL_QUIT_REASON: &str = "Coppice quit";

fn failed_reason_metadata(reason: &str) -> serde_json::Value {
    serde_json::json!({ "reason": reason })
}

#[derive(Default)]
pub struct ServeOptions {
    /// Built SPA directory served for non-API paths.
    pub static_web_dir: Option<PathBuf>,
    /// Called with the bound address once workers are running, before serving.
    pub on_ready: Option<Box<dyn FnOnce(SocketAddr) + Send>>,
    /// Config file the Connectors toggle and agent save patch in place.
    pub config_path: Option<PathBuf>,
}

async fn interrupt_orphaned_run(state: &AppState, run_id: Id, reason: &str) {
    match mark_run_interrupted(state, run_id, reason).await {
        Ok(interrupted) => {
            block_working_ticket(state, &interrupted).await;
            if let Some(pool) = state.db.as_ref() {
                RunOrchestrator::new(pool, &state.config.workflow)
                    .with_event_bus(&state.event_bus)
                    .handle_terminal_run(&interrupted)
                    .await;
            }
        }
        Err(err) => {
            tracing::warn!(error = %err, %run_id, "failed to mark orphaned run interrupted");
        }
    }
}

/// In Progress, In Review, and In QA mean an agent is working. Reviewer,
/// tech-lead, and QC runs stay in those columns, and a person can drag a
/// ticket there while a run is still live. Once that run is interrupted, keep
/// the column and flag BlockedByError so a person can resume. Wait for Human
/// Review, Done, Ready, and Backlog stay put; the quit comment is still added.
fn quit_blocks_status(status: TicketStatus) -> bool {
    matches!(
        status,
        TicketStatus::InProgress | TicketStatus::InReview | TicketStatus::InQa
    )
}

async fn block_working_ticket(state: &AppState, run: &crate::domain::run::AgentRun) {
    let Some(pool) = state.db.as_ref() else {
        return;
    };
    let Some(ticket_id) = run.ticket_id else {
        return;
    };
    let ticket_svc = TicketService::new(pool);
    match ticket_svc.get(ticket_id).await {
        Ok(ticket) if quit_blocks_status(ticket.ticket.status) => {
            match ticket_svc
                .update_status(
                    ticket_id,
                    ticket.ticket.status,
                    Some(Some(Substatus::BlockedByError)),
                    Some(Some(failed_reason_metadata(QUIT_FAILED_REASON))),
                )
                .await
            {
                Ok(updated) => publish_ticket_updated(&state.event_bus, &updated),
                Err(err) => {
                    tracing::warn!(
                        error = %err,
                        %ticket_id,
                        run_id = %run.id,
                        "failed to flag interrupted run's ticket as failed"
                    );
                }
            }
        }
        Ok(_) => {}
        Err(err) => {
            tracing::warn!(
                error = %err,
                %ticket_id,
                run_id = %run.id,
                "failed to load ticket for interrupted run"
            );
        }
    }
    if let Err(err) = CommentService::new(pool)
        .create(
            ticket_id,
            AuthorType::System,
            None,
            RUN_STOPPED_BECAUSE_QUIT,
            CommentIntent::SystemEvent,
            &[],
            &[],
        )
        .await
    {
        tracing::warn!(
            error = %err,
            %ticket_id,
            run_id = %run.id,
            "failed to comment that the run was stopped because Coppice quit"
        );
    }
}

/// Marks every run whose process tree this process is about to stop, then
/// stops those trees. Database updates happen first so a worker unblocked by
/// SIGTERM cannot finish the run and leave the ticket in a working column.
pub async fn shutdown_agent_sessions(state: &AppState) {
    let mut seen = std::collections::HashSet::new();
    for raw in crate::process_tree::tracked_run_ids() {
        let Ok(run_id) = Id::parse_str(&raw) else {
            continue;
        };
        if seen.insert(run_id) {
            interrupt_orphaned_run(state, run_id, GRACEFUL_QUIT_REASON).await;
        }
    }
    crate::process_tree::shutdown_running_agents().await;
}

pub async fn sweep_orphaned_runs(state: &AppState) {
    let Some(pool) = state.db.as_ref() else {
        return;
    };
    let run_svc = RunService::new(pool);
    let Ok(runs) = run_svc.list_active_runs().await else {
        return;
    };

    // No per-run `opencode serve` survives a restart, so OpenCode runs are
    // orphaned just like every other connector's. The worktree stays, and
    // nothing starts again until a person chooses.
    for run in runs {
        if state.run_streams.get(run.id).is_some() {
            continue;
        }
        interrupt_restarted_run(state, run).await;
    }
    crate::services::job_recovery::recover_orphaned_jobs(state).await;
}

/// Startup after a crash. One comment, blocked substatus in-column, worktree
/// untouched. Does not call `handle_terminal_run`, so deferred work is not replayed.
async fn interrupt_restarted_run(state: &AppState, run: crate::domain::run::AgentRun) {
    let changed = if let Some(pool) = state.db.as_ref() {
        restart_service::changed_file_count(pool, &run).await
    } else {
        0
    };
    let comment = restart_service::restart_comment(changed);
    let run_id = run.id;
    match mark_run_interrupted(state, run_id, "server restarted during run").await {
        Ok(interrupted) => {
            note_restart(state, &interrupted, &comment, changed).await;
        }
        Err(err) => {
            tracing::warn!(error = %err, %run_id, "failed to mark restarted run interrupted");
        }
    }
}

async fn note_restart(
    state: &AppState,
    run: &crate::domain::run::AgentRun,
    comment: &str,
    changed_files: u32,
) {
    let Some(pool) = state.db.as_ref() else {
        return;
    };
    let Some(ticket_id) = run.ticket_id else {
        return;
    };
    let ticket_svc = TicketService::new(pool);
    let ticket = match ticket_svc.get(ticket_id).await {
        Ok(ticket) => ticket,
        Err(err) => {
            tracing::warn!(
                error = %err,
                %ticket_id,
                run_id = %run.id,
                "failed to load ticket for restarted run"
            );
            return;
        }
    };
    let previous = ticket.ticket.status;
    if ticket.ticket.archived_at.is_some() {
        leave_restart_comment(pool, ticket_id, run.id, comment).await;
        return;
    }

    let waiting = if previous == TicketStatus::Done {
        false
    } else if quit_blocks_status(previous) {
        match ticket_svc
            .update_status(
                ticket_id,
                previous,
                Some(Some(Substatus::BlockedByError)),
                Some(Some(failed_reason_metadata(RESTART_FAILED_REASON))),
            )
            .await
        {
            Ok(updated) => {
                publish_ticket_updated(&state.event_bus, &updated);
                true
            }
            Err(err) => {
                tracing::warn!(
                    error = %err,
                    %ticket_id,
                    run_id = %run.id,
                    "failed to flag restarted run's ticket as failed"
                );
                false
            }
        }
    } else {
        false
    };
    leave_restart_comment(pool, ticket_id, run.id, comment).await;
    if waiting {
        if let Err(err) = RestartService::new(pool)
            .record(run.id, ticket_id, changed_files, previous)
            .await
        {
            tracing::warn!(
                error = %err,
                %ticket_id,
                run_id = %run.id,
                "failed to record restart choice"
            );
        }
    }
}

async fn leave_restart_comment(pool: &sqlx::PgPool, ticket_id: Id, run_id: Id, comment: &str) {
    if let Err(err) = CommentService::new(pool)
        .create(
            ticket_id,
            AuthorType::System,
            None,
            comment,
            CommentIntent::SystemEvent,
            &[],
            &[],
        )
        .await
    {
        tracing::warn!(
            error = %err,
            %ticket_id,
            %run_id,
            "failed to comment that Coppice restarted during the run"
        );
    }
}

/// Connects and migrates the database, bootstraps, starts workers and serves
/// on `listener` until `shutdown` resolves.
pub async fn serve(
    config: AppConfig,
    listener: tokio::net::TcpListener,
    options: ServeOptions,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> anyhow::Result<()> {
    crate::process_tree::install_from_artifacts(&config.storage.artifacts_dir);
    crate::process_tree::reap_orphaned_agents().await;

    let opencode_runs = crate::sessions::opencode_run_server::OpenCodeRunServers::new(
        config.agent.connectors.opencode.command.clone(),
        config.agent.connectors.opencode.serve_hostname.clone(),
    );

    let mut config = config;
    if let Some(path) = options.config_path.as_deref() {
        match crate::services::secret_rotation::finish_server_pg_password(
            path,
            &config.database.url,
        )
        .await
        {
            Ok(url) => config.database.url = url,
            Err(err) => {
                return Err(anyhow::anyhow!("could not finish replacing keys: {err}"));
            }
        }
    }
    let db = crate::db::connect_and_migrate(&config.database.url, config.auth.desktop_mode).await?;
    if let Some(secrets_dir) = crate::services::secret_rotation::desktop_secrets_dir(
        config.auth.desktop_mode,
        options.config_path.as_deref(),
    ) {
        match crate::services::secret_rotation::recover_pending(&db, &secrets_dir).await {
            Ok(Some(master_key)) => config.secrets.master_key = master_key,
            Ok(None) => {}
            Err(err) => {
                return Err(anyhow::anyhow!("could not finish replacing keys: {err}"));
            }
        }
        if let Some(session_secret) =
            crate::services::secret_rotation::read_session_secret(&secrets_dir)
        {
            config.auth.session_secret = session_secret;
        }
    } else if let Some(path) = options.config_path.as_deref() {
        match crate::services::secret_rotation::finish_server_keys(
            &db,
            path,
            &config.secrets.master_key,
            &config.auth.session_secret,
        )
        .await
        {
            Ok(recovered) => {
                config.secrets.master_key = recovered.master_key;
                config.auth.session_secret = recovered.session_secret;
            }
            Err(err) => {
                return Err(anyhow::anyhow!("could not finish replacing keys: {err}"));
            }
        }
    }
    crate::services::auth_service::AuthService::new(&db, &config.auth)
        .maybe_auto_bootstrap(&config.auth)
        .await
        .map_err(|e| anyhow::anyhow!("auto-bootstrap failed: {e}"))?;
    let agent_templates = AppState::load_agent_templates();
    crate::agent_templates::ensure_all_presets_have_templates(&db, &agent_templates)
        .await
        .map_err(|e| anyhow::anyhow!("agent template validation failed: {e}"))?;
    let skills = AppState::builtin_skills_from_config(&config)?;
    AppState::init_plugins(&db, &config, &skills).await?;
    AppState::init_marketplace(&db, &config).await?;
    crate::services::plugin_service::PluginService::new(&db)
        .fail_stale_installs()
        .await
        .map_err(|e| anyhow::anyhow!("failed to mark stale plugin installs: {e}"))?;
    let secret_store = crate::crypto::SecretStore::from_master_key(&config.secrets.master_key);
    let plugin_mcp = AppState::plugin_mcp_from_config(&config);
    let (tools, browser) = AppState::build_tool_registry(
        Some(&db),
        &secret_store,
        plugin_mcp.clone(),
        AppState::list_timeout_from_config(&config),
    );
    let connectors = AppState::connectors_runtime(&config, opencode_runs.clone());
    connectors.set_config_path(options.config_path.clone());
    let state = Arc::new(AppState {
        attachments: AppState::attachment_store_from_config(&config),
        connectors,
        agent_health: Arc::new(crate::services::agent_health::AgentHealthRegistry::new()),
        run_streams: Arc::new(
            crate::sessions::run_registry::RunStreamRegistry::with_artifacts(
                config.storage.artifacts_dir.clone(),
                config.storage.effective_run_console_max_bytes(),
            ),
        ),
        event_bus: Arc::new(crate::events::bus::EventBus::new()),
        opencode_runs: opencode_runs.clone(),
        agent_templates,
        secret_store,
        skills,
        tools,
        browser,
        plugin_mcp: plugin_mcp.clone(),
        connector_probes: Arc::new(
            crate::services::connector_probe_service::ConnectorProbes::new(),
        ),
        connector_slots: Arc::new(crate::workers::connector_slots::ConnectorSlots::new()),
        marketplace: Arc::new(crate::services::marketplace_service::MarketplaceCatalog::new()),
        git_chain_locks: Default::default(),
        worktree_sizes: Arc::new(crate::services::worktree_admin_service::WorktreeSizeCache::new()),
        worker_pool: AppState::worker_pool_from_config(&config),
        database_url: AppState::share_database_url(&config.database.url),
        config,
        db: Some(db),
    });
    {
        let pool = state.db.as_ref().expect("db");
        let fallback = crate::services::agent_roster::RosterPrimary {
            #[cfg(feature = "mock-provider")]
            connector: coppice_connectors::MOCK.to_string(),
            #[cfg(not(feature = "mock-provider"))]
            connector: coppice_connectors::all()
                .iter()
                .map(|d| d.id)
                .find(|id| *id != coppice_connectors::MOCK)
                .unwrap_or(coppice_connectors::CLAUDE_CODE)
                .to_string(),
            model_provider: None,
            model: None,
        };
        let primary = crate::services::agent_roster::resolve_roster_primary(pool, fallback)
            .await
            .unwrap_or_else(|err| {
                tracing::warn!(error = %err, "could not resolve roster primary connector");
                crate::services::agent_roster::RosterPrimary {
                    connector: coppice_connectors::CLAUDE_CODE.to_string(),
                    model_provider: None,
                    model: None,
                }
            });
        crate::services::agent_roster::reconcile_agent_roster(
            pool,
            &state.agent_templates,
            &primary,
        )
        .await
        .map_err(|e| anyhow::anyhow!("agent roster reconcile failed: {e}"))?;
    }
    {
        // Runs and agent health wait for this instead of calling an
        // Automatic connector turned off (`ConnectorsRuntime::registry_for`).
        state.connectors.begin_readiness_check();
        let state = state.clone();
        tokio::spawn(async move {
            state
                .connector_probes
                .refresh_all(&state.connectors.config())
                .await;
            state.connectors.finish_readiness_check(
                crate::services::connector_probe_service::automatic_on_connector_ids(
                    &state.connector_probes,
                ),
            );
        });
    }
    plugin_mcp.spawn_reaper();
    crate::services::chat_workspace::spawn_sweep(state.clone());
    sweep_orphaned_runs(&state).await;
    if let Some(pool) = state.db.as_ref() {
        match crate::services::connector_check_service::ConnectorCheckService::new(pool)
            .fail_stale()
            .await
        {
            Ok(0) => {}
            Ok(count) => tracing::info!(count, "marked stale connector checks failed"),
            Err(err) => tracing::warn!(error = %err, "failed to mark stale connector checks"),
        }
    }
    crate::logs::retain::spawn_sweep(state.clone());
    crate::services::artifact_retention::spawn_sweep(state.clone());
    crate::services::worktree_cleanup::spawn_sweep(state.clone());
    crate::services::pr_merge_sync::spawn_sweep(state.clone());
    crate::services::attachment_cleanup::spawn_sweep(state.clone());
    crate::workers::job_worker::spawn_workers(state.clone());
    crate::workers::health_worker::spawn_health_worker(state.clone());
    crate::workers::knowledge_compaction_scheduler::spawn_knowledge_compaction_scheduler(
        state.clone(),
    );
    crate::workers::run_watchdog::spawn_run_watchdog(state.clone());
    crate::services::browser_sign_in_service::spawn_sweep(state.clone());

    let shutdown_state = state.clone();
    let mut app = crate::app(state);
    if let Some(dir) = options.static_web_dir.as_deref() {
        app = crate::static_web::with_static_web(app, dir);
    }
    let addr = listener.local_addr()?;
    tracing::info!(%addr, "listening");
    if let Some(on_ready) = options.on_ready {
        on_ready(addr);
    }
    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            shutdown.await;
            // Agent CLIs are in their own sessions, so they outlive this
            // process group. Mark their runs interrupted before signaling,
            // then stop the trees before the runtime drops the workers.
            shutdown_agent_sessions(&shutdown_state).await;
            opencode_runs.shutdown_all().await;
            plugin_mcp.shutdown_all().await;
        })
        .await?;
    Ok(())
}
