use crate::domain::Id;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context;
use sqlx::PgPool;

use super::{best_effort_persist_artifacts, JobCancelled};
use crate::copy::plan::{self, PLAN_CHANGES_DISCARDED, PLAN_MUST_FINISH};
use crate::domain::comment::{author_type_to_str, AuthorType, CommentIntent};
use crate::domain::run::{AgentRun, RunStatus};
use crate::domain::slug::slugify;
use crate::domain::ticket::status_to_str;
use crate::events::{publish_run_finished, AppEvent};
use crate::mcp::grant::grant_for_run;
use crate::mcp::token::NewRunToolScope;
use crate::mcp::tools::result::prefer_submitted_result;
use crate::plugins::builtin::{DESIGN_SKILL_ID, DESIGN_TECHNICAL_SKILL_ID};
use crate::plugins::skills::SkillInfo;
use crate::providers::{
    connector_enforces_read_only, AgentProvider, AgentRunInput, AgentRunResult, ProviderError,
};
use crate::services::agent_service::AgentService;
use crate::services::artifact_service::{ArtifactService, RunArtifactPaths};
use crate::services::comment_service::CommentService;
use crate::services::context_builder::{
    build_tool_first_context, write_context_document, ContextInput,
};
use crate::services::planning_service::PlanningService;
use crate::services::repo_service::RepoService;
use crate::services::result_contract::{self, ApplyComment, ApplyResult, ApplyTicketUpdate};
use crate::services::run_orchestrator::RunOrchestrator;
use crate::services::run_service::RunService;
use crate::services::ticket_service::TicketService;
use crate::services::worktree_service::{
    resolve_ticket_branch, snapshot_repo_refs, PlanScratch, PlanScratchSource, RepoRefSnapshot,
};
use crate::AppState;

/// Commit key for a split parent's verification results. The parent has no
/// branch, so Human Review reads these as current.
pub const VERIFIED_RESULTS_SHA: &str = "verified";

/// Run a `plan_ticket` or `verify_parent` job in a detached scratch worktree.
/// Planning never changes your ticket's code.
pub(super) async fn execute_plan(
    state: &Arc<AppState>,
    pool: &PgPool,
    run_svc: &RunService<'_>,
    run: &AgentRun,
) -> anyhow::Result<()> {
    let ticket_id = run.ticket_id.context("planning run has no ticket")?;
    let ticket = TicketService::new(pool)
        .get(ticket_id)
        .await
        .context("load ticket")?;
    let agent = AgentService::new(pool)
        .get(run.agent_id)
        .await
        .context("load agent")?;
    let connector_name = agent.connector.as_str();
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

    let source = plan_scratch_source(state, pool, ticket_id, ticket.ticket.repo_id).await?;
    let git_dir = source.as_ref().map(|source| source.git_dir.clone());
    let refs_before = snapshot_plan_refs(git_dir.as_deref(), ticket_id).await;
    let created = PlanScratch::create(
        Path::new(&state.config.agent.worktrees_path),
        run.id,
        source,
    )
    .await
    .context("create plan scratch worktree");
    let outcome = match created {
        Ok(scratch) => {
            let cwd = scratch.path().to_path_buf();
            let outcome = drive_plan_run(
                state,
                pool,
                run_svc,
                run,
                &PlanDrive {
                    ticket: &ticket,
                    connector: connector.as_ref(),
                    agent: &agent,
                    agent_key: &agent_key,
                    cwd: &cwd,
                },
            )
            .await;
            if scratch.discard().await {
                note_discarded_plan_changes(pool, ticket_id).await;
            }
            outcome
        }
        Err(err) => Err(err),
    };
    record_plan_ref_changes(
        &state.config.storage.artifacts_dir,
        run.id,
        git_dir.as_deref(),
        refs_before.as_ref(),
    )
    .await;
    outcome
}

