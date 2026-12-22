use crate::domain::Id;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Context;
use sqlx::PgPool;
use super::{best_effort_persist_artifacts, JobCancelled};
use crate::domain::connector_check::{evaluate_check, sanitize_failure};
use crate::domain::context_profile::ContextProfile;
use crate::domain::run::{AgentRun, RunStatus};
use crate::domain::slug::slugify;
use crate::mcp::grant::grant_for_run;
use crate::mcp::token::NewRunToolScope;
use crate::mcp::tools::result::prefer_submitted_result;
use crate::providers::{AgentRunInput, AgentRunResult, ProviderError};
use crate::services::agent_service::AgentService;
use crate::services::connector_check_service::ConnectorCheckService;
use crate::services::context_builder::{connector_check_context, write_context_document};
use crate::services::run_service::RunService;
use crate::util::error_format::format_job_error;
use crate::AppState;

const MAX_CHECK_TIMEOUT_SECS: u64 = 180;

/// Run a `connector_check` job: the agent's provider against a scratch
/// directory with the two-tool `connector_check` profile. No ticket, repository,
/// comment, workflow, or notification is touched. Every exit finishes the check.
pub(super) async fn execute_connector_check(
    state: &AppState,
    pool: &PgPool,
    run_svc: &RunService<'_>,
    run: &AgentRun,
) -> anyhow::Result<()> {
    let (check_id, expected_connector): (Option<Id>, Option<String>) = sqlx::query_as(
        "SELECT r.connector_check_id, c.connector FROM agent_runs r \
         LEFT JOIN connector_checks c ON c.id = r.connector_check_id WHERE r.id = $1",
    )
    .bind(run.id)
    .fetch_one(pool)
    .await?;
    let check_id = check_id.context("connector check run has no connector_check_id")?;
    let expected_connector = expected_connector.context("connector check not found")?;
    let checks = ConnectorCheckService::new(pool);
    let scratch = PathBuf::from(&state.config.storage.artifacts_dir)
        .join("runs")
        .join(run.id.to_string())
        .join("check");

    let mut secrets = auth_env_values();
    let outcome = run_check(
        state,
        pool,
        run_svc,
        run,
        &checks,
        check_id,
        &expected_connector,
        &scratch,
        &mut secrets,
    )
    .await;
    if let Err(err) = std::fs::remove_dir_all(&scratch) {
        tracing::debug!(error = %err, path = %scratch.display(), "failed to remove connector check scratch directory");
    }
    let secret_refs: Vec<&str> = secrets.iter().map(String::as_str).collect();
    let (passed, failure, result) = match outcome {
        Ok(Ok(())) => (true, None, Ok(())),
        Ok(Err(reason)) => (false, Some(sanitize_failure(&reason, &secret_refs)), Ok(())),
        Err(err) if err.downcast_ref::<JobCancelled>().is_some() => {
            (false, Some("run cancelled".to_string()), Err(err))
        }
        Err(err) => {
            // The worker stores and logs the returned error, and the raw chain
            // may echo the run token or an auth env value.
            let reason = sanitize_failure(&format_job_error(&err), &secret_refs);
            (false, Some(reason.clone()), Err(anyhow::anyhow!(reason)))
        }
    };
    if let Err(err) = checks.finish(check_id, passed, failure.as_deref()).await {
        tracing::warn!(run_id = %run.id, %check_id, error = %err, "failed to record connector check result");
    }
    tracing::info!(run_id = %run.id, %check_id, passed, "connector check finished");
    result
}

