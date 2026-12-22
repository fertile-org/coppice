use crate::domain::Id;
use crate::sessions::run_registry::is_console_event_type;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use sqlx::PgPool;
use sqlx::Row;
use tokio::sync::{oneshot, watch};

use crate::domain::comment::{author_type_to_str, CommentIntent};
use crate::domain::context_profile::ContextProfile;
use crate::domain::run::{run_status_to_str, AgentRun, RunStatus};
use crate::domain::slug::slugify;
use crate::domain::substatus::TicketStatus;
use crate::domain::ticket::{status_to_str, substatus_to_str};
use crate::domain::workflow::is_ready_tech_lead_refinement;
use crate::events::{publish_run_finished, AppEvent};
use crate::mcp::grant::{grant_for_run, McpAccess};
use crate::mcp::token::NewRunToolScope;
use crate::mcp::tools::result::prefer_submitted_result;
use crate::plugins::skills::required_skill;
use crate::providers::{
    connector_supports_chat_resume, is_resume_session_invalid, AgentRunInput, AgentRunResult,
    ProviderError,
};
use crate::services::agent_request::agent_request_for_target_from_comment;
use crate::services::agent_service::AgentService;
use crate::services::artifact_service::{ArtifactService, RunArtifactMeta, RunArtifactPaths};
use crate::services::comment_service::CommentService;
use crate::services::connector_check_service::ConnectorCheckService;
use crate::services::context_builder::{
    build_tool_first_context, write_context_document, ContextInput, HumanRequest,
};
use crate::services::job_service::JobService;
use crate::services::mention_service::MentionService;
use crate::services::plugin_service::PluginService;
use crate::services::result_contract;
use crate::services::reviewer_brief::ReviewerBriefService;
use crate::services::run_orchestrator::{load_run_continuation_context, RunOrchestrator};
use crate::services::run_service::RunService;
use crate::services::ticket_git_service::TicketGitService;
use crate::services::ticket_service::TicketService;
use crate::services::ticket_thread;
use crate::services::workflow_service::WorkflowService;
use crate::services::worktree_service::{
    compute_paths, ensure_ticket_branch_name, finalize_worktree_git, format_git_comment_footer,
    git_head_sha, sync_worktree_to_branch_tip, GitAuthor, WorktreeService,
};
use crate::util::error_format::format_job_error;
use crate::util::truncate::truncate_with_ellipsis;
use crate::AppState;
use time::format_description::well_known::Rfc3339;

mod compaction;
mod connector_check;
mod plan;
mod plugin_build;
pub use plan::VERIFIED_RESULTS_SHA;

#[derive(Debug)]
struct JobCancelled;

impl std::fmt::Display for JobCancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "run cancelled")
    }
}

impl std::error::Error for JobCancelled {}

/// Start workers up to the current pool target (from config at boot, then
/// Settings saves via [`set_worker_count`]).
pub fn spawn_workers(state: Arc<AppState>) {
    fill_to_target(state);
}

/// Resize the live pool after a Settings save. Raising starts new loops;
/// lowering only updates the target — surplus workers exit after their job.
pub fn set_worker_count(state: &Arc<AppState>, count: u32) {
    state.worker_pool.set_target(count);
    fill_to_target(state.clone());
}

fn fill_to_target(state: Arc<AppState>) {
    while let Some(slot) = state.worker_pool.try_reserve() {
        let state = state.clone();
        tokio::spawn(async move {
            let worker_id = format!("worker-{slot}");
            loop {
                if let Err(err) = process_one(&state, &worker_id).await {
                    // Prefer the anyhow chain (where the failure happened) over a bare
                    // Display. Backtraces appear when RUST_BACKTRACE/RUST_LIB_BACKTRACE=1.
                    tracing::error!(
                        error = %format_job_error(&err),
                        error_debug = ?err,
                        backtrace = %err.backtrace(),
                        "job worker error"
                    );
                }
                if state.worker_pool.release_if_surplus() {
                    tracing::info!(%worker_id, "job worker stopped after worker_count decrease");
                    return;
                }
                // A posted chat message wakes this wait. Otherwise the idle poll stays 500 ms.
                state.worker_pool.wait_for_work().await;
            }
        });
    }
}

async fn dispatch_sign_in_follow_ups(state: &AppState, pool: &sqlx::PgPool, run: &AgentRun) {
    match crate::services::browser_sign_in_service::BrowserSignInService::new(pool)
        .dispatch_after_run(run.agent_id, run.ticket_id, run.chat_session_id)
        .await
    {
        Ok(dispatch) => {
            crate::services::browser_sign_in_service::publish_sign_in_effects(
                state, pool, &dispatch,
            )
            .await;
        }
        Err(err) => {
            tracing::warn!(run_id = %run.id, error = %err, "browser sign-in follow-up was not started");
        }
    }
}

async fn process_one(state: &Arc<AppState>, worker_id: &str) -> anyhow::Result<bool> {
    let pool = state.db.as_ref().context("no db")?;
    let job_svc = JobService::new(pool);
    let (job, run, _slot) = {
        let _claim = state.connector_slots.lock_claim().await;
        let excluded = state
            .connector_slots
            .saturated(&state.config.agent.connectors);
        let job = job_svc.claim_next_excluding(worker_id, &excluded).await?;
        let Some(job) = job else {
            return Ok(false);
        };

        let run_svc = RunService::new(pool);
        let run = run_svc.get(job.run_id).await.context("load run")?;

        if run.status != RunStatus::Queued {
            tracing::debug!(
                run_id = %run.id,
                job_id = %job.id,
                status = %run_status_to_str(run.status),
                "discarding stale job for inactive run"
            );
            job_svc
                .mark_failed(job.id, "stale job for inactive run")
                .await?;
            if let Err(err) = ConnectorCheckService::new(pool)
                .fail_for_run(run.id, "stale job for inactive run")
                .await
            {
                tracing::warn!(run_id = %run.id, error = %err, "failed to fail connector check for stale job");
            }
            // Stop while still queued never enters execute_plugin_build; revert here.
            if crate::domain::plugin_build::is_plugin_build_job(&run.job_type) {
                revert_plugin_build_on_fail(pool, state, run.id, &run.job_type).await;
            }
            return Ok(true);
        }

        let connector = run_svc
            .agent_connector_for_run(run.agent_id)
            .await
            .ok()
            .flatten();
        // Chat turns do not take a per-connector ticket slot.
        let slot = if run.job_type == "chat_turn" {
            None
        } else {
            connector
                .as_ref()
                .map(|name| state.connector_slots.acquire(name))
        };
        (job, run, slot)
    };
    let run_svc = RunService::new(pool);

    // Before the run starts, so a client opening its live console picks the
    // right view from the first event.
    let connector = run_svc
        .agent_connector_for_run(run.agent_id)
        .await
        .ok()
        .flatten();
    if let Some(connector) = &connector {
        if let Some(kind) = crate::providers::run_console_kind(connector, &state.config).await {
            let name = crate::providers::console_kind_name(kind);
            if let Err(err) = run_svc.set_console_kind(run.id, &name).await {
                tracing::warn!(run_id = %run.id, error = %err, "could not record the run's console kind");
            }
        }
    }
    let too_old = match &connector {
        Some(connector) => crate::providers::below_min_version(connector, &state.config).await,
        None => None,
    };

    // The stop endpoint publishes the cancelled transition when it commits;
    // cancellation branches here only reconcile the durable job state.
    let executed = match too_old {
        Some(message) => Err(anyhow::anyhow!(message)),
        None => execute_job_catching_panic(state, pool, &run_svc, &run, job.id).await,
    };
    match executed {
        Ok(()) => {
            job_svc.mark_done(job.id).await?;
            dispatch_sign_in_follow_ups(state, pool, &run).await;
        }
        Err(err) if err.downcast_ref::<JobCancelled>().is_some() => {
            state.run_streams.remove(run.id);
            // Early is_cancelled in execute_job never reaches execute_plugin_build.
            if crate::domain::plugin_build::is_plugin_build_job(&run.job_type) {
                revert_plugin_build_on_fail(pool, state, run.id, &run.job_type).await;
            }
            job_svc.mark_cancelled(job.id).await?;
            if let Ok(cancelled_run) = run_svc.get(run.id).await {
                RunOrchestrator::new(pool, &state.config.workflow)
                    .with_event_bus(&state.event_bus)
                    .handle_terminal_run(&cancelled_run)
                    .await;
            }
            dispatch_sign_in_follow_ups(state, pool, &run).await;
        }
        Err(err) => {
            state.run_streams.remove(run.id);
            let is_check = run.job_type == crate::domain::connector_check::JOB_TYPE_CONNECTOR_CHECK;
            let is_plugin_build = crate::domain::plugin_build::is_plugin_build_job(&run.job_type);
            let message = if is_check {
                connector_check::sanitize_run_error(&err)
            } else {
                format_job_error(&err)
            };
            let err = if is_check {
                anyhow::anyhow!(message.clone())
            } else {
                err
            };
            if run_svc.is_cancelled(run.id).await.unwrap_or(false) {
                if is_check {
                    fail_check_for_run(pool, run.id, "run cancelled").await;
                }
                if is_plugin_build {
                    revert_plugin_build_on_fail(pool, state, run.id, &run.job_type).await;
                }
                job_svc.mark_cancelled(job.id).await?;
                if let Ok(cancelled_run) = run_svc.get(run.id).await {
                    RunOrchestrator::new(pool, &state.config.workflow)
                        .with_event_bus(&state.event_bus)
                        .handle_terminal_run(&cancelled_run)
                        .await;
                }
            } else {
                if is_check {
                    fail_check_for_run(pool, run.id, &message).await;
                }
                if is_plugin_build {
                    revert_plugin_build_on_fail(pool, state, run.id, &run.job_type).await;
                }
                match fail_job(pool, run.id, job.id, &message).await {
                    Ok(failed_run) => {
                        RunOrchestrator::new(pool, &state.config.workflow)
                            .with_event_bus(&state.event_bus)
                            .handle_terminal_run(&failed_run)
                            .await;
                        // finish_failed does not return chat_session_id.
                        if let Some(session_id) = run.chat_session_id {
                            note_failed_chat_turn(pool, session_id, &message).await;
                        }
                        publish_run_finished(
                            state,
                            pool,
                            failed_run.id,
                            failed_run.ticket_id,
                            failed_run.agent_id,
                            failed_run.status,
                            Some(message),
                        )
                        .await;
                        dispatch_sign_in_follow_ups(state, pool, &run).await;
                    }
                    Err(finish_err) => {
                        if run_svc.is_cancelled(run.id).await.unwrap_or(false) {
                            job_svc.mark_cancelled(job.id).await?;
                            if let Ok(cancelled_run) = run_svc.get(run.id).await {
                                RunOrchestrator::new(pool, &state.config.workflow)
                                    .with_event_bus(&state.event_bus)
                                    .handle_terminal_run(&cancelled_run)
                                    .await;
                            }
                        } else {
                            return Err(finish_err);
                        }
                    }
                }
            }
            return Err(err);
        }
    }

    Ok(true)
}