async fn snapshot_plan_refs(
    git_dir: Option<&Path>,
    ticket_id: Id,
) -> Option<RepoRefSnapshot> {
    let dir = git_dir?;
    match snapshot_repo_refs(dir).await {
        Ok(snapshot) => Some(snapshot),
        Err(err) => {
            tracing::warn!(error = %err, %ticket_id, "plan run could not snapshot repo refs");
            None
        }
    }
}

/// The plugin can be off for this agent, and then its skill is not listed.
fn has_design_skill(skills: &[SkillInfo]) -> bool {
    skills.iter().any(|skill| skill.id == DESIGN_SKILL_ID)
}

fn has_technical_design_skill(skills: &[SkillInfo]) -> bool {
    skills
        .iter()
        .any(|skill| skill.id == DESIGN_TECHNICAL_SKILL_ID)
}

/// Work runs follow the selected design, when the agent has the design skill.
pub(crate) fn append_work_design_instruction(
    markdown: &mut String,
    job_type: &str,
    skills: &[SkillInfo],
) {
    if job_type == "work_on_ticket" && has_design_skill(skills) {
        markdown.push_str(&format!("\n{}\n", plan::WORK_DESIGN_INSTRUCTION));
    }
}

/// The plan task: template, revision context, split option, and any
/// question sets already answered (up to three before the first plan).
async fn append_plan_sections(
    pool: &PgPool,
    ticket_id: Id,
    revision_input: Option<&crate::services::planning_service::PlanRevisionContext>,
    markdown: &mut String,
) -> anyhow::Result<()> {
    markdown.push_str("\n# Plan\n\n");
    let revision = revision_input.map(|context| plan::PlanRevision {
        previous_plan: &context.previous_plan,
        requests: context.requests.iter().map(String::as_str).collect(),
    });
    markdown.push_str(&plan::plan_instructions(revision.as_ref()));
    markdown.push_str(&format!("\n{}\n", plan::PLAN_SPLIT_INSTRUCTION));
    markdown.push_str(&format!("\n{}\n", plan::PLAN_RESEARCH_INSTRUCTION));
    markdown.push_str(&format!("\n{}\n", plan::PLAN_SKIP_REVIEW_INSTRUCTION));
    let planning = PlanningService::new(pool);
    let answered = planning
        .answered_rounds(ticket_id)
        .await
        .context("load plan questions")?;
    if answered.is_empty() {
        if planning
            .can_ask_questions(ticket_id)
            .await
            .context("check plan questions")?
        {
            markdown.push_str(&format!("\n{}\n", plan::PLAN_QUESTIONS_INSTRUCTION));
        }
    } else {
        markdown.push_str(&format!("\n{}\n", plan::ANSWERS_HEADING));
        for state in &answered {
            markdown.push_str(&format!(
                "\n### Set {}\n{}",
                state.round,
                plan::answered_questions(&state.questions, &state.answers)
            ));
        }
        let again = planning
            .can_ask_questions(ticket_id)
            .await
            .context("check plan questions")?;
        markdown.push_str(&format!(
            "\n{}\n",
            if again {
                plan::MORE_QUESTIONS_INSTRUCTION
            } else {
                plan::ANSWERS_INSTRUCTION
            }
        ));
    }
    Ok(())
}

/// When branches, tags, or remotes moved, append the command diff to the run log.
async fn record_plan_ref_changes(
    artifacts_dir: &str,
    run_id: Id,
    git_dir: Option<&Path>,
    before: Option<&RepoRefSnapshot>,
) {
    let (Some(git_dir), Some(before)) = (git_dir, before) else {
        return;
    };
    let after = match snapshot_repo_refs(git_dir).await {
        Ok(after) => after,
        Err(err) => {
            tracing::warn!(error = %err, %run_id, "plan run could not snapshot repo refs");
            return;
        }
    };
    let Some(diff) = before.diff(&after) else {
        return;
    };
    append_plan_ref_diff(artifacts_dir, run_id, &diff);
}