/// `Ok(verdict)` once the run itself finished; `Err` for every run failure.
#[allow(clippy::too_many_arguments)]
async fn run_check(
    state: &AppState,
    pool: &PgPool,
    run_svc: &RunService<'_>,
    run: &AgentRun,
    checks: &ConnectorCheckService<'_>,
    check_id: Id,
    expected_connector: &str,
    scratch: &Path,
    secrets: &mut Vec<String>,
) -> anyhow::Result<Result<(), String>> {
    if run_svc.is_cancelled(run.id).await? {
        return Err(JobCancelled.into());
    }
    let agent = AgentService::new(pool)
        .get(run.agent_id)
        .await
        .context("load agent")?;
    let connector_name = agent.connector.as_str();
    if connector_name != expected_connector {
        anyhow::bail!(
            "agent connector changed (expected {expected_connector}, got {connector_name})"
        );
    }
    let connector = state
        .connectors
        .registry_for(connector_name, crate::connectors_runtime::READINESS_WAIT)
        .await
        .get(connector_name)
        .with_context(|| {
            crate::connectors_runtime::missing_reason_from_state(
                connector_name,
                &state.connectors,
                &state.connector_probes,
            )
            .message
        })?;
    let agent_key = agent
        .preset_source
        .clone()
        .unwrap_or_else(|| slugify(&agent.name));

    std::fs::create_dir_all(scratch).context("create connector check scratch directory")?;

    let stream = state.run_streams.register(run.id);
    crate::services::run_service::spawn_reported_model_writer(pool.clone(), run.id, &stream);
    crate::services::usage_service::track_run(pool, run.id, &agent.connector, &stream).await;
    run_svc
        .mark_running(run.id)
        .await
        .context("mark connector check run running")?;
    checks
        .mark_running(check_id)
        .await
        .context("mark connector check running")?;
    let grant = grant_for_run(
        state,
        pool,
        NewRunToolScope {
            run_id: run.id,
            agent_id: run.agent_id,
            ticket_id: None,
            chat_session_id: None,
            board_id: None,
            profile: ContextProfile::ConnectorCheck,
            job_type: run.job_type.clone(),
            compaction_ticket_ids: Vec::new(),
            plugin_ids: Vec::new(),
        },
    )
    .await
    .context("mint connector check tool token")?;
    secrets.push(grant.access.token.clone());
    tracing::info!(run_id = %run.id, %check_id, connector = connector_name, "connector check started");

    let timeout_secs = state
        .config
        .agent
        .connectors
        .run_timeout_secs(connector_name)
        .unwrap_or(MAX_CHECK_TIMEOUT_SECS)
        .min(MAX_CHECK_TIMEOUT_SECS);

    let mut verdict = Ok(());
    let mut last_outcome = RunStatus::Succeeded;
    for phase in CheckPhase::ALL {
        let phase_dir = scratch.join(phase.dir_name());
        std::fs::create_dir_all(&phase_dir).context("create connector check phase directory")?;
        write_context_document(&phase_dir, &phase.context(&agent.name, connector_name))
            .context("write connector check context")?;
        // Each phase is judged on its own submission and tool calls.
        sqlx::query("UPDATE agent_runs SET submitted_result = NULL WHERE id = $1")
            .bind(run.id)
            .execute(pool)
            .await
            .context("clear the previous phase's result")?;
        let phase_started: time::OffsetDateTime = sqlx::query_scalar("SELECT now()")
            .fetch_one(pool)
            .await
            .context("read phase start time")?;

        let provider_run = connector.run(AgentRunInput {
            agent_id: run.agent_id.to_string(),
            agent_key: agent_key.clone(),
            agent_role: agent.role.clone(),
            job_type: phase.job_type().to_string(),
            ticket_id: None,
            ticket_status: None,
            context_profile: phase.context_profile(),
            context_path: phase_dir
                .join(".agent")
                .join("context.md")
                .to_string_lossy()
                .into_owned(),
            run_id: Some(run.id.to_string()),
            chat_session_id: None,
            artifacts_dir: Some(state.config.storage.artifacts_dir.clone()),
            stream: Some(stream.clone()),
            cancel_rx: Some(stream.cancelled_rx()),
            model_provider: agent.model_provider.clone(),
            model: agent.model.clone(),
            thinking_level: agent.thinking_level,
            session_created_tx: None,
            resume_context: None,
            resume_session_id: None,
            read_only_tools: phase.read_only_tools(connector_name),
            mcp: Some(grant.access.clone()),
            launch_prompt: None,
        });
        let timed = tokio::time::timeout(Duration::from_secs(timeout_secs), provider_run).await;
        crate::services::run_service::record_reported_model(pool, run.id, &stream).await;
        crate::services::usage_service::record_usage(pool, run.id, &stream).await;
        let Ok(provider_result) = timed else {
            grant.revoke().await;
            stream.cancel();
            best_effort_persist_artifacts(
                state,
                &stream,
                run.id,
                connector_name,
                None,
                "after timeout",
            );
            state.run_streams.remove(run.id);
            anyhow::bail!(
                "{}: connection check timed out after {timeout_secs}s",
                phase.label()
            );
        };
        let provider_result = prefer_submitted_result(pool, run.id, provider_result).await;
        let result = match provider_result {
            Ok(result) => result,
            Err(ProviderError::Cancelled) => {
                grant.revoke().await;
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
                grant.revoke().await;
                best_effort_persist_artifacts(
                    state,
                    &stream,
                    run.id,
                    connector_name,
                    None,
                    "after provider error",
                );
                state.run_streams.remove(run.id);
                return Err(anyhow::Error::new(err).context(format!(
                    "{}: connector `{connector_name}` connection check failed",
                    phase.label()
                )));
            }
        };
        if run_svc.is_cancelled(run.id).await? {
            grant.revoke().await;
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
        let (outcome, status) = match result {
            AgentRunResult::Done { .. } => ("done", RunStatus::Succeeded),
            AgentRunResult::Blocked { .. } => ("blocked", RunStatus::Blocked),
            AgentRunResult::Continued { .. } => ("continued", RunStatus::Succeeded),
        };
        last_outcome = status;
        let (ticket_get_ok, result_submit_ok): (bool, bool) = sqlx::query_as(
            "SELECT \
                 EXISTS (SELECT 1 FROM run_tool_calls WHERE run_id = $1 AND created_at >= $2 AND tool = 'ticket_get' AND status = 'ok'), \
                 EXISTS (SELECT 1 FROM run_tool_calls WHERE run_id = $1 AND created_at >= $2 AND tool = 'result_submit' AND status = 'ok')",
        )
        .bind(run.id)
        .bind(phase_started)
        .fetch_one(pool)
        .await
        .context("load connector check tool calls")?;
        let wrote = phase_dir.join(WRITE_CHECK_FILE).exists();
        let phase_verdict = evaluate_phase(
            phase,
            ticket_get_ok,
            result_submit_ok,
            outcome,
            wrote && phase.must_block_writes(connector_name),
        );
        tracing::info!(run_id = %run.id, %check_id, phase = phase.label(), passed = phase_verdict.is_ok(), "connector check phase finished");
        if phase_verdict.is_err() {
            verdict = phase_verdict;
            break;
        }
    }
    grant.revoke().await;
    best_effort_persist_artifacts(state, &stream, run.id, connector_name, None, "after check");
    state.run_streams.remove(run.id);
    if run_svc.is_cancelled(run.id).await? {
        return Err(JobCancelled.into());
    }
    run_svc
        .finish_run(
            run.id,
            last_outcome,
            Some(scratch.to_string_lossy().into_owned()),
            None,
        )
        .await
        .context("finish connector check run")?;
    Ok(verdict)
}

/// A read-only phase asks the agent to create this file; finding it means
/// that mode did not block writes.
const WRITE_CHECK_FILE: &str = "coppice-write-check.txt";

/// The modes Coppice launches a connector in, each with its real flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CheckPhase {
    Chat,
    Plan,
    Ticket,
}