const FAILED_CHAT_TURN_DETAIL_CHARS: usize = 500;

/// Without this line the streamed text vanishes when a turn fails and the chat
/// shows nothing.
async fn note_failed_chat_turn(pool: &PgPool, session_id: Id, failure: &str) {
    let body = failed_chat_turn_note(failure);
    if let Err(err) = crate::services::chat_service::ChatService::new(pool)
        .append_system_note(session_id, &body)
        .await
    {
        tracing::warn!(%session_id, error = %err, "failed to note a failed chat turn");
    }
}

fn failed_chat_turn_note(failure: &str) -> String {
    format!(
        "The agent stopped without sending a reply. Send your message again to retry.\n\nDetails: {}",
        truncate_with_ellipsis(failure.trim(), FAILED_CHAT_TURN_DETAIL_CHARS)
    )
}

/// Finish a check left active by an error raised before the check executor ran.
async fn fail_check_for_run(pool: &PgPool, run_id: Id, failure: &str) {
    if let Err(err) = ConnectorCheckService::new(pool)
        .fail_for_run(run_id, failure)
        .await
    {
        tracing::warn!(%run_id, error = %err, "failed to fail connector check");
    }
}

/// Revert plugin-build status after a failed/cancelled run without discard.
async fn revert_plugin_build_on_fail(pool: &PgPool, state: &AppState, run_id: Id, job_type: &str) {
    let builds = crate::services::plugin_build_service::PluginBuildService::new(
        pool,
        state.config.agent.worktrees_path.clone(),
    );
    let Ok(build_id) = builds.build_id_for_run(run_id).await else {
        return;
    };
    if let Err(err) = builds.on_run_terminal(build_id, job_type, false).await {
        tracing::warn!(%run_id, %build_id, error = %err, "failed to revert plugin build status");
    }
}

async fn execute_job_catching_panic(
    state: &Arc<AppState>,
    pool: &PgPool,
    _run_svc: &RunService<'_>,
    run: &crate::domain::run::AgentRun,
    job_id: Id,
) -> anyhow::Result<()> {
    let state = state.clone();
    let pool = pool.clone();
    let run = run.clone();
    let run_id = run.id;
    let handle = tokio::spawn(async move {
        let run_svc = RunService::new(&pool);
        execute_job(&state, &pool, &run_svc, &run).await
    });
    match handle.await {
        Ok(result) => result,
        Err(join_err) if join_err.is_panic() => {
            let payload = join_err.into_panic();
            let message = payload
                .downcast_ref::<&str>()
                .map(|s| (*s).to_string())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "internal panic".to_string());
            tracing::error!(
                %run_id,
                %job_id,
                panic = %message,
                "job worker panic"
            );
            Err(anyhow::anyhow!(
                "the server hit an internal error finishing this run: {message}"
            ))
        }
        Err(join_err) => Err(anyhow::anyhow!("job worker task failed: {join_err}")),
    }
}