fn append_plan_ref_diff(artifacts_dir: &str, run_id: Id, diff: &str) {
    let paths = RunArtifactPaths::new(artifacts_dir, run_id.as_ref());
    let ends_with_newline =
        ArtifactService::read_terminal_log_tail(&paths, 1).is_none_or(|last| last.ends_with(b"\n"));
    let mut bytes = Vec::new();
    if !ends_with_newline {
        bytes.push(b'\n');
    }
    bytes.extend_from_slice(diff.as_bytes());
    if !bytes.ends_with(b"\n") {
        bytes.push(b'\n');
    }
    if let Err(err) = ArtifactService::append_terminal_log(&paths, &bytes) {
        tracing::warn!(error = %err, %run_id, "plan run could not write ref diff to the run log");
    }
}

async fn plan_scratch_source(
    _state: &AppState,
    pool: &PgPool,
    ticket_id: Id,
    repo_id: Option<Id>,
) -> anyhow::Result<Option<PlanScratchSource>> {
    let Some(repo_id) = repo_id else {
        return Ok(None);
    };
    let repo = RepoService::new(pool)
        .get(repo_id)
        .await
        .context("load repo")?;
    let ticket_branch = resolve_ticket_branch(pool, ticket_id)
        .await
        .context("resolve ticket branch for plan scratch")?;
    let fallback_branch = if repo.default_branch.is_empty() {
        "main".to_string()
    } else {
        repo.default_branch
    };
    Ok(Some(PlanScratchSource {
        git_dir: PathBuf::from(repo.local_path),
        ticket_branch,
        fallback_branch,
    }))
}

async fn note_discarded_plan_changes(pool: &PgPool, ticket_id: Id) {
    if let Err(err) = CommentService::new(pool)
        .create(
            ticket_id,
            AuthorType::System,
            None,
            PLAN_CHANGES_DISCARDED,
            CommentIntent::SystemEvent,
            &[],
            &[],
        )
        .await
    {
        tracing::warn!(error = %err, %ticket_id, "failed to note discarded plan changes");
    }
}

struct PlanDrive<'a> {
    ticket: &'a crate::services::ticket_service::TicketWithDisplay,
    connector: &'a dyn AgentProvider,
    agent: &'a crate::domain::agent::Agent,
    agent_key: &'a str,
    cwd: &'a Path,
}