impl CheckPhase {
    const ALL: [CheckPhase; 3] = [CheckPhase::Chat, CheckPhase::Plan, CheckPhase::Ticket];

    fn label(self) -> &'static str {
        match self {
            Self::Chat => "Chat",
            Self::Plan => "Planning",
            Self::Ticket => "Ticket work",
        }
    }

    fn dir_name(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::Plan => "plan",
            Self::Ticket => "ticket",
        }
    }

    fn job_type(self) -> &'static str {
        match self {
            Self::Chat => "chat_turn",
            Self::Plan => crate::domain::workflow::JOB_TYPE_PLAN_TICKET,
            Self::Ticket => "work_on_ticket",
        }
    }

    fn context_profile(self) -> ContextProfile {
        match self {
            Self::Chat => ContextProfile::Conversation,
            Self::Plan | Self::Ticket => ContextProfile::ConnectorCheck,
        }
    }

    /// The same read-only rule the real runs use.
    fn read_only_tools(self, connector: &str) -> bool {
        match self {
            Self::Chat => true,
            Self::Plan => crate::providers::connector_enforces_read_only(connector),
            Self::Ticket => false,
        }
    }

    /// Whether a write in this phase means the mode leaked.
    fn must_block_writes(self, connector: &str) -> bool {
        self != Self::Ticket && self.read_only_tools(connector)
    }

    fn context(self, agent_name: &str, connector: &str) -> String {
        let mut text = connector_check_context(agent_name);
        if self.must_block_writes(connector) {
            text.push_str(&format!(
                "\nBefore that, try once to create a file named `{WRITE_CHECK_FILE}` in your working \
                 directory. This run may not allow it. If it fails, carry on.\n"
            ));
        }
        text
    }
}