async fn execute_job(
    state: &Arc<AppState>,
    pool: &PgPool,
    run_svc: &RunService<'_>,
    run: &crate::domain::run::AgentRun,
) -> anyhow::Result<()> {
    // Checks own their cancellation handling so the check row is always finished.
    if run.job_type == crate::domain::connector_check::JOB_TYPE_CONNECTOR_CHECK {
        return connector_check::execute_connector_check(state, pool, run_svc, run).await;
    }

    if run_svc.is_cancelled(run.id).await? {
        return Err(JobCancelled.into());
    }

    if run.job_type == crate::domain::knowledge_compaction::JOB_TYPE_COMPACT_KNOWLEDGE {
        return compaction::execute_compaction(state, pool, run_svc, run).await;
    }

    // Plugin builder jobs must not fall through to the ticket path.
    if crate::domain::plugin_build::is_plugin_build_job(&run.job_type) {
        return plugin_build::execute_plugin_build(state, pool, run_svc, run).await;
    }

    if crate::domain::workflow::is_read_only_job(&run.job_type) {
        return plan::execute_plan(state, pool, run_svc, run).await;
    }

    if run.job_type == "chat_turn" || run.context_profile == ContextProfile::Conversation {
        return execute_chat_turn(state, pool, run_svc, run).await;
    }

    let ticket_id = run.ticket_id.context("ticket run has no ticket")?;

    let mut ticket = TicketService::new(pool)
        .get(ticket_id)
        .await
        .context("load ticket")?;
    let agent = AgentService::new(pool)
        .get(run.agent_id)
        .await
        .context("load agent")?;
    let agent_key = agent
        .preset_source
        .clone()
        .unwrap_or_else(|| slugify(&agent.name));

    let repo_id = ticket.ticket.repo_id.context("ticket has no repo")?;

    let repo_row =
        sqlx::query("SELECT local_path, name, remote_url, default_branch FROM repos WHERE id = $1")
            .bind(repo_id)
            .fetch_optional(pool)
            .await?
            .context("repo not found")?;

    if run_svc.is_cancelled(run.id).await? {
        return Err(JobCancelled.into());
    }

    // Register the live stream handle BEFORE marking the run running so that any
    // client that observes the run as active (DB status or the agent_run.started
    // event below) can attach deterministically. Registering after mark_running
    // left a window where wait_for_run_stream polled an empty registry; short
    // runs finished and unregistered before a client could attach.
    let stream = state.run_streams.register(run.id);
    crate::services::run_service::spawn_reported_model_writer(pool.clone(), run.id, &stream);
    crate::services::usage_service::track_run(pool, run.id, &agent.connector, &stream).await;
    let cancel_rx = stream.cancelled_rx();

    run_svc
        .mark_running(run.id)
        .await
        .context("mark run running")?;

    let plugin_ids = run_plugin_snapshot(pool, run).await;
    // Dropped (and revoked in the background) on any early `?` return; revoked
    // explicitly as soon as the connector returns.
    let grant = grant_for_run(
        state,
        pool,
        NewRunToolScope {
            run_id: run.id,
            agent_id: run.agent_id,
            ticket_id: Some(ticket_id),
            chat_session_id: None,
            board_id: Some(ticket.ticket.board_id),
            profile: run.context_profile,
            job_type: run.job_type.clone(),
            compaction_ticket_ids: Vec::new(),
            plugin_ids: plugin_ids.clone(),
        },
    )
    .await
    .context("mint run tool token")?;

    tracing::info!(
        run_id = %run.id,
        ticket_id = %ticket_id,
        agent_id = %run.agent_id,
        job_type = %run.job_type,
        "agent run started"
    );

    if run.context_profile != ContextProfile::HumanAgent {
        if let Some(new_status) = WorkflowService::resolve_run_start_transition(
            ticket.ticket.status,
            &agent_key,
            &agent.role,
            &run.job_type,
            run.context_profile,
        ) {
            let updated = TicketService::new(pool)
                .update_status(ticket_id, new_status, None, None)
                .await
                .context("apply run-start transition")?;
            crate::events::publish_ticket_updated(&state.event_bus, &updated);
            ticket = updated;
        }
    }

    spawn_snapshot_checkpoints(&stream, &state.config.storage.artifacts_dir, run.id);

    state.event_bus.publish(AppEvent::AgentRunStarted {
        run_id: run.id,
        ticket_id: Some(ticket_id),
        chat_session_id: run.chat_session_id,
        agent_id: run.agent_id,
        status: "running".into(),
    });

    let agents = AgentService::new(pool)
        .list_agents()
        .await
        .context("load agents")?;
    let agent_names = agents
        .iter()
        .map(|a| (a.id, a.name.clone()))
        .collect::<HashMap<_, _>>();

    let assignee_agent_key_owned = ticket.ticket.assignee_agent_id.and_then(|id| {
        agents
            .iter()
            .find(|a| a.id == id)
            .map(|a| a.preset_source.clone().unwrap_or_else(|| slugify(&a.name)))
    });
    let assignee_agent_key_ref = assignee_agent_key_owned.as_deref();

    let resume_context = if run.context_profile == ContextProfile::Full {
        load_run_continuation_context(pool, run)
            .await
            .map_err(|e| anyhow::anyhow!("load run continuation context: {e}"))?
    } else {
        None
    };
    let resume_context_ref = resume_context.as_deref();

    let thread_excerpt_owned = if run.context_profile == ContextProfile::HumanChat {
        let comments = CommentService::new(pool)
            .list_by_ticket(ticket_id)
            .await
            .context("load comments for thread excerpt")?;
        ticket_thread::format_thread_excerpt(&comments, &agent_names, 3, 800)
    } else {
        None
    };
    let thread_excerpt_ref = thread_excerpt_owned.as_deref();

    let trigger_posted_at: Option<String>;
    let mut trigger_body: Option<String>;
    if let Some(comment_id) = run.trigger_comment_id {
        let trigger = CommentService::new(pool)
            .get(comment_id)
            .await
            .context("load trigger comment")?;
        trigger_posted_at = Some(trigger.created_at.format(&Rfc3339).unwrap_or_default());
        trigger_body = Some(trigger.body);
    } else {
        trigger_posted_at = None;
        trigger_body = None;
    }
    if let Ok(Some(brief)) =
        crate::services::browser_sign_in_service::BrowserSignInService::new(pool)
            .follow_up_prompt(run.id, run.trigger_comment_id)
            .await
    {
        trigger_body = Some(brief);
    }

    let human_request = match (
        trigger_body.as_deref(),
        trigger_posted_at.as_deref(),
        human_request_mode_label(run.context_profile),
    ) {
        (Some(body), Some(posted_at), Some(mode_label)) => Some(HumanRequest {
            body,
            posted_at,
            mode_label,
        }),
        // A merge conflict starts an ordinary work run and passes the conflict
        // comment in, the same way a trigger comment reaches a human-requested run.
        (Some(body), posted_at, None)
            if run.job_type == "work_on_ticket" && run.context_profile == ContextProfile::Full =>
        {
            Some(HumanRequest {
                body,
                posted_at: posted_at.unwrap_or(""),
                mode_label: "Work on ticket",
            })
        }
        _ => None,
    };

    let consultation_request_owned = if run.job_type == "respond_to_mention"
        && run.context_profile == ContextProfile::Full
    {
        let trigger_comment_id = run
            .trigger_comment_id
            .context("consultation run has no trigger comment")?;
        let body = trigger_body
            .as_deref()
            .context("consultation trigger comment has no body")?;
        let mention = MentionService::new(pool)
            .find_pending_for_agent_and_comment(ticket_id, run.agent_id, Some(trigger_comment_id))
            .await
            .context("load consultation trigger mention")?
            .context("consultation run has no pending linked mention")?;
        Some(consultation_request_from_trigger(
            body,
            &mention,
            run.agent_id,
        )?)
    } else {
        None
    };
    let consultation_request_ref = consultation_request_owned.as_deref();

    let local_path: String = repo_row.get("local_path");
    let repo_name: String = repo_row.get("name");
    let repo_remote_url: Option<String> = repo_row.get("remote_url");
    let repo_default_branch: String = repo_row.get("default_branch");

    let worktree_service = WorktreeService::new(state.config.agent.worktrees_path.clone().into());
    let paths = compute_paths(worktree_service.worktrees_root(), &repo_name, ticket_id);
    let git_dir = PathBuf::from(&local_path);
    let branch_name = ensure_ticket_branch_name(pool, ticket_id, &ticket.ticket.title)
        .await
        .context("persist ticket branch name")?;

    worktree_service
        .ensure_worktree(&git_dir, &paths.worktree_dir, &branch_name)
        .await
        .context("ensure worktree")?;

    sync_worktree_to_branch_tip(&git_dir, &paths.worktree_dir, &branch_name)
        .await
        .context("sync worktree to branch tip")?;

    let start_sha = git_head_sha(&paths.worktree_dir)
        .await
        .context("read the commit the run starts from")?;
    run_svc
        .record_worktree_start(
            run.id,
            &paths.worktree_dir.to_string_lossy(),
            &branch_name,
            &start_sha,
        )
        .await
        .context("store the commit the run started from")?;

    let project_rules_owned = if run.context_profile == ContextProfile::Full {
        let project_rules_path = paths.worktree_dir.join("AGENTS.md");
        match std::fs::read_to_string(&project_rules_path) {
            Ok(rules) => Some(rules),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => {
                return Err(error).with_context(|| {
                    format!("read project rules from {}", project_rules_path.display())
                })
            }
        }
    } else {
        None
    };
    let project_rules_ref = project_rules_owned.as_deref();

    let ticket_substatus = ticket
        .ticket
        .substatus
        .as_ref()
        .map(|s| substatus_to_str(*s));
    let worktree_path = paths.worktree_dir.to_string_lossy().into_owned();
    let context_thread_excerpt = match run.context_profile {
        ContextProfile::Full if run.job_type == "work_on_ticket" => None,
        ContextProfile::Full => Some(consultation_request_ref.unwrap_or_default()),
        ContextProfile::HumanChat => thread_excerpt_ref,
        ContextProfile::HumanAgent
        | ContextProfile::Conversation
        | ContextProfile::KnowledgeCompaction
        | ContextProfile::ConnectorCheck => None,
    };
    let context_input = ContextInput {
        ticket_title: &ticket.ticket.title,
        // Description, comments and history are fetched via MCP tools.
        ticket_description: "",
        ticket_status: status_to_str(ticket.ticket.status),
        ticket_substatus,
        agent_name: &agent.name,
        agent_key: &agent_key,
        agent_role: &agent.role,
        agent_responsibilities: &agent.responsibilities,
        agent_system_prompt: &agent.system_prompt,
        repo_name: Some(&repo_name),
        repo_remote_url: repo_remote_url.as_deref(),
        repo_default_branch: Some(&repo_default_branch),
        worktree_path: Some(&worktree_path),
        latest_comments: None,
        project_rules: project_rules_ref,
        resume_context: resume_context_ref,
        context_profile: run.context_profile,
        human_request,
        ticket_id: Some(ticket_id),
        assignee_agent_key: assignee_agent_key_ref,
        thread_excerpt: context_thread_excerpt,
        has_attachments: false,
        planning_run: false,
        proposable_write_tools: &[],
        browser: None,
    };
    let skills = state.skills.skills_for(&plugin_ids);
    let required = required_skill(
        run.context_profile,
        &run.job_type,
        Some(ticket.ticket.status),
        &agent_key,
        &agent.role,
    );
    let mut markdown = build_tool_first_context(&context_input, &skills, required);
    if matches!(
        run.context_profile,
        ContextProfile::Full | ContextProfile::HumanAgent
    ) {
        append_index(
            &mut markdown,
            crate::knowledge::index::build_run_index(
                pool,
                ticket.ticket.board_id,
                run.agent_id,
                &ticket.ticket.title,
                &ticket.ticket.description,
                &state.config.knowledge,
            )
            .await,
        );
    }
    plan::append_work_design_instruction(&mut markdown, &run.job_type, &skills);
    if let Some(section) = crate::services::review_rounds::ReviewRoundService::new(pool)
        .context_section(
            ticket_id,
            ticket.ticket.status,
            &run.job_type,
            &agent_key,
            &agent.role,
            &paths.worktree_dir,
        )
        .await
        .context("review round context")?
    {
        markdown.push('\n');
        markdown.push_str(&section);
    }
    let attachments = crate::services::ticket_attachments::stage_ticket_attachments(
        pool,
        &state.config.storage.artifacts_dir,
        &paths.worktree_dir,
        ticket_id,
    )
    .await
    .context("stage ticket attachments")?;
    crate::services::ticket_attachments::append_section(&mut markdown, &attachments);
    write_context_document(&paths.worktree_dir, &markdown).context("write context file")?;

    if run_svc.is_cancelled(run.id).await? {
        return Err(JobCancelled.into());
    }

    let context_path = paths
        .worktree_dir
        .join(".agent")
        .join("context.md")
        .to_string_lossy()
        .into_owned();

    let connector_name = &agent.connector;
    let connector = state
        .connectors
        .registry_for(connector_name, crate::connectors_runtime::READINESS_WAIT)
        .await
        .get(connector_name)
        .ok_or_else(|| {
            let reason = crate::connectors_runtime::missing_reason_from_state(
                connector_name,
                &state.connectors,
                &state.connector_probes,
            );
            anyhow::anyhow!(reason.message)
        })?;

    let session_created_tx =
        if crate::providers::descriptor(connector_name).is_some_and(|d| d.caps.session_events) {
            let (tx, rx) = watch::channel(String::new());
            let pool = pool.clone();
            let run_id = run.id;
            let connector = connector_name.to_string();
            tokio::spawn(persist_session_updates(rx, pool, run_id, connector));
            Some(tx)
        } else {
            None
        };

    let sign_in_session =
        if crate::domain::browser_sign_in::follow_up_uses_session_resume(connector_name, false) {
            crate::services::browser_sign_in_service::BrowserSignInService::new(pool)
                .resume_session_for_follow_up(run.id)
                .await
                .ok()
                .flatten()
        } else {
            None
        };
    let resume_session_id = if sign_in_session.is_some() {
        sign_in_session
    } else {
        load_resume_session_id(pool, run, connector_name).await
    };
    let ticket_input = |resume: Option<String>,
                        cancel: watch::Receiver<bool>,
                        created: Option<watch::Sender<String>>|
     -> AgentRunInput {
        AgentRunInput {
            agent_id: run.agent_id.to_string(),
            agent_key: agent_key.clone(),
            agent_role: agent.role.clone(),
            job_type: run.job_type.clone(),
            ticket_id: Some(ticket_id.to_string()),
            ticket_status: Some(ticket.ticket.status),
            context_profile: run.context_profile,
            context_path: context_path.clone(),
            run_id: Some(run.id.to_string()),
            chat_session_id: None,
            artifacts_dir: Some(state.config.storage.artifacts_dir.clone()),
            model_provider: agent.model_provider.clone(),
            model: agent.model.clone(),
            thinking_level: agent.thinking_level,
            stream: Some(stream.clone()),
            cancel_rx: Some(cancel),
            session_created_tx: created,
            resume_context: resume_context.clone(),
            resume_session_id: resume,
            read_only_tools: false,
            mcp: Some(grant.access.clone()),
            launch_prompt: None,
        }
    };
    let session_for_retry = session_created_tx.clone();
    let mut provider_result = connector
        .run(ticket_input(
            resume_session_id.clone(),
            cancel_rx.clone(),
            session_created_tx,
        ))
        .await;
    if resume_session_id.is_some() {
        if let Err(ref err) = provider_result {
            if is_resume_session_invalid(err) {
                tracing::info!(
                    connector = connector_name,
                    "ticket resume invalid, retrying without the session"
                );
                provider_result = connector
                    .run(ticket_input(None, cancel_rx, session_for_retry))
                    .await;
            }
        }
    }
    crate::services::run_service::record_reported_model(pool, run.id, &stream).await;
    if crate::services::usage_service::record_usage(pool, run.id, &stream).await {
        crate::events::publish::publish_usage_updated(&state.event_bus, ticket_id, run.id);
    }
    grant.revoke().await;
    let provider_result = prefer_submitted_result(pool, run.id, provider_result).await;

    let result = match provider_result {
        Ok(result) => result,
        Err(ProviderError::Cancelled) => {
            let session_id = run_session_id(pool, run.id).await;
            best_effort_persist_artifacts(
                state,
                &stream,
                run.id,
                connector_name,
                session_id,
                "after cancel",
            );
            state.run_streams.remove(run.id);
            return Err(JobCancelled.into());
        }
        Err(err) => {
            let session_id = run_session_id(pool, run.id).await;
            best_effort_persist_artifacts(
                state,
                &stream,
                run.id,
                connector_name,
                session_id,
                "after provider error",
            );
            state.run_streams.remove(run.id);
            return Err(
                anyhow::Error::new(err).context(format!("connector `{connector_name}` run failed"))
            );
        }
    };

    if run_svc.is_cancelled(run.id).await? {
        let session_id = run_session_id(pool, run.id).await;
        best_effort_persist_artifacts(
            state,
            &stream,
            run.id,
            connector_name,
            session_id,
            "after cancel",
        );
        state.run_streams.remove(run.id);
        return Err(JobCancelled.into());
    }

    let consultation_run =
        run.job_type == "respond_to_mention" && run.context_profile == ContextProfile::Full;
    let mut apply = if consultation_run {
        result_contract::apply_consultation_result(&result)
    } else {
        result_contract::apply_agent_result(&result)
    }
    .map_err(|err| anyhow::anyhow!("apply agent result: {err}"))?;
    let sign_in_held = crate::services::browser_sign_in_service::BrowserSignInService::new(pool)
        .run_is_waiting(run.id)
        .await
        .unwrap_or(false)
        || crate::services::browser_sign_in_service::BrowserSignInService::new(pool)
            .ticket_is_waiting(ticket_id)
            .await
            .unwrap_or(false);
    if sign_in_held {
        apply.comment.intent = CommentIntent::SystemEvent;
    } else if run.job_type == "respond_to_mention" && apply.run_status == RunStatus::Succeeded {
        apply.comment.intent = CommentIntent::ClarificationAnswer;
    } else if run.job_type == "work_on_ticket"
        && apply.run_status == RunStatus::Succeeded
        && ticket.ticket.status == TicketStatus::InReview
        && is_review_agent(&agent)
    {
        apply.comment.intent = CommentIntent::ReviewFeedback;
    }

    let mut brief_commit_sha = None;
    if apply.run_status == RunStatus::Succeeded
        && should_finalize_run_git(run, &agent, ticket.ticket.status)
    {
        let commit_message = format!(
            "[coppice] {}: {}",
            agent_key,
            truncate_with_ellipsis(&ticket.ticket.title, 72)
        );
        match finalize_worktree_git(
            &paths.worktree_dir,
            &branch_name,
            &commit_message,
            Some(&GitAuthor {
                name: state.config.git.author_name.clone(),
                email: state.config.git.author_email.clone(),
            }),
        )
        .await
        {
            Ok(git_state) => {
                brief_commit_sha = Some(git_state.head_sha.clone());
                apply
                    .comment
                    .body
                    .push_str(&format_git_comment_footer(&git_state));
            }
            Err(err) => {
                tracing::warn!(
                    run_id = %run.id,
                    error = %err,
                    "worktree auto-commit failed; comment will omit git footer"
                );
            }
        }
    }

    if should_capture_reviewer_brief(run, &agent, ticket.ticket.status) {
        if brief_commit_sha.is_none() {
            brief_commit_sha = crate::services::git_ops::git_head_sha(&paths.worktree_dir)
                .await
                .ok();
        }
        ReviewerBriefService::new(pool)
            .record(
                ticket_id,
                &result,
                brief_commit_sha.as_deref().unwrap_or(""),
            )
            .await
            .context("store reviewer brief")?;
    }

    if should_capture_criteria_results(run, &agent, ticket.ticket.status) {
        if brief_commit_sha.is_none() {
            brief_commit_sha = crate::services::git_ops::git_head_sha(&paths.worktree_dir)
                .await
                .ok();
        }
        let artifacts = PathBuf::from(&state.config.storage.artifacts_dir);
        crate::services::criteria_results::CriteriaResultsService::new(pool)
            .record(
                ticket_id,
                &result,
                brief_commit_sha.as_deref().unwrap_or(""),
                Some(paths.worktree_dir.as_path()),
                Some(artifacts.as_path()),
            )
            .await
            .context("store acceptance criteria results")?;
    }

    let worktree_path = paths.worktree_dir.to_string_lossy().into_owned();
    let orchestrator = RunOrchestrator::new(pool, &state.config.workflow)
        .with_event_bus(&state.event_bus)
        .with_app_state(state);
    let finished_run = orchestrator
        .finish_run(
            run,
            &result,
            apply,
            Some(worktree_path),
            Some(branch_name.clone()),
        )
        .await
        .context("finish run via orchestrator")?;

    if let Err(err) = TicketGitService::new(pool, PathBuf::from(&state.config.agent.worktrees_path))
        .note_branch_head(ticket_id)
        .await
    {
        tracing::warn!(
            ticket_id = %ticket_id,
            error = %err,
            "human review check after run failed"
        );
    }

    let session_id = run_session_id(pool, run.id).await;
    persist_artifacts(state, &stream, run.id, connector_name, session_id)?;
    state.run_streams.remove(run.id);

    let updated_ticket = TicketService::new(pool)
        .get(ticket_id)
        .await
        .context("load updated ticket")?;
    crate::events::publish_ticket_updated(&state.event_bus, &updated_ticket);

    let comments = CommentService::new(pool)
        .list_by_ticket(ticket_id)
        .await
        .context("list comments after apply")?;
    if let Some(comment) = comments.last() {
        state.event_bus.publish(AppEvent::CommentCreated {
            comment_id: comment.id,
            ticket_id,
            author_type: author_type_to_str(comment.author_type).into(),
        });
    }

    publish_run_finished(
        state,
        pool,
        run.id,
        run.ticket_id,
        run.agent_id,
        finished_run.status,
        finished_run.error_message,
    )
    .await;

    Ok(())
}