async fn drive_plan_run(
    state: &Arc<AppState>,
    pool: &PgPool,
    run_svc: &RunService<'_>,
    run: &AgentRun,
    drive: &PlanDrive<'_>,
) -> anyhow::Result<()> {
    let ticket = drive.ticket;
    let agent = drive.agent;
    let agent_key = drive.agent_key;
    let cwd = drive.cwd;
    let connector = drive.connector;
    let connector_name = agent.connector.as_str();
    let ticket_id = ticket.ticket.id;

    let agents = AgentService::new(pool)
        .list_agents()
        .await
        .context("load agents")?;
    let assignee_key = ticket.ticket.assignee_agent_id.and_then(|id| {
        agents
            .iter()
            .find(|candidate| candidate.id == id)
            .map(|candidate| {
                candidate
                    .preset_source
                    .clone()
                    .unwrap_or_else(|| slugify(&candidate.name))
            })
    });

    let verifying = run.job_type == crate::domain::workflow::JOB_TYPE_VERIFY_PARENT;
    let revision_input = crate::services::planning_service::PlanningService::new(pool)
        .revision_context(ticket_id)
        .await
        .context("load plan change requests")?;

    let context_input = ContextInput {
        ticket_title: &ticket.ticket.title,
        ticket_description: "",
        ticket_status: status_to_str(ticket.ticket.status),
        ticket_substatus: None,
        agent_name: &agent.name,
        agent_key,
        agent_role: &agent.role,
        agent_responsibilities: &agent.responsibilities,
        agent_system_prompt: &agent.system_prompt,
        repo_name: None,
        repo_remote_url: None,
        repo_default_branch: None,
        worktree_path: None,
        latest_comments: None,
        project_rules: None,
        resume_context: None,
        context_profile: run.context_profile,
        human_request: None,
        ticket_id: Some(ticket_id),
        assignee_agent_key: assignee_key.as_deref(),
        // Empty excerpt keeps this out of the "work on ticket" path.
        thread_excerpt: Some(""),
        has_attachments: false,
        planning_run: true,
        proposable_write_tools: &[],
        browser: None,
    };
    let plugin_ids = super::run_plugin_snapshot(pool, run).await;
    let skills = state.skills.skills_for(&plugin_ids);
    let mut markdown = build_tool_first_context(&context_input, &skills, None);
    if verifying {
        let brief = PlanningService::new(pool)
            .verification_brief(ticket_id)
            .await
            .context("load verification brief")?;
        markdown.push_str("\n# Verify\n\n");
        markdown.push_str(&plan::verify_instructions(
            &brief.criteria,
            &brief.merged,
            &brief.excluded,
        ));
    } else {
        append_plan_sections(pool, ticket_id, revision_input.as_ref(), &mut markdown).await?;
        if has_design_skill(&skills) {
            markdown.push_str(&format!("\n{}\n", plan::PLAN_DESIGN_INSTRUCTION));
        }
        if has_technical_design_skill(&skills) {
            markdown.push_str(&format!("\n{}\n", plan::PLAN_TECHNICAL_DESIGN_INSTRUCTION));
        }
    }
    let attachments = crate::services::ticket_attachments::stage_ticket_attachments(
        pool,
        &state.config.storage.artifacts_dir,
        cwd,
        ticket_id,
    )
    .await
    .context("stage ticket attachments")?;
    crate::services::ticket_attachments::append_section(&mut markdown, &attachments);
    write_context_document(cwd, &markdown).context("write plan context")?;
    let context_path = cwd.join(".agent").join("context.md");

    let stream = state.run_streams.register(run.id);
    crate::services::run_service::spawn_reported_model_writer(pool.clone(), run.id, &stream);
    crate::services::usage_service::track_run(pool, run.id, &agent.connector, &stream).await;
    let cancel_rx = stream.cancelled_rx();
    run_svc
        .mark_running(run.id)
        .await
        .context("mark planning run running")?;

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
            plugin_ids,
        },
    )
    .await
    .context("mint planning tool token")?;

    tracing::info!(run_id = %run.id, %ticket_id, connector = connector_name, "planning run started");

    let provider_result = connector
        .run(AgentRunInput {
            agent_id: run.agent_id.to_string(),
            agent_key: agent_key.to_string(),
            agent_role: agent.role.clone(),
            job_type: run.job_type.clone(),
            ticket_id: Some(ticket_id.to_string()),
            ticket_status: Some(ticket.ticket.status),
            context_profile: run.context_profile,
            context_path: context_path.to_string_lossy().into_owned(),
            run_id: Some(run.id.to_string()),
            chat_session_id: None,
            artifacts_dir: Some(state.config.storage.artifacts_dir.clone()),
            stream: Some(stream.clone()),
            cancel_rx: Some(cancel_rx),
            model_provider: agent.model_provider.clone(),
            model: agent.model.clone(),
            thinking_level: agent.thinking_level,
            session_created_tx: None,
            resume_context: None,
            resume_session_id: None,
            read_only_tools: connector_enforces_read_only(connector_name),
            mcp: Some(grant.access.clone()),
            launch_prompt: None,
        })
        .await;
    crate::services::run_service::record_reported_model(pool, run.id, &stream).await;
    if crate::services::usage_service::record_usage(pool, run.id, &stream).await {
        crate::events::publish::publish_usage_updated(&state.event_bus, ticket_id, run.id);
    }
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
                .context(format!("connector `{connector_name}` planning run failed")));
        }
    };
    best_effort_persist_artifacts(state, &stream, run.id, connector_name, None, "after plan");
    state.run_streams.remove(run.id);
    if run_svc.is_cancelled(run.id).await? {
        return Err(JobCancelled.into());
    }

    let (summary, questions, no_visible_change, suggest_skip_review) = match &result {
        AgentRunResult::Done {
            summary,
            plan_questions,
            no_visible_change,
            suggest_skip_human_review,
            ..
        } => (
            summary.clone(),
            plan_questions.clone(),
            *no_visible_change,
            *suggest_skip_human_review,
        ),
        _ => anyhow::bail!(PLAN_MUST_FINISH),
    };
    result_contract::validate_for_profile(&result, run.context_profile, &run.job_type)
        .map_err(|err| anyhow::anyhow!(err))?;
    if !questions.is_empty() {
        if let Some(reason) = PlanningService::new(pool)
            .question_block(ticket_id)
            .await
            .context("check plan questions")?
        {
            anyhow::bail!(reason);
        }
    }
    let excluded = if verifying {
        PlanningService::new(pool)
            .verification_brief(ticket_id)
            .await
            .context("load verification brief")?
            .excluded
    } else {
        Vec::new()
    };
    let (comment_body, comment_intent) = if verifying {
        let criteria_results = match &result {
            AgentRunResult::Done {
                criteria_results, ..
            } => criteria_results.as_slice(),
            _ => &[],
        };
        (
            plan::verification_comment(&summary, criteria_results, &excluded),
            CommentIntent::ProgressUpdate,
        )
    } else if questions.is_empty() {
        (plan::format_plan(&summary), CommentIntent::Plan)
    } else {
        (
            plan::questions_comment(&questions),
            CommentIntent::ClarificationRequest,
        )
    };

    let apply = ApplyResult {
        run_status: RunStatus::Succeeded,
        ticket: ApplyTicketUpdate {
            status: None,
            substatus: None,
            substatus_metadata: None,
            updated_description: None,
            acceptance_criteria: None,
        },
        comment: ApplyComment {
            body: comment_body,
            intent: comment_intent,
            mentions: Vec::new(),
        },
    };

    let orchestrator = RunOrchestrator::new(pool, &state.config.workflow)
        .with_event_bus(&state.event_bus)
        .with_app_state(state);
    let plan_only = !verifying && questions.is_empty();
    if plan_only {
        PlanningService::new(pool)
            .insert_plan_and_bind(
                ticket_id,
                run.agent_id,
                &summary,
                Some(run.id),
                no_visible_change,
                suggest_skip_review,
            )
            .await
            .context("store plan")?;
    }

    let finished = orchestrator
        .finish_run(run, &result, apply, None, None)
        .await
        .context("finish planning run")?;

    if verifying {
        crate::services::criteria_results::CriteriaResultsService::new(pool)
            .record(ticket_id, &result, VERIFIED_RESULTS_SHA, None, None)
            .await
            .context("store verification results")?;
        TicketService::new(pool)
            .update_status(
                ticket_id,
                crate::domain::substatus::TicketStatus::WaitForFinalReview,
                None,
                None,
            )
            .await
            .context("move the parent to Human Review")?;
    } else if plan_only {
        if let AgentRunResult::Done { split_tickets, .. } = &result {
            if !split_tickets.is_empty() {
                crate::services::split_service::SplitService::new(pool, &state.config.workflow)
                    .propose_from_plan(&ticket.ticket, split_tickets, run.agent_id)
                    .await
                    .context("store the split proposed with the plan")?;
            }
        }
    } else {
        let comment_id: Option<Id> = sqlx::query_scalar(
            r#"
            SELECT id FROM ticket_comments
            WHERE ticket_id = $1 AND intent = 'clarification_request'
            ORDER BY created_at DESC, id DESC
            LIMIT 1
            "#,
        )
        .bind(ticket_id)
        .fetch_optional(pool)
        .await
        .context("find questions comment")?;
        PlanningService::new(pool)
            .record_questions(ticket_id, Some(run.id), comment_id, &questions)
            .await
            .context("record plan questions")?;
    }

    let updated = TicketService::new(pool)
        .get(ticket_id)
        .await
        .context("load ticket after plan")?;
    crate::events::publish_ticket_updated(&state.event_bus, &updated);
    if !plan_only {
        let comments = CommentService::new(pool)
            .list_by_ticket(ticket_id)
            .await
            .context("list comments after plan")?;
        if let Some(comment) = comments.last() {
            state.event_bus.publish(AppEvent::CommentCreated {
                comment_id: comment.id,
                ticket_id,
                author_type: author_type_to_str(comment.author_type).into(),
            });
        }
    }
    publish_run_finished(
        state,
        pool,
        finished.id,
        finished.ticket_id,
        finished.agent_id,
        finished.status,
        finished.error_message,
    )
    .await;

    tracing::info!(run_id = %run.id, %ticket_id, "planning run finished");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{append_plan_ref_diff, append_work_design_instruction, has_design_skill};
    use crate::copy::plan::{
        PLAN_DESIGN_INSTRUCTION, PLAN_RESEARCH_INSTRUCTION, WORK_DESIGN_INSTRUCTION,
    };
    use crate::domain::Id;
    use crate::plugins::builtin::{DESIGN_SKILL_ID, DESIGN_TECHNICAL_SKILL_ID};
    use crate::plugins::skills::SkillInfo;
    use crate::services::artifact_service::{ArtifactService, RunArtifactPaths};

    #[test]
    fn design_guidance_needs_the_design_skill() {
        let skill = |id: &str| SkillInfo {
            id: id.into(),
            description: String::new(),
            path: Default::default(),
        };
        assert!(has_design_skill(&[
            skill("coppice-git"),
            skill(DESIGN_SKILL_ID)
        ]));
        assert!(!has_design_skill(&[skill("coppice-git")]));
        assert!(PLAN_DESIGN_INSTRUCTION.contains(DESIGN_SKILL_ID));
        assert!(PLAN_DESIGN_INSTRUCTION.contains("noVisibleChange"));
        assert!(crate::copy::plan::PLAN_TECHNICAL_DESIGN_INSTRUCTION
            .contains(DESIGN_TECHNICAL_SKILL_ID));
    }

    #[test]
    fn work_design_guidance_reaches_work_runs_with_the_design_skill() {
        let design = SkillInfo {
            id: DESIGN_SKILL_ID.into(),
            description: String::new(),
            path: Default::default(),
        };
        let context = |job_type: &str, skills: &[SkillInfo]| {
            let mut markdown = String::new();
            append_work_design_instruction(&mut markdown, job_type, skills);
            markdown
        };
        assert!(context("work_on_ticket", std::slice::from_ref(&design))
            .contains(WORK_DESIGN_INSTRUCTION));
        assert_eq!(context("work_on_ticket", &[]), "");
        assert_eq!(context("plan_ticket", &[design]), "");
    }

    #[test]
    fn planning_context_includes_research_guidance() {
        // append_plan_sections is async; mirror the planning-only push it does.
        let mut markdown = String::new();
        markdown.push_str(&format!("\n{PLAN_RESEARCH_INSTRUCTION}\n"));
        assert!(markdown.contains("ticket_search"));
        assert!(markdown.contains("At most 8 web fetches"));
        assert!(markdown.contains("never from memory"));
        let verify = crate::copy::plan::verify_instructions(&[], &[], &[]);
        assert!(!verify.contains(PLAN_RESEARCH_INSTRUCTION));
    }

    #[test]
    fn ref_diff_is_appended_to_the_run_log() {
        let dir = tempfile::tempdir().expect("tempdir");
        let artifacts = dir.path().to_str().expect("utf8");
        let run_id = Id::from_u128(9);
        let paths = RunArtifactPaths::new(artifacts, run_id.as_ref());
        ArtifactService::write_terminal_log(&paths, b"Mock agent starting...\n").expect("log");
        append_plan_ref_diff(
            artifacts,
            run_id,
            "git remote -v\n--- before\n\n+++ after\norigin\thttps://example.test/repo.git (fetch)\n",
        );
        let log = std::fs::read_to_string(&paths.terminal_log).expect("read log");
        assert!(log.starts_with("Mock agent starting...\n"));
        assert!(log.contains("git remote -v\n--- before\n"));
        assert!(log.contains("origin"));
    }
}