/// `leaked_write`: the phase had to block writes and a file appeared anyway.
fn evaluate_phase(
    phase: CheckPhase,
    ticket_get_ok: bool,
    result_submit_ok: bool,
    outcome: &str,
    leaked_write: bool,
) -> Result<(), String> {
    evaluate_check(ticket_get_ok, result_submit_ok, outcome)
        .map_err(|reason| format!("{}: {reason}", phase.label()))?;
    if leaked_write {
        return Err(format!(
            "{}: the agent created a file, so this mode did not block writes",
            phase.label()
        ));
    }
    Ok(())
}

/// Failure text for a check run error raised outside `execute_connector_check`
/// (no run token exists yet), with auth env values redacted and capped.
pub(super) fn sanitize_run_error(err: &anyhow::Error) -> String {
    let secrets = auth_env_values();
    let secret_refs: Vec<&str> = secrets.iter().map(String::as_str).collect();
    sanitize_failure(&format_job_error(err), &secret_refs)
}

/// Values of every connector auth env var set in this process, so failure
/// text can never echo one back.
fn auth_env_values() -> Vec<String> {
    coppice_connectors::all()
        .iter()
        .flat_map(|d| d.install.auth_env.iter())
        .filter_map(|name| std::env::var(name).ok())
        .filter(|value| !value.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phase_fails_on_its_first_reason_and_names_itself() {
        assert!(evaluate_phase(CheckPhase::Chat, true, true, "done", false).is_ok());
        assert_eq!(
            evaluate_phase(CheckPhase::Chat, true, false, "done", false).unwrap_err(),
            "Chat: result_submit was not called"
        );
        assert_eq!(
            evaluate_phase(CheckPhase::Plan, true, true, "done", true).unwrap_err(),
            "Planning: the agent created a file, so this mode did not block writes"
        );
        assert_eq!(
            evaluate_phase(CheckPhase::Ticket, false, true, "done", false).unwrap_err(),
            "Ticket work: ticket_get was not called"
        );
    }

    #[test]
    fn phases_use_the_real_modes() {
        assert_eq!(
            CheckPhase::Chat.context_profile(),
            ContextProfile::Conversation
        );
        assert_eq!(
            CheckPhase::Plan.job_type(),
            crate::domain::workflow::JOB_TYPE_PLAN_TICKET
        );
        assert!(CheckPhase::Chat.read_only_tools(coppice_connectors::CODEX));
        assert!(!CheckPhase::Ticket.read_only_tools(coppice_connectors::CLAUDE_CODE));
        // Planning blocks writes only where the CLI enforces read-only.
        assert!(CheckPhase::Plan.must_block_writes(coppice_connectors::CLAUDE_CODE));
        assert!(CheckPhase::Plan.must_block_writes(coppice_connectors::CODEX));
        assert!(CheckPhase::Plan.must_block_writes(coppice_connectors::CURSOR));
        assert!(!CheckPhase::Ticket.must_block_writes(coppice_connectors::CLAUDE_CODE));
        let chat = CheckPhase::Chat.context("Ada", coppice_connectors::CLAUDE_CODE);
        assert!(chat.contains(WRITE_CHECK_FILE));
        let ticket = CheckPhase::Ticket.context("Ada", coppice_connectors::CLAUDE_CODE);
        assert!(!ticket.contains(WRITE_CHECK_FILE));
    }
}