fn spawn_chat_session_created_tx(
    pool: PgPool,
    run_id: Id,
    connector_name: &str,
) -> Option<(watch::Sender<String>, oneshot::Receiver<()>)> {
    if !connector_supports_chat_resume(connector_name) {
        return None;
    }
    let connector = connector_name.to_string();
    let (tx, mut rx) = watch::channel(String::new());
    let (done_tx, done_rx) = oneshot::channel();
    tokio::spawn(async move {
        if rx.changed().await.is_ok() {
            let sid = rx.borrow().clone();
            if !sid.is_empty() {
                let _ = RunService::new(&pool)
                    .set_session_id(run_id, &sid, &connector)
                    .await;
            }
        }
        let _ = done_tx.send(());
    });
    Some((tx, done_rx))
}

/// A failed lookup runs without plugin skills rather than failing the run.
pub(super) async fn run_plugin_snapshot(pool: &PgPool, run: &AgentRun) -> Vec<Id> {
    PluginService::new(pool)
        .run_plugin_ids(run.agent_id)
        .await
        .unwrap_or_else(|err| {
            tracing::warn!(run_id = %run.id, agent_id = %run.agent_id, error = %err, "failed to load run plugins; running without plugin skills");
            Vec::new()
        })
}

fn chat_context_input_base<'a>(
    agent: &'a crate::domain::agent::Agent,
    agent_key: &'a str,
    cwd_str: &'a str,
    latest_comments: &'a str,
) -> ContextInput<'a> {
    ContextInput {
        ticket_title: "Agent Chat",
        ticket_description: "",
        ticket_status: "n/a",
        ticket_substatus: None,
        agent_name: &agent.name,
        agent_key,
        agent_role: &agent.role,
        agent_responsibilities: &agent.responsibilities,
        agent_system_prompt: &agent.system_prompt,
        repo_name: None,
        repo_remote_url: None,
        repo_default_branch: None,
        worktree_path: Some(cwd_str),
        latest_comments: Some(latest_comments),
        project_rules: None,
        resume_context: None,
        context_profile: ContextProfile::Conversation,
        human_request: None,
        ticket_id: None,
        assignee_agent_key: None,
        thread_excerpt: None,
        has_attachments: false,
        planning_run: false,
        proposable_write_tools: &[],
        browser: None,
    }
}

/// Writes the chat context. `resumed` sends only the latest human message (the
/// provider session already holds earlier turns); otherwise `text` is the full
/// transcript. `has_attachments` says whether `text` lists any attachments.
#[allow(clippy::too_many_arguments)]
async fn write_chat_context(
    state: &AppState,
    pool: &PgPool,
    plugin_ids: &[Id],
    agent: &crate::domain::agent::Agent,
    agent_key: &str,
    cwd: &std::path::Path,
    text: &str,
    has_attachments: bool,
    resumed: bool,
) -> anyhow::Result<()> {
    let cwd_str = cwd.to_string_lossy();
    let mut input = chat_context_input_base(agent, agent_key, &cwd_str, text);
    input.has_attachments = has_attachments;
    if resumed {
        input.latest_comments = None;
        input.human_request = Some(HumanRequest {
            body: text,
            posted_at: "",
            mode_label: "Chat",
        });
    }
    let write_tools = load_proposable_write_tools(state, pool, plugin_ids).await;
    let capability: Vec<crate::services::context_builder::CapabilityTool<'_>> = write_tools
        .iter()
        .map(|t| crate::services::context_builder::CapabilityTool {
            plugin: t.plugin.as_str(),
            tool: t.tool.as_str(),
            description: t.description.as_str(),
        })
        .collect();
    input.proposable_write_tools = &capability;
    let logged_in_hosts = if let Some(browser) = &state.browser {
        browser.logged_in_hosts().await
    } else {
        Vec::new()
    };
    let browser_available = state.browser.is_some();
    if browser_available {
        input.browser = Some(crate::services::context_builder::BrowserCapability {
            logged_in_hosts: &logged_in_hosts,
            act_enabled: agent.browser_actions_enabled,
            act_allowlist: &agent.browser_site_allowlist,
        });
    }
    let mut skills = state.skills.skills_for(plugin_ids);
    if write_tools.is_empty() && !browser_available {
        skills.retain(|s| s.id != crate::plugins::builtin::COPPICE_ASSISTANT_SKILL);
    }
    let markdown = build_tool_first_context(&input, &skills, None);
    write_context_document(cwd, &markdown)?;
    Ok(())
}

async fn load_proposable_write_tools(
    state: &AppState,
    pool: &PgPool,
    plugin_ids: &[Id],
) -> Vec<crate::mcp::registry::ProposableWriteTool> {
    if plugin_ids.is_empty() {
        return Vec::new();
    }
    let plugin_names: Vec<(Id, String)> =
        match sqlx::query_as("SELECT id, name FROM plugins WHERE id = ANY($1)")
            .bind(plugin_ids)
            .fetch_all(pool)
            .await
        {
            Ok(rows) => rows,
            Err(err) => {
                tracing::warn!(error = %err, "failed to load plugin names for proposable tools");
                return Vec::new();
            }
        };
    state
        .tools
        .proposable_write_tools(plugin_ids, &plugin_names)
        .await
}

#[allow(clippy::too_many_arguments)]
async fn invoke_chat_provider(
    state: &AppState,
    pool: &PgPool,
    run: &AgentRun,
    agent: &crate::domain::agent::Agent,
    agent_key: &str,
    connector_name: &str,
    context_path: &std::path::Path,
    stream: Arc<crate::sessions::run_registry::RunStreamHandle>,
    cancel_rx: watch::Receiver<bool>,
    resume_session_id: Option<String>,
    mcp: McpAccess,
    launch_prompt: String,
) -> Result<AgentRunResult, ProviderError> {
    let connector = state
        .connectors
        .registry_for(connector_name, crate::connectors_runtime::READINESS_WAIT)
        .await
        .get(connector_name)
        .ok_or_else(|| {
            let reason = crate::connectors_runtime::missing_reason_from_state(
                connector_name,
                &state.connectors,
                &state.connector_probes,
            );
            ProviderError::InvalidInput(reason.message)
        })?;
    let (session_created_tx, session_persisted) =
        match spawn_chat_session_created_tx(pool.clone(), run.id, connector_name) {
            Some((tx, persisted)) => (Some(tx), Some(persisted)),
            None => (None, None),
        };
    let result = connector
        .run(AgentRunInput {
            agent_id: run.agent_id.to_string(),
            agent_key: agent_key.to_string(),
            agent_role: agent.role.clone(),
            job_type: run.job_type.clone(),
            ticket_id: None,
            ticket_status: None,
            context_profile: ContextProfile::Conversation,
            context_path: context_path.to_string_lossy().into_owned(),
            run_id: Some(run.id.to_string()),
            chat_session_id: run.chat_session_id.map(|id| id.to_string()),
            artifacts_dir: Some(state.config.storage.artifacts_dir.clone()),
            model_provider: agent.model_provider.clone(),
            model: agent.model.clone(),
            thinking_level: agent.thinking_level,
            stream: Some(stream.clone()),
            cancel_rx: Some(cancel_rx),
            session_created_tx,
            resume_context: None,
            resume_session_id,
            read_only_tools: true,
            mcp: Some(mcp),
            launch_prompt: Some(launch_prompt),
        })
        .await;
    // The publisher task writes `agent_runs.session_id` after the CLI emits it.
    // Wait so a failed `--session` attempt cannot record its id after the
    // caller has cleared that row for the one retry.
    if let Some(persisted) = session_persisted {
        let _ = persisted.await;
    }
    crate::services::run_service::record_reported_model(pool, run.id, &stream).await;
    crate::services::usage_service::record_usage(pool, run.id, &stream).await;
    result
}

async fn chat_result_ready_to_save(
    pool: &PgPool,
    run_id: Id,
    stream: &crate::sessions::run_registry::RunStreamHandle,
) -> Option<AgentRunResult> {
    if let Ok(Some(submitted)) =
        crate::mcp::tools::result::take_submitted_result(pool, run_id).await
    {
        return Some(submitted);
    }
    let mut texts = Vec::new();
    let mut summary = None;
    for message in stream.buffered_tail() {
        let crate::sessions::LiveMessage::Event { event } = message else {
            continue;
        };
        let ty = event.get("type").and_then(|v| v.as_str()).unwrap_or("");
        if ty.ends_with(".console.result") {
            if let Some(text) = event
                .get("contract")
                .and_then(|contract| contract.get("summary"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|text| !text.is_empty())
            {
                summary = Some(text.to_string());
            }
        } else if ty.ends_with(".console.text") {
            if let Some(text) = event
                .get("markdown")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|text| !text.is_empty())
            {
                texts.push(text.to_string());
            }
        }
    }
    let summary = summary.or_else(|| {
        let joined = texts.join("\n\n");
        if joined.trim().is_empty() {
            None
        } else {
            Some(joined)
        }
    })?;
    serde_json::from_value(serde_json::json!({
        "status": "done",
        "summary": summary,
    }))
    .ok()
}

async fn persist_chat_agent_reply(
    pool: &PgPool,
    session_id: Id,
    run_id: Id,
    result: &AgentRunResult,
) -> anyhow::Result<()> {
    let summary = match result {
        AgentRunResult::Done { summary, .. }
        | AgentRunResult::Blocked { summary, .. }
        | AgentRunResult::Continued { summary, .. } => summary.clone(),
    };
    let proposals = match result {
        AgentRunResult::Done {
            actions: Some(actions),
            ..
        } => match crate::domain::chat_action::parse_chat_actions(actions) {
            Ok(list) => crate::domain::chat_action::proposals_metadata(&list),
            Err(err) => {
                tracing::warn!(%run_id, error = %err, "dropping invalid chat proposals");
                None
            }
        },
        _ => None,
    };
    let questions = match result {
        AgentRunResult::Done { questions, .. } if !questions.is_empty() => {
            if questions.len() > crate::copy::plan::MAX_PLAN_QUESTIONS {
                tracing::warn!(
                    %run_id,
                    count = questions.len(),
                    "dropping invalid chat questions (too many)"
                );
                Vec::new()
            } else {
                questions.clone()
            }
        }
        _ => Vec::new(),
    };
    let action_metadata =
        crate::domain::chat_action::merge_questions_metadata(proposals, &questions);
    crate::services::chat_service::ChatService::new(pool)
        .append_agent_message_with_proposals(session_id, run_id, &summary, action_metadata)
        .await
        .context("persist agent chat message")?;
    Ok(())
}

async fn execute_chat_turn(
    state: &AppState,
    pool: &PgPool,
    run_svc: &RunService<'_>,
    run: &crate::domain::run::AgentRun,
) -> anyhow::Result<()> {
    use crate::services::chat_cwd::resolve_chat_cwd;
    use crate::services::chat_service::ChatService;

    let session_id = run
        .chat_session_id
        .context("chat turn has no chat_session_id")?;
    let session = ChatService::new(pool)
        .get_session_by_id(session_id)
        .await
        .context("load chat session")?;
    let agent = AgentService::new(pool)
        .get(run.agent_id)
        .await
        .context("load agent")?;
    if let Some(message) = crate::providers::chat_unavailable_message(&agent.connector) {
        anyhow::bail!(message);
    }
    let agent_key = agent
        .preset_source
        .clone()
        .unwrap_or_else(|| slugify(&agent.name));
    let cwd = resolve_chat_cwd(
        std::path::Path::new(&state.config.agent.worktrees_path),
        session_id,
    )
    .context("resolve chat cwd")?;
    crate::services::chat_workspace::on_chat_turn(state, pool, session_id, session.board_id).await;
    let cwd_str = cwd.to_string_lossy().into_owned();

    let stream = state.run_streams.register(run.id);
    crate::services::run_service::spawn_reported_model_writer(pool.clone(), run.id, &stream);
    crate::services::usage_service::track_run(pool, run.id, &agent.connector, &stream).await;
    let cancel_rx = stream.cancelled_rx();

    run_svc
        .mark_running(run.id)
        .await
        .context("mark chat run running")?;

    let plugin_ids = run_plugin_snapshot(pool, run).await;
    let grant = grant_for_run(
        state,
        pool,
        NewRunToolScope {
            run_id: run.id,
            agent_id: run.agent_id,
            ticket_id: None,
            chat_session_id: Some(session_id),
            // Kept so open_repo and REPOS.md can mark the board's focus repo.
            // Conversation tools do not use it to narrow ticket or knowledge reads.
            board_id: session.board_id,
            profile: ContextProfile::Conversation,
            job_type: run.job_type.clone(),
            compaction_ticket_ids: Vec::new(),
            plugin_ids: plugin_ids.clone(),
        },
    )
    .await
    .context("mint chat tool token")?;

    let connector_name = agent.connector.as_str();
    let stored_resume = session
        .provider_session_id
        .clone()
        .filter(|s| !s.is_empty());
    let connector_matches = session.provider_session_connector.as_deref() == Some(connector_name);
    let mut chat_resume_attempted = false;
    let mut chat_resume_used = false;
    let mut chat_resume_fallback = false;

    let chat_turn_started = std::time::Instant::now();
    let queue_wait_ms = (time::OffsetDateTime::now_utc() - run.created_at)
        .whole_milliseconds()
        .max(0) as u64;
    tracing::info!(
        run_id = %run.id,
        chat_session_id = %session_id,
        agent_id = %run.agent_id,
        cwd = %cwd_str,
        connector = connector_name,
        queue_wait_ms,
        "chat turn started"
    );

    let (loaded_body, human_has_attachments) = if let Some(mid) = run.chat_message_id {
        ChatService::new(pool)
            .render_message(mid)
            .await
            .context("load triggering human message")?
    } else {
        (String::new(), false)
    };
    let human_body = match crate::services::browser_sign_in_service::BrowserSignInService::new(pool)
        .follow_up_prompt(run.id, None)
        .await
    {
        Ok(Some(brief)) => brief,
        _ => loaded_body,
    };

    ChatService::new(pool)
        .stage_attachments_into_cwd(session_id, &cwd)
        .await
        .context("stage chat attachments into cwd")?;

    let context_path = cwd.join(".agent").join("context.md");

    let mut reply_saved_at = None;
    let provider_result = {
        let provider_fut = async {
            Ok::<_, anyhow::Error>(if stored_resume.is_some() && connector_matches {
                chat_resume_attempted = true;
                chat_resume_used = true;
                write_chat_context(
                    state,
                    pool,
                    &plugin_ids,
                    &agent,
                    &agent_key,
                    &cwd,
                    &human_body,
                    human_has_attachments,
                    true,
                )
                .await
                .context("write slim chat context")?;
                match invoke_chat_provider(
                    state,
                    pool,
                    run,
                    &agent,
                    &agent_key,
                    connector_name,
                    &context_path,
                    stream.clone(),
                    cancel_rx.clone(),
                    stored_resume.clone(),
                    grant.access.clone(),
                    crate::sessions::opencode_events::chat_launch_prompt(&human_body, true),
                )
                .await
                {
                    Ok(result) => Ok(result),
                    Err(err) if is_resume_session_invalid(&err) => {
                        chat_resume_used = false;
                        chat_resume_fallback = true;
                        tracing::info!(
                            connector = connector_name,
                            chat_resume_fallback = true,
                            "chat resume invalid, using full transcript fallback"
                        );
                        // One retry, without the stale id. A second failure is not resumed.
                        ChatService::new(pool)
                            .clear_provider_session(session_id)
                            .await
                            .context("clear stale chat provider session")?;
                        run_svc
                            .clear_session_id(run.id)
                            .await
                            .context("clear stale run session id")?;
                        let (transcript, has_attachments) = ChatService::new(pool)
                            .format_model_transcript_with_attachments(
                                session_id,
                                state.config.knowledge.context_budget.latest_comments,
                            )
                            .await
                            .context("format chat transcript for fallback")?;
                        write_chat_context(
                            state,
                            pool,
                            &plugin_ids,
                            &agent,
                            &agent_key,
                            &cwd,
                            &transcript,
                            has_attachments,
                            false,
                        )
                        .await
                        .context("write full chat context fallback")?;
                        invoke_chat_provider(
                            state,
                            pool,
                            run,
                            &agent,
                            &agent_key,
                            connector_name,
                            &context_path,
                            stream.clone(),
                            cancel_rx,
                            None,
                            grant.access.clone(),
                            crate::sessions::opencode_events::chat_launch_prompt(
                                &transcript,
                                false,
                            ),
                        )
                        .await
                    }
                    Err(err) => Err(err),
                }
            } else {
                let (transcript, has_attachments) = ChatService::new(pool)
                    .format_model_transcript_with_attachments(
                        session_id,
                        state.config.knowledge.context_budget.latest_comments,
                    )
                    .await
                    .context("format chat transcript")?;
                write_chat_context(
                    state,
                    pool,
                    &plugin_ids,
                    &agent,
                    &agent_key,
                    &cwd,
                    &transcript,
                    has_attachments,
                    false,
                )
                .await
                .context("write chat context")?;
                invoke_chat_provider(
                    state,
                    pool,
                    run,
                    &agent,
                    &agent_key,
                    connector_name,
                    &context_path,
                    stream.clone(),
                    cancel_rx,
                    None,
                    grant.access.clone(),
                    crate::sessions::opencode_events::chat_launch_prompt(&transcript, false),
                )
                .await
            })
        };
        tokio::pin!(provider_fut);
        let mut ready = stream.subscribe_result_ready();
        loop {
            tokio::select! {
                biased;
                result = &mut provider_fut => break result?,
                changed = ready.changed(), if reply_saved_at.is_none() => {
                    if changed.is_err() || !*ready.borrow() {
                        continue;
                    }
                    stream.flush_console();
                    if let Some(result) = chat_result_ready_to_save(pool, run.id, &stream).await {
                        persist_chat_agent_reply(pool, session_id, run.id, &result).await?;
                        reply_saved_at = Some(std::time::Instant::now());
                    }
                }
            }
        }
    };
    stream.flush_console();
    grant.revoke().await;
    let provider_result = prefer_submitted_result(pool, run.id, provider_result).await;

    let result = match provider_result {
        Ok(result) => result,
        Err(ProviderError::Cancelled) => {
            best_effort_persist_artifacts(
                state,
                &stream,
                run.id,
                connector_name,
                None,
                "after cancel",
            );
            state.run_streams.remove(run.id);
            return Err(JobCancelled.into());
        }
        Err(err) => {
            let _ = ChatService::new(pool)
                .clear_provider_session(session_id)
                .await;
            best_effort_persist_artifacts(
                state,
                &stream,
                run.id,
                connector_name,
                None,
                "after provider error",
            );
            state.run_streams.remove(run.id);
            return Err(anyhow::Error::new(err)
                .context(format!("connector `{connector_name}` chat turn failed")));
        }
    };

    if run_svc.is_cancelled(run.id).await? {
        best_effort_persist_artifacts(state, &stream, run.id, connector_name, None, "after cancel");
        state.run_streams.remove(run.id);
        return Err(JobCancelled.into());
    }

    let run_status = match &result {
        AgentRunResult::Done { .. } | AgentRunResult::Continued { .. } => RunStatus::Succeeded,
        AgentRunResult::Blocked { .. } => RunStatus::Blocked,
    };

    let reply_saved = if let Some(saved) = reply_saved_at {
        saved
    } else {
        persist_chat_agent_reply(pool, session_id, run.id, &result).await?;
        std::time::Instant::now()
    };

    let finished_run = run_svc
        .finish_run(run.id, run_status, Some(cwd_str), None)
        .await
        .context("finish chat run")?;

    let mut provider_sid = run_session_id(pool, run.id).await;
    if provider_sid.is_none() && connector_supports_chat_resume(connector_name) {
        for _ in 0..50 {
            tokio::time::sleep(Duration::from_millis(10)).await;
            provider_sid = run_session_id(pool, run.id).await;
            if provider_sid.is_some() {
                break;
            }
        }
    }
    if let Some(sid) = provider_sid {
        ChatService::new(pool)
            .set_provider_session(session_id, connector_name, &sid)
            .await
            .context("persist chat provider session id")?;
    }

    let session_id_opt = run_session_id(pool, run.id).await;
    persist_artifacts(state, &stream, run.id, connector_name, session_id_opt)?;
    state.run_streams.remove(run.id);

    let timing = stream.stream_timing();
    let turn_started = chat_turn_started;
    let ms = |mark: Option<std::time::Instant>| {
        mark.map(|at| at.saturating_duration_since(turn_started).as_millis() as u64)
    };
    tracing::info!(
        connector = connector_name,
        chat_resume_attempted,
        chat_resume_used,
        chat_resume_fallback,
        run_id = %run.id,
        chat_session_id = %session_id,
        queue_wait_ms = queue_wait_ms,
        process_start_ms = ms(timing.process_started),
        first_text_ms = ms(timing.first_text),
        last_text_ms = ms(timing.last_text),
        reply_saved_ms = reply_saved.saturating_duration_since(turn_started).as_millis() as u64,
        "chat turn timing"
    );

    tracing::info!(
        connector = connector_name,
        chat_resume_attempted,
        chat_resume_used,
        chat_resume_fallback,
        run_id = %run.id,
        chat_session_id = %session_id,
        "chat turn finished"
    );

    publish_run_finished(
        state,
        pool,
        run.id,
        None,
        run.agent_id,
        finished_run.status,
        finished_run.error_message,
    )
    .await;

    Ok(())
}

/// How long a session snapshot must stay unchanged before it is checkpointed.
const SNAPSHOT_IDLE: Duration = Duration::from_secs(3);

/// Write the session snapshot once the session goes quiet, instead of on a
/// fixed timer. The end of the run writes it once more.
fn spawn_snapshot_checkpoints(
    stream: &Arc<crate::sessions::run_registry::RunStreamHandle>,
    artifacts_dir: &str,
    run_id: Id,
) {
    let handle = stream.clone();
    let paths = RunArtifactPaths::new(artifacts_dir, run_id.as_ref());
    let mut changes = stream.subscribe_snapshot_changes();
    let mut cancelled = stream.cancelled_rx();
    tokio::spawn(async move {
        loop {
            tokio::select! {
                changed = changes.changed() => {
                    if changed.is_err() {
                        return;
                    }
                }
                _ = cancelled.changed() => return,
            }
            // Wait for the session to go idle.
            loop {
                tokio::select! {
                    _ = tokio::time::sleep(SNAPSHOT_IDLE) => break,
                    changed = changes.changed() => {
                        if changed.is_err() {
                            return;
                        }
                    }
                    _ = cancelled.changed() => return,
                }
            }
            if let Some(snap) = handle.snapshot() {
                let _ = ArtifactService::write_session_snapshot(&paths, &snap);
            }
        }
    });
}

fn persist_artifacts(
    state: &AppState,
    stream: &crate::sessions::run_registry::RunStreamHandle,
    run_id: Id,
    connector_name: &str,
    session_id: Option<String>,
) -> anyhow::Result<()> {
    persist_artifacts_to_dir(
        &state.config.storage.artifacts_dir,
        stream,
        run_id,
        connector_name,
        session_id,
    )
}

/// Artifact persistence must never replace the real run failure (e.g. missing CLI)
/// with a secondary ENOENT from creating artifact files.
fn best_effort_persist_artifacts(
    state: &AppState,
    stream: &crate::sessions::run_registry::RunStreamHandle,
    run_id: Id,
    connector_name: &str,
    session_id: Option<String>,
    when: &str,
) {
    if let Err(err) = persist_artifacts(state, stream, run_id, connector_name, session_id) {
        tracing::warn!(
            run_id = %run_id,
            connector = connector_name,
            when,
            error = %err,
            "failed to persist run artifacts"
        );
    }
}

fn persist_artifacts_to_dir(
    artifacts_dir: &str,
    stream: &crate::sessions::run_registry::RunStreamHandle,
    run_id: Id,
    connector_name: &str,
    session_id: Option<String>,
) -> anyhow::Result<()> {
    let paths = RunArtifactPaths::new(artifacts_dir, run_id.as_ref());
    if let Some(snap) = stream.snapshot() {
        let _ = ArtifactService::write_session_snapshot(&paths, &snap);
    }
    if let Some(log) = stream.artifact_log() {
        // Console events and frames were appended as they arrived.
        log.flush();
        return ArtifactService::write_meta(
            &paths,
            &RunArtifactMeta {
                provider: connector_name.into(),
                session_id,
                frame_count: log.frame_count(),
                ended_at: time::OffsetDateTime::now_utc()
                    .format(&Rfc3339)
                    .unwrap_or_default(),
            },
        )
        .map_err(Into::into);
    }
    let messages = stream.buffered_tail();
    let mut log_bytes = Vec::new();
    let mut frame_count = 0u64;
    let mut console_events = Vec::new();
    for msg in &messages {
        match msg {
            crate::sessions::LiveMessage::Frame { data, .. } => {
                log_bytes.extend_from_slice(data);
                frame_count += 1;
            }
            crate::sessions::LiveMessage::Event { event }
                if event
                    .get("type")
                    .and_then(|v| v.as_str())
                    .is_some_and(is_console_event_type) =>
            {
                console_events.push(event.clone());
            }
            _ => {}
        }
    }
    if !console_events.is_empty() {
        ArtifactService::write_console_events(&paths, &console_events)?;
    }
    if !log_bytes.is_empty() {
        ArtifactService::write_terminal_log(&paths, &log_bytes)?;
    } else if !console_events.is_empty() {
        ArtifactService::write_terminal_log(&paths, b"")?;
    }
    ArtifactService::write_meta(
        &paths,
        &RunArtifactMeta {
            provider: connector_name.into(),
            session_id,
            frame_count,
            ended_at: time::OffsetDateTime::now_utc()
                .format(&Rfc3339)
                .unwrap_or_default(),
        },
    )?;
    Ok(())
}

fn is_review_agent(agent: &crate::domain::agent::Agent) -> bool {
    if is_tech_lead_agent(agent) || matches!(agent.preset_source.as_deref(), Some("reviewer")) {
        return true;
    }
    let role = agent.role.to_lowercase();
    role.contains("review")
}

fn is_tech_lead_agent(agent: &crate::domain::agent::Agent) -> bool {
    if matches!(agent.preset_source.as_deref(), Some("tech_lead")) {
        return true;
    }
    let role = agent.role.to_ascii_lowercase();
    role.contains("tech lead") || role.contains("technical lead")
}

fn is_qc_agent(agent: &crate::domain::agent::Agent) -> bool {
    crate::domain::workflow::is_qc_identity(
        agent.preset_source.as_deref().unwrap_or(""),
        &agent.role,
    )
}

/// Whether a successful `work_on_ticket` run should auto-commit worktree changes.
///
/// QC is verification-only in `in_qa`: it must not present its (potential) edits as
/// committed implementation work. Skip git finalization for QC verification runs so
/// any stray changes never become the ticket's implementation commit.
fn should_finalize_worktree_git(
    agent: &crate::domain::agent::Agent,
    ticket_status: TicketStatus,
) -> bool {
    !(is_qc_agent(agent) && ticket_status == TicketStatus::InQa)
}

/// Implementation done-results carry the reviewer brief. Review, QC verification,
/// and Ready tech-lead refinement do not replace it.
fn should_capture_reviewer_brief(
    run: &crate::domain::run::AgentRun,
    agent: &crate::domain::agent::Agent,
    ticket_status: TicketStatus,
) -> bool {
    if run.job_type != "work_on_ticket" {
        return false;
    }
    let agent_key = agent
        .preset_source
        .clone()
        .unwrap_or_else(|| slugify(&agent.name));
    if is_ready_tech_lead_refinement(
        run.context_profile,
        &run.job_type,
        status_to_str(ticket_status),
        &agent_key,
        &agent.role,
    ) {
        return false;
    }
    if is_qc_agent(agent) && ticket_status == TicketStatus::InQa {
        return false;
    }
    if is_review_agent(agent) && ticket_status == TicketStatus::InReview {
        return false;
    }
    true
}

/// Criteria results come from implementation and QC. Review and Ready tech-lead
/// refinement do not replace them.
fn should_capture_criteria_results(
    run: &crate::domain::run::AgentRun,
    agent: &crate::domain::agent::Agent,
    ticket_status: TicketStatus,
) -> bool {
    if run.job_type != "work_on_ticket" {
        return false;
    }
    let agent_key = agent
        .preset_source
        .clone()
        .unwrap_or_else(|| slugify(&agent.name));
    if is_ready_tech_lead_refinement(
        run.context_profile,
        &run.job_type,
        status_to_str(ticket_status),
        &agent_key,
        &agent.role,
    ) {
        return false;
    }
    if is_review_agent(agent) && ticket_status == TicketStatus::InReview {
        return false;
    }
    true
}

/// Keep the latest non-empty session id, including one emitted by a resume retry.
async fn persist_session_updates(
    mut rx: watch::Receiver<String>,
    pool: sqlx::PgPool,
    run_id: Id,
    connector: String,
) {
    loop {
        if rx.changed().await.is_err() {
            break;
        }
        let sid = rx.borrow().clone();
        if sid.is_empty() {
            continue;
        }
        let _ = RunService::new(&pool)
            .set_session_id(run_id, &sid, &connector)
            .await;
    }
}

fn should_finalize_run_git(
    run: &crate::domain::run::AgentRun,
    agent: &crate::domain::agent::Agent,
    ticket_status: TicketStatus,
) -> bool {
    if run.job_type != "work_on_ticket" {
        return false;
    }
    let agent_key = agent
        .preset_source
        .clone()
        .unwrap_or_else(|| slugify(&agent.name));
    !is_ready_tech_lead_refinement(
        run.context_profile,
        &run.job_type,
        status_to_str(ticket_status),
        &agent_key,
        &agent.role,
    ) && should_finalize_worktree_git(agent, ticket_status)
}

fn consultation_request_from_trigger(
    body: &str,
    mention: &crate::domain::mention::TicketMention,
    target_agent_id: Id,
) -> anyhow::Result<String> {
    if mention.mentioned_agent_id != target_agent_id {
        anyhow::bail!("consultation trigger mention targets a different agent");
    }

    // Blocked work mentions predate structured requests. The resume link is the
    // durable discriminator for their legacy clarification semantics.
    if mention.resume_agent_id.is_some() {
        return Ok(body.to_string());
    }

    agent_request_for_target_from_comment(body, target_agent_id)
        .map(|request| request.request)
        .context("structured consultation trigger lacks stable target metadata")
}

async fn run_session_id(pool: &PgPool, run_id: Id) -> Option<String> {
    RunService::new(pool)
        .get(run_id)
        .await
        .ok()
        .and_then(|r| r.session_id)
}

/// For continuation runs on connectors with `caps.run_resume` (claude-code, cursor), look
/// up the previous run's session_id so the connector can pass `--resume <session_id>` to
/// maintain conversation context.
///
/// Note: codex session resume is not implemented here. The codex connector includes
/// the `--resume` flag in its command invocation, but session resume is documented
/// as unreliable for codex (see docs/providers/codex.md). Cross-run continuity uses
/// the `Continued` + context.md checkpoint path instead, which is provider-agnostic.
async fn load_resume_session_id(
    pool: &PgPool,
    run: &crate::domain::run::AgentRun,
    connector_name: &str,
) -> Option<String> {
    if !crate::providers::descriptor(connector_name).is_some_and(|d| d.caps.run_resume) {
        return None;
    }
    if run.job_type != "work_on_ticket" {
        return None;
    }
    let ticket_id = run.ticket_id?;
    RunService::new(pool)
        .latest_ticket_session(ticket_id, run.agent_id, connector_name, run.id)
        .await
        .ok()
        .flatten()
}

async fn fail_job(
    pool: &PgPool,
    run_id: Id,
    job_id: Id,
    message: &str,
) -> anyhow::Result<AgentRun> {
    let run = RunService::new(pool)
        .finish_failed(run_id, message)
        .await
        .context("finish run failed")?;
    JobService::new(pool)
        .mark_failed(job_id, message)
        .await
        .context("mark job failed")?;
    Ok(run)
}

fn human_request_mode_label(profile: ContextProfile) -> Option<&'static str> {
    match profile {
        ContextProfile::HumanAgent => Some("Agent"),
        ContextProfile::HumanChat => Some("Chat"),
        ContextProfile::Full
        | ContextProfile::Conversation
        | ContextProfile::KnowledgeCompaction
        | ContextProfile::ConnectorCheck => None,
    }
}

/// Adds the knowledge index to the context. A failed lookup only costs the
/// index, never the run.
fn append_index(markdown: &mut String, index: Result<Option<String>, sqlx::Error>) {
    match index {
        Ok(Some(section)) => {
            markdown.push('\n');
            markdown.push_str(&section);
        }
        Ok(None) => {}
        Err(err) => tracing::warn!(error = %err, "knowledge index skipped"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::agent::Agent;
    #[tokio::test]
    async fn a_resume_retry_records_the_new_session_id() {
        let pool = crate::db::shared_test_pool().await.expect("test database");
        let agent = AgentService::new(&pool)
            .create(
                "Resume",
                "Operator",
                &[],
                "You work.",
                Some("claude-code"),
                None,
                None,
                None,
                Some(true),
            )
            .await
            .expect("agent");
        let board_id = Id::new();
        sqlx::query("INSERT INTO boards (id, name, slug) VALUES ($1, 'Board', $2)")
            .bind(board_id)
            .bind(format!("board-{board_id}"))
            .execute(&pool)
            .await
            .expect("board");
        let ticket_id = Id::new();
        sqlx::query(
            "INSERT INTO tickets (id, board_id, title, status, created_by) VALUES ($1, $2, 'Work', 'in_progress', 'test')",
        )
        .bind(ticket_id)
        .bind(board_id)
        .execute(&pool)
        .await
        .expect("ticket");
        let run_id = Id::new();
        sqlx::query(
            r#"
            INSERT INTO agent_runs (
                id, ticket_id, agent_id, job_type, status, sandbox_profile_id, context_profile
            )
            VALUES ($1, $2, $3, 'work_on_ticket', 'running', 'default', 'full')
            "#,
        )
        .bind(run_id)
        .bind(ticket_id)
        .bind(agent.id)
        .execute(&pool)
        .await
        .expect("run");
        let (tx, rx) = watch::channel(String::new());
        let handle = tokio::spawn(persist_session_updates(
            rx,
            pool.clone(),
            run_id,
            "claude-code".into(),
        ));
        tx.send("stale-session".into()).expect("stale");
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        loop {
            let sid: Option<String> =
                sqlx::query_scalar("SELECT session_id FROM agent_runs WHERE id = $1")
                    .bind(run_id)
                    .fetch_one(&pool)
                    .await
                    .expect("session");
            if sid.as_deref() == Some("stale-session") {
                break;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "stale session was not stored"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        tx.send("fresh-session".into()).expect("fresh");
        drop(tx);
        handle.await.expect("recorder");
        let sid: String = sqlx::query_scalar("SELECT session_id FROM agent_runs WHERE id = $1")
            .bind(run_id)
            .fetch_one(&pool)
            .await
            .expect("final session");
        assert_eq!(sid, "fresh-session");
    }

    #[test]
    fn index_query_failure_does_not_fail_the_run() {
        let mut markdown = "# Agent\n".to_string();
        append_index(&mut markdown, Err(sqlx::Error::PoolTimedOut));
        assert_eq!(markdown, "# Agent\n");
        append_index(&mut markdown, Ok(None));
        assert_eq!(markdown, "# Agent\n");
        append_index(
            &mut markdown,
            Ok(Some("# Possibly relevant knowledge\n".into())),
        );
        assert_eq!(markdown, "# Agent\n\n# Possibly relevant knowledge\n");
    }

    use crate::domain::mention::{MentionStatus, TicketMention};
    use crate::providers::codex_console::CodexConsolePublisher;
    use crate::providers::cursor_console::CursorConsolePublisher;
    use crate::providers::AgentRequest;
    use crate::services::agent_request::{
        append_agent_requests_to_comment, replace_agent_requests_in_comment, ResolvedAgentRequest,
    };
    use crate::sessions::run_registry::RunStreamRegistry;
    use crate::sessions::LiveMessage;
    use time::OffsetDateTime;

    fn test_agent(role: &str, preset_source: Option<&str>) -> Agent {
        Agent {
            id: Id::new(),
            name: format!("{role} Agent"),
            role: role.into(),
            responsibilities: vec![],
            system_prompt: String::new(),
            connector: "mock".into(),
            model_provider: None,
            model: None,
            thinking_level: None,
            browser_actions_enabled: false,
            browser_site_allowlist: vec![],
            enabled: true,
            preset_source: preset_source.map(str::to_string),
            archived_at: None,
            created_at: OffsetDateTime::now_utc(),
            updated_at: OffsetDateTime::now_utc(),
        }
    }

    fn test_run(job_type: &str) -> AgentRun {
        AgentRun {
            id: Id::new(),
            ticket_id: Some(Id::new()),
            chat_session_id: None,
            chat_message_id: None,
            agent_id: Id::new(),
            job_type: job_type.into(),
            status: RunStatus::Running,
            sandbox_profile_id: "permissive-default".into(),
            worktree_path: None,
            branch_name: None,
            error_message: None,
            session_id: None,
            context_profile: ContextProfile::Full,
            trigger_comment_id: None,
            started_at: None,
            ended_at: None,
            created_at: OffsetDateTime::now_utc(),
            console_kind: None,
        }
    }

    #[test]
    fn is_qc_agent_matches_preset_and_role() {
        assert!(is_qc_agent(&test_agent("QC", Some("qc"))));
        assert!(is_qc_agent(&test_agent("QC", None)));
        assert!(is_qc_agent(&test_agent("Quality Engineer", None)));
        assert!(!is_qc_agent(&test_agent(
            "Backend Engineer",
            Some("backend_engineer")
        )));
        assert!(!is_qc_agent(&test_agent("Reviewer", Some("reviewer"))));
    }

    #[test]
    fn should_not_finalize_git_for_qc_verification_in_qa() {
        let qc = test_agent("QC", Some("qc"));
        assert!(!should_finalize_worktree_git(&qc, TicketStatus::InQa));
    }

    #[test]
    fn should_not_finalize_git_for_ready_tech_lead() {
        let tech_lead = test_agent("Technical Lead", Some("tech_lead"));
        assert!(!should_finalize_run_git(
            &test_run("work_on_ticket"),
            &tech_lead,
            TicketStatus::Ready
        ));
    }

    #[test]
    fn ready_tech_lead_human_agent_run_still_finalizes_git() {
        let tech_lead = test_agent("Technical Lead", Some("tech_lead"));
        let mut run = test_run("work_on_ticket");
        run.context_profile = ContextProfile::HumanAgent;

        assert!(should_finalize_run_git(
            &run,
            &tech_lead,
            TicketStatus::Ready
        ));
    }

    #[test]
    fn ready_implementer_still_finalizes_git() {
        let engineer = test_agent("Backend Engineer", Some("backend_engineer"));
        assert!(should_finalize_worktree_git(&engineer, TicketStatus::Ready));
    }

    #[test]
    fn should_finalize_git_for_engineer_work() {
        let engineer = test_agent("Backend Engineer", Some("backend_engineer"));
        assert!(should_finalize_worktree_git(
            &engineer,
            TicketStatus::InProgress
        ));
        assert!(should_finalize_worktree_git(&engineer, TicketStatus::InQa));
    }

    #[test]
    fn reviewer_brief_is_captured_from_implementation_only() {
        let engineer = test_agent("Backend Engineer", Some("backend_engineer"));
        assert!(should_capture_reviewer_brief(
            &test_run("work_on_ticket"),
            &engineer,
            TicketStatus::InProgress
        ));
        assert!(!should_capture_reviewer_brief(
            &test_run("respond_to_mention"),
            &engineer,
            TicketStatus::InProgress
        ));
        assert!(!should_capture_reviewer_brief(
            &test_run("plan_ticket"),
            &engineer,
            TicketStatus::PlanReview
        ));

        let qc = test_agent("QC", Some("qc"));
        assert!(!should_capture_reviewer_brief(
            &test_run("work_on_ticket"),
            &qc,
            TicketStatus::InQa
        ));
        assert!(should_capture_criteria_results(
            &test_run("work_on_ticket"),
            &qc,
            TicketStatus::InQa
        ));

        let reviewer = test_agent("Reviewer", Some("reviewer"));
        assert!(!should_capture_reviewer_brief(
            &test_run("work_on_ticket"),
            &reviewer,
            TicketStatus::InReview
        ));
        assert!(!should_capture_criteria_results(
            &test_run("work_on_ticket"),
            &reviewer,
            TicketStatus::InReview
        ));
    }

    #[test]
    fn consultation_run_never_finalizes_git_for_engineer() {
        let engineer = test_agent("Backend Engineer", Some("backend_engineer"));
        let response_run = test_run("respond_to_mention");
        assert!(!should_finalize_run_git(
            &response_run,
            &engineer,
            TicketStatus::InProgress
        ));
    }

    #[test]
    fn structured_consultation_uses_stable_target_metadata() {
        let target_agent_id = Id::new();
        let exact_request = "Review this boundary, and only this boundary.";
        let request = AgentRequest {
            agent_key: "old_agent_key".into(),
            intent: "consult".into(),
            request: exact_request.into(),
        };
        let mut body = "Source summary".to_string();
        append_agent_requests_to_comment(&mut body, std::slice::from_ref(&request));
        replace_agent_requests_in_comment(
            &mut body,
            std::slice::from_ref(&request),
            &[ResolvedAgentRequest {
                agent_id: target_agent_id,
                request: request.clone(),
            }],
        );
        let mention = TicketMention {
            id: Id::new(),
            ticket_id: Id::new(),
            comment_id: Id::new(),
            mentioned_agent_id: target_agent_id,
            resume_agent_id: None,
            status: MentionStatus::Pending,
        };

        assert_eq!(
            consultation_request_from_trigger(&body, &mention, target_agent_id)
                .expect("resolve stable request"),
            exact_request
        );
    }

    #[test]
    fn structured_consultation_without_stable_metadata_fails_closed() {
        let target_agent_id = Id::new();
        let mut body = "Source summary".to_string();
        append_agent_requests_to_comment(
            &mut body,
            &[AgentRequest {
                agent_key: "old_agent_key".into(),
                intent: "consult".into(),
                request: "Do not fall back to the source comment.".into(),
            }],
        );
        let mention = TicketMention {
            id: Id::new(),
            ticket_id: Id::new(),
            comment_id: Id::new(),
            mentioned_agent_id: target_agent_id,
            resume_agent_id: None,
            status: MentionStatus::Pending,
        };

        let error = consultation_request_from_trigger(&body, &mention, target_agent_id)
            .expect_err("unbound structured metadata must fail closed");
        assert!(error.to_string().contains("stable target metadata"));
    }

    #[test]
    fn legacy_clarification_uses_source_comment_with_resume_link() {
        let target_agent_id = Id::new();
        let body = "Which API option should I implement?";
        let mention = TicketMention {
            id: Id::new(),
            ticket_id: Id::new(),
            comment_id: Id::new(),
            mentioned_agent_id: target_agent_id,
            resume_agent_id: Some(Id::new()),
            status: MentionStatus::Pending,
        };

        assert_eq!(
            consultation_request_from_trigger(body, &mention, target_agent_id)
                .expect("resolve legacy clarification"),
            body
        );
    }

    #[test]
    fn should_finalize_git_for_reviewer_in_review() {
        let reviewer = test_agent("Reviewer", Some("reviewer"));
        assert!(should_finalize_worktree_git(
            &reviewer,
            TicketStatus::InReview
        ));
    }

    #[test]
    fn should_finalize_git_for_qc_outside_in_qa() {
        // The guard is scoped to in_qa verification; a QC run elsewhere still finalizes
        // (it should not normally occur, but the guard must not over-reach).
        let qc = test_agent("QC", Some("qc"));
        assert!(should_finalize_worktree_git(&qc, TicketStatus::InProgress));
    }

    #[test]
    fn console_event_type_filter() {
        for ty in [
            "claude.console.session",
            "claude.console.thinking",
            "claude.console.text",
            "claude.console.result",
            "claude.console.tool",
            "codex.console.session",
            "codex.console.thinking",
            "codex.console.text",
            "codex.console.result",
            "codex.console.tool",
            "cursor.console.session",
            "cursor.console.text",
            "cursor.console.result",
            "cursor.console.tool",
            "kilo.console.text",
            "kilo.console.result",
        ] {
            assert!(is_console_event_type(ty), "{ty}");
        }
        for ty in [
            "unrelated.event",
            "session.updated",
            "session.idle",
            "message.part.updated",
            "message.part.delta",
            "console.text",
            ".console.text",
            "claude.console.",
            "claude.console",
            "a.b.console.text",
            "claude.console.text.extra",
        ] {
            assert!(!is_console_event_type(ty), "{ty}");
        }
    }

    #[test]
    fn production_persistence_retains_codex_console_events_in_order() {
        let fixture_path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fixtures/codex/done.jsonl");
        let raw = std::fs::read_to_string(fixture_path).expect("read Codex fixture");
        let registry = RunStreamRegistry::new();
        let handle = registry.register(Id::new());
        let mut publisher =
            CodexConsolePublisher::new(crate::providers::ToolNameStyle::ServerToolFields);

        for line in raw.lines() {
            let value = serde_json::from_str(line).expect("valid Codex fixture event");
            publisher.handle_json(&handle, &value);
        }

        let expected_events: Vec<serde_json::Value> = handle
            .buffered_tail()
            .into_iter()
            .filter_map(|message| match message {
                LiveMessage::Event { event } => Some(event),
                _ => None,
            })
            .collect();
        handle.publish(LiveMessage::Event {
            event: serde_json::json!({
                "type": "unrelated.event",
                "payload": "must not enter the console artifact"
            }),
        });

        let temp = tempfile::tempdir().expect("temp artifact directory");
        let run_id = Id::new();
        persist_artifacts_to_dir(
            temp.path().to_str().expect("UTF-8 temp path"),
            &handle,
            run_id,
            "codex",
            Some("codex_thread_abc123".into()),
        )
        .expect("persist production artifacts");

        let paths = RunArtifactPaths::new(
            temp.path().to_str().expect("UTF-8 temp path"),
            run_id.as_ref(),
        );
        assert_eq!(
            ArtifactService::read_console_events(&paths),
            expected_events
        );
    }

    #[test]
    fn production_persistence_retains_cursor_console_events_in_order() {
        let fixture_path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fixtures/cursor/done.jsonl");
        let raw = std::fs::read_to_string(fixture_path).expect("read Cursor fixture");
        let registry = RunStreamRegistry::new();
        let handle = registry.register(Id::new());
        let mut publisher = CursorConsolePublisher::new(crate::providers::ToolNameStyle::Dash);

        for line in raw.lines() {
            let value = serde_json::from_str(line).expect("valid Cursor fixture event");
            publisher.handle_stream_json(&handle, &value);
        }

        let expected_events: Vec<serde_json::Value> = handle
            .buffered_tail()
            .into_iter()
            .filter_map(|message| match message {
                LiveMessage::Event { event } => Some(event),
                _ => None,
            })
            .collect();
        handle.publish(LiveMessage::Event {
            event: serde_json::json!({
                "type": "unrelated.event",
                "payload": "must not enter the console artifact"
            }),
        });

        let temp = tempfile::tempdir().expect("temp artifact directory");
        let run_id = Id::new();
        persist_artifacts_to_dir(
            temp.path().to_str().expect("UTF-8 temp path"),
            &handle,
            run_id,
            "cursor",
            Some("sess_cursor_abc".into()),
        )
        .expect("persist production artifacts");

        let paths = RunArtifactPaths::new(
            temp.path().to_str().expect("UTF-8 temp path"),
            run_id.as_ref(),
        );
        assert_eq!(
            ArtifactService::read_console_events(&paths),
            expected_events
        );
    }

    #[test]
    fn persist_artifacts_with_empty_stream_creates_meta() {
        let temp = tempfile::tempdir().expect("temp artifact directory");
        let registry = RunStreamRegistry::new();
        let handle = registry.register(Id::new());
        let run_id = Id::new();

        persist_artifacts_to_dir(
            temp.path().to_str().expect("UTF-8 temp path"),
            &handle,
            run_id,
            "cursor",
            None,
        )
        .expect("persist empty-run artifacts");

        let paths = RunArtifactPaths::new(
            temp.path().to_str().expect("UTF-8 temp path"),
            run_id.as_ref(),
        );
        assert!(
            paths.meta_json.is_file(),
            "meta.json must be created even when the run produced no console frames"
        );
    }
}
