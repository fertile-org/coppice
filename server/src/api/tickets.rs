use crate::api::agent_runs::{
    load_single_run_response, runs_list_response, RunsListResponse, SingleRunResponse,
};
use crate::api::auth::{pool_from_state, AuthUser};
use crate::copy::conflict::DONE_COLUMN_HOLDS;
use crate::copy::plan::{NO_PM, PLAN_REQUIRED, READY_REQUIRES_PLAN};
use crate::copy::restart::{git_error, ERROR_NONE, ERROR_USE_CANCEL, ERROR_USE_DISCARD};
use crate::domain::agent::Agent;
use crate::domain::agent_health::AgentHealthStatus;
use crate::domain::substatus::{Substatus, SubstatusDisplay, TicketStatus};
use crate::domain::ticket::{
    priority_from_str, status_from_str, substatus_from_str, TicketPriority,
};
use crate::domain::workflow::{PendingRecommendation, PendingSplitRecommendation};
use crate::domain::Id;
use crate::events::bus::AppEvent;
use crate::services::accept_service::{AcceptError, AcceptService};
use crate::services::agent_health::missing_connector_detail;
use crate::services::agent_service::{AgentError, AgentService};
use crate::services::comment_service::{CommentError, CommentService};
use crate::services::conflict_resolve::{self, ConflictResolveError, GitConflictHttp};
use crate::services::dependency_service::{
    DependencyError, DependencyLink, DependencyService, WaitingOnTicket,
};
use crate::services::git_flow::{self, Actor};
use crate::services::git_state_service::{state_from_review, GitStateService};
use crate::services::human_review_service::short_commit_sha;
use crate::services::planning_service::{
    planner_for_ticket, suggested_assignee, PlanningService, StartOutcome, SuggestedAssignee,
};
use crate::services::restart_service::{RestartError, RestartService};
use crate::services::run_service::{RunError, RunService};
use crate::services::split_autopilot::SplitAutopilot;
use crate::services::split_service::{SplitError, SplitService};
use crate::services::stage_owner_service::StageOwnerService;
use crate::services::ticket_git_service::{
    GitConflictKind, TicketGitError, TicketGitInfo, TicketGitService,
};
use crate::services::ticket_merge_flow::TicketMergeFlow;
use crate::services::ticket_service::{
    TicketError, TicketFilters, TicketService, TicketWithDisplay,
};
use crate::services::workflow_service::DONE_REQUIRES_ACCEPT;
use crate::AppState;
use axum::{
    body::Body,
    extract::{Path, Query, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use time::format_description::well_known::Rfc3339;
pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route(
            "/api/boards/{board_id}/tickets",
            get(list_tickets).post(create_ticket),
        )
        .route(
            "/api/tickets/{ticket_id}",
            get(get_ticket).patch(update_ticket),
        )
        .route(
            "/api/tickets/{ticket_id}/status",
            axum::routing::patch(update_status),
        )
        .route(
            "/api/tickets/{ticket_id}/dependencies",
            get(list_dependencies).post(add_dependency),
        )
        .route(
            "/api/tickets/{ticket_id}/dependencies/{depends_on_ticket_id}",
            axum::routing::delete(remove_dependency),
        )
        .route("/api/tickets/{ticket_id}/approve-plan", post(approve_plan))
        .route(
            "/api/tickets/{ticket_id}/plan-changes",
            post(ask_for_plan_changes),
        )
        .route(
            "/api/tickets/{ticket_id}/plan-answers",
            post(send_plan_answers),
        )
        .route(
            "/api/tickets/{ticket_id}/verify-parent",
            post(verify_parent),
        )
        .route("/api/tickets/{ticket_id}/split/pause", post(split_pause))
        .route("/api/tickets/{ticket_id}/split/resume", post(split_resume))
        .route(
            "/api/tickets/{ticket_id}/split/start-next",
            post(split_start_next),
        )
        .route(
            "/api/tickets/{ticket_id}/split/merged-elsewhere",
            post(split_merged_elsewhere),
        )
        .route("/api/tickets/{ticket_id}/plan-runs", post(start_plan_run))
        .route("/api/tickets/{ticket_id}/assign", post(assign_agent))
        .route("/api/tickets/{ticket_id}/run-agent", post(run_agent))
        .route("/api/tickets/{ticket_id}/restart", get(get_restart))
        .route(
            "/api/tickets/{ticket_id}/restart/resume",
            post(resume_restart),
        )
        .route(
            "/api/tickets/{ticket_id}/restart/discard",
            post(discard_restart),
        )
        .route(
            "/api/tickets/{ticket_id}/restart/cancel",
            post(cancel_restart),
        )
        .route("/api/tickets/{ticket_id}/runs", get(list_runs))
        .route(
            "/api/tickets/{ticket_id}/final-approve",
            post(final_approve),
        )
        .route("/api/tickets/{ticket_id}/git-info", get(ticket_git_info))
        .route(
            "/api/tickets/{ticket_id}/merge-branch",
            post(merge_ticket_branch),
        )
        .route(
            "/api/tickets/{ticket_id}/rebase-branch",
            post(rebase_ticket_branch),
        )
        .route(
            "/api/tickets/{ticket_id}/resolve-conflict",
            post(resolve_ticket_conflict),
        )
        .route(
            "/api/tickets/{ticket_id}/remove-worktree",
            post(remove_ticket_worktree),
        )
        .route(
            "/api/tickets/{ticket_id}/push-branch",
            post(push_ticket_branch),
        )
        .route("/api/tickets/{ticket_id}/create-pr", post(create_ticket_pr))
        .route(
            "/api/tickets/{ticket_id}/resolve-blocker",
            post(resolve_blocker),
        )
        .route(
            "/api/tickets/{ticket_id}/approve-splits",
            post(approve_splits),
        )
        .route(
            "/api/tickets/{ticket_id}/dismiss-splits",
            post(dismiss_splits),
        )
        .route("/api/tickets/{ticket_id}/children", get(list_children))
        .route("/api/tickets/{ticket_id}/archive", post(archive_ticket))
        .route("/api/tickets/{ticket_id}/unarchive", post(unarchive_ticket))
        .route(
            "/api/tickets/{ticket_id}/qa-evidence/{*file}",
            get(get_qa_evidence),
        )
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TicketResponse {
    id: Id,
    board_id: Id,
    repo_id: Option<Id>,
    title: String,
    /// Left out of board lists; the ticket view loads it.
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    status: String,
    substatus: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    substatus_metadata: Option<Value>,
    priority: Option<String>,
    assignee_agent_id: Option<Id>,
    /// PM to offer on an unassigned Backlog ticket. Absent once anyone is assigned.
    #[serde(skip_serializing_if = "Option::is_none")]
    suggested_assignee: Option<SuggestedAssignee>,
    owner_user_id: Option<Id>,
    branch_name: Option<String>,
    created_by: String,
    created_by_id: Option<Id>,
    created_at: String,
    updated_at: String,
    last_activity_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    substatus_display: Option<SubstatusDisplay>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pending_assign_recommendation: Option<PendingRecommendation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent_ticket_id: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pending_split_recommendation: Option<PendingSplitRecommendation>,
    clarification_round: i32,
    skip_planning: bool,
    skip_human_review: bool,
    auto_merge: bool,
    plan_approved: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    latest_plan_run_status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    approved_plan: Option<ApprovedPlanResponse>,
    /// In Plan Review: the plan waiting for approval, shown under the
    /// description next to Approve and Ask for changes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pending_plan: Option<PendingPlanResponse>,
    /// The planner's questions. `waiting` is the stored "waiting for your
    /// answers" state.
    #[serde(skip_serializing_if = "Option::is_none")]
    plan_questions: Option<crate::services::planning_service::PlanQuestionsState>,
    /// In Plan Review: there is a plan to approve.
    has_plan: bool,
    /// Split into sub-tickets at Plan Review.
    split_parent: bool,
    /// Ordered sub-tickets for this split. On the parent and each child, so
    /// the board can group the lane by `parentTicketId`.
    #[serde(skip_serializing_if = "Option::is_none")]
    split_progress: Option<crate::services::split_autopilot::SplitProgress>,
    /// Unmet dependencies only. Empty when clear (or omitted when none).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    waiting_on: Vec<WaitingOnTicket>,
    /// Verify parent ticket can run now.
    verify_available: bool,
    has_active_run: bool,
    archived_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    human_review: Option<HumanReviewResponse>,
    /// Present only when an implementation run reported a reviewer brief.
    #[serde(skip_serializing_if = "Option::is_none")]
    reviewer_brief: Option<crate::services::reviewer_brief::ReviewerBrief>,
    attachment_ids: Vec<Id>,
    attachments: Vec<AttachmentSummary>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AttachmentSummary {
    id: Id,
    filename: String,
    content_type: String,
    size_bytes: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PendingPlanResponse {
    plan_id: Id,
    revision: i32,
    markdown: String,
    change_requests: Vec<String>,
    suggest_skip_human_review: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ApprovedPlanResponse {
    plan_id: Id,
    markdown: String,
    steps: Vec<String>,
    /// Commit SHA the stored criteria results were written for, when a row
    /// exists. Present even when results are stale for the reviewed commit.
    #[serde(skip_serializing_if = "Option::is_none")]
    criteria_commit_sha: Option<String>,
    /// The plan's acceptance criteria, each with the latest result for the
    /// reviewed commit (or not checked).
    criteria: Vec<crate::services::criteria_results::CriterionView>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct HumanReviewResponse {
    head_sha: String,
    short_sha: String,
    stale: bool,
    merged: bool,
    git_state: String,
    git_state_reason: Option<String>,
    accepted_by_coppice: bool,
    merged_sha: Option<String>,
    merged_base_branch: Option<String>,
    comment_ids: Vec<Id>,
    run_ids: Vec<Id>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateTicketBody {
    title: String,
    #[serde(default)]
    description: String,
    repo_id: Option<Id>,
    priority: Option<String>,
    #[serde(default)]
    skip_human_review: bool,
    #[serde(default)]
    attachment_ids: Vec<Id>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateTicketBody {
    title: Option<String>,
    description: Option<String>,
    repo_id: Option<Id>,
    priority: Option<String>,
    branch_name: Option<String>,
    owner_user_id: Option<Id>,
    skip_planning: Option<bool>,
    skip_human_review: Option<bool>,
    auto_merge: Option<bool>,
    attachment_ids: Option<Vec<Id>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApprovePlanBody {
    skip_human_review: Option<bool>,
    auto_merge: Option<bool>,
    /// Accept each live plan-run set's recommended option when nothing was picked.
    accept_recommended: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateStatusBody {
    status: String,
    substatus: Option<String>,
    substatus_metadata: Option<Value>,
    /// Bypass unmet dependency wait (posts a system warning comment).
    #[serde(default)]
    force: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AddDependencyBody {
    depends_on_ticket_id: Id,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct RunAgentBody {
    #[serde(default)]
    force: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AssignAgentBody {
    agent_id: Option<Id>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListTicketsQuery {
    status: Option<String>,
    assignee_agent_id: Option<Id>,
    #[serde(default)]
    include_archived: bool,
}

pub(crate) fn ticket_to_response(item: TicketWithDisplay) -> TicketResponse {
    let ticket = item.ticket;
    let pending_assign_recommendation = ticket
        .pending_assign_recommendation
        .as_ref()
        .and_then(|value| serde_json::from_value(value.clone()).ok());
    let pending_split_recommendation = ticket
        .pending_split_recommendation
        .as_ref()
        .and_then(|value| serde_json::from_value(value.clone()).ok());
    TicketResponse {
        id: ticket.id,
        board_id: ticket.board_id,
        repo_id: ticket.repo_id,
        title: ticket.title,
        description: Some(ticket.description),
        status: ticket.status.to_string_snake(),
        substatus: ticket.substatus.map(|s| s.to_string_snake()),
        substatus_metadata: ticket.substatus_metadata,
        priority: ticket.priority.map(|p| p.to_string_snake()),
        assignee_agent_id: ticket.assignee_agent_id,
        suggested_assignee: None,
        owner_user_id: ticket.owner_user_id,
        branch_name: ticket.branch_name,
        created_by: ticket.created_by,
        created_by_id: ticket.created_by_id,
        created_at: ticket.created_at.format(&Rfc3339).unwrap_or_default(),
        updated_at: ticket.updated_at.format(&Rfc3339).unwrap_or_default(),
        last_activity_at: item.last_activity_at.format(&Rfc3339).unwrap_or_default(),
        substatus_display: item.substatus_display,
        pending_assign_recommendation,
        parent_ticket_id: ticket.parent_ticket_id,
        pending_split_recommendation,
        clarification_round: ticket.clarification_round,
        skip_planning: ticket.skip_planning,
        skip_human_review: ticket.skip_human_review,
        auto_merge: ticket.auto_merge,
        plan_approved: item.plan_approved,
        latest_plan_run_status: item.latest_plan_run_status,
        approved_plan: None,
        pending_plan: None,
        plan_questions: item.plan_questions,
        has_plan: item.has_plan,
        split_parent: item.split_parent,
        split_progress: None,
        waiting_on: Vec::new(),
        verify_available: item.verify_available,
        has_active_run: item.has_active_run,
        archived_at: ticket
            .archived_at
            .map(|ts| ts.format(&Rfc3339).unwrap_or_default()),
        human_review: item.human_review.map(|review| {
            let short_sha = short_commit_sha(&review.head_sha).to_string();
            let git_state = state_from_review(Some(&review), ticket.status)
                .as_str()
                .to_string();
            HumanReviewResponse {
                git_state,
                git_state_reason: review.git_outcome_reason,
                accepted_by_coppice: review.accepted_by_coppice,
                merged_sha: review.merged_sha,
                merged_base_branch: review.merged_base_branch,
                head_sha: review.head_sha,
                short_sha,
                stale: review.stale,
                merged: review.merged_at.is_some(),
                comment_ids: review.comment_ids,
                run_ids: review.run_ids,
            }
        }),
        reviewer_brief: None,
        attachment_ids: ticket.attachment_ids,
        attachments: Vec::new(),
    }
}

async fn load_attachment_summaries(
    pool: &sqlx::PgPool,
    ids: &[Id],
) -> Result<Vec<AttachmentSummary>, CommentError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows = CommentService::new(pool)
        .list_attachments_by_ids(ids)
        .await?;
    let by_id: HashMap<Id, _> = rows.into_iter().map(|row| (row.id, row)).collect();
    Ok(ids
        .iter()
        .filter_map(|id| by_id.get(id))
        .map(|row| AttachmentSummary {
            id: row.id,
            filename: row.filename.clone(),
            content_type: row.content_type.clone(),
            size_bytes: row.size_bytes,
        })
        .collect())
}

async fn store_attachment_ids(
    pool: &sqlx::PgPool,
    store: &crate::storage::attachment_store::AttachmentStore,
    ticket: TicketWithDisplay,
    attachment_ids: Option<Vec<Id>>,
) -> Result<TicketWithDisplay, StatusCode> {
    let Some(attachment_ids) = attachment_ids else {
        return Ok(ticket);
    };
    let mut unique = Vec::new();
    for id in attachment_ids {
        if !unique.contains(&id) {
            unique.push(id);
        }
    }
    if !unique.is_empty() {
        let found = CommentService::new(pool)
            .list_attachments_by_ids(&unique)
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if found.len() != unique.len() {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    let dropped: Vec<Id> = ticket
        .ticket
        .attachment_ids
        .iter()
        .filter(|id| !unique.contains(id))
        .copied()
        .collect();
    let updated = TicketService::new(pool)
        .set_attachment_ids(ticket.ticket.id, &unique)
        .await
        .map_err(map_error)?;
    if let Err(err) =
        crate::services::attachment_cleanup::delete_if_unreferenced(pool, store, &dropped).await
    {
        tracing::warn!(error = %err, "could not remove dropped attachments");
    }
    Ok(updated)
}

trait StatusSerde {
    fn to_string_snake(&self) -> String;
}

impl StatusSerde for TicketStatus {
    fn to_string_snake(&self) -> String {
        serde_json::to_value(self)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default()
    }
}

impl StatusSerde for Substatus {
    fn to_string_snake(&self) -> String {
        serde_json::to_value(self)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default()
    }
}

impl StatusSerde for TicketPriority {
    fn to_string_snake(&self) -> String {
        serde_json::to_value(self)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default()
    }
}

fn map_run_error(err: RunError) -> StatusCode {
    match err {
        RunError::ActiveRunExists => StatusCode::CONFLICT,
        RunError::NotFound => StatusCode::NOT_FOUND,
        RunError::Validation(_) => StatusCode::BAD_REQUEST,
        RunError::Database(_) => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ApiMessageResponse {
    message: String,
}

enum RunAgentError {
    Status(StatusCode),
    Message(StatusCode, String),
}

impl IntoResponse for RunAgentError {
    fn into_response(self) -> Response {
        match self {
            RunAgentError::Status(code) => code.into_response(),
            RunAgentError::Message(code, message) => {
                (code, Json(ApiMessageResponse { message })).into_response()
            }
        }
    }
}

fn map_run_error_response(err: RunError) -> RunAgentError {
    match &err {
        RunError::ActiveRunExists => RunAgentError::Message(
            StatusCode::CONFLICT,
            "An active run already exists for this ticket and agent.".into(),
        ),
        RunError::NotFound => RunAgentError::Status(StatusCode::NOT_FOUND),
        RunError::Validation(msg) if msg == crate::domain::browser_sign_in::SIGN_IN_BLOCKS_RUN => {
            RunAgentError::Message(StatusCode::CONFLICT, msg.clone())
        }
        RunError::Validation(msg) => RunAgentError::Message(StatusCode::BAD_REQUEST, msg.clone()),
        RunError::Database(db_err) => {
            tracing::error!(error = %db_err, "run-agent database error");
            RunAgentError::Message(
                StatusCode::INTERNAL_SERVER_ERROR,
                "An internal error occurred.".into(),
            )
        }
    }
}

fn map_ticket_error_response(err: TicketError) -> RunAgentError {
    match err {
        TicketError::Archived => RunAgentError::Message(
            StatusCode::CONFLICT,
            "ticket is archived; unarchive before continuing".into(),
        ),
        TicketError::ActiveRunExists => RunAgentError::Message(
            StatusCode::CONFLICT,
            "An active run already exists for this ticket.".into(),
        ),
        other => RunAgentError::Status(map_error(other)),
    }
}

pub(crate) fn map_error(err: TicketError) -> StatusCode {
    match err {
        TicketError::TicketNotFound | TicketError::BoardNotFound => StatusCode::NOT_FOUND,
        TicketError::InvalidStatus
        | TicketError::InvalidSubstatus
        | TicketError::InvalidPriority
        | TicketError::Validation(_) => StatusCode::BAD_REQUEST,
        TicketError::ActiveRunExists
        | TicketError::Archived
        | TicketError::BranchNameLocked
        | TicketError::AlreadyAccepted => StatusCode::CONFLICT,
        TicketError::Database(_) => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

fn map_split_error(err: SplitError) -> StatusCode {
    match err {
        SplitError::Validation(_) => StatusCode::BAD_REQUEST,
        SplitError::Ticket(e) => map_error(e),
        SplitError::Agent(_) => StatusCode::INTERNAL_SERVER_ERROR,
        SplitError::Plan(crate::services::planning_service::PlanError::Validation(_)) => {
            StatusCode::BAD_REQUEST
        }
        SplitError::Plan(_) => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

fn map_ticket_git_error_response(err: TicketGitError) -> TicketGitApiError {
    if matches!(
        err,
        TicketGitError::GithubAuthRequired | TicketGitError::NoForgeToken
    ) {
        return TicketGitApiError::AuthRequired;
    }
    let (status, message) = match err {
        TicketGitError::TicketNotFound => (StatusCode::NOT_FOUND, "Ticket not found.".into()),
        TicketGitError::NoRepo => (
            StatusCode::BAD_REQUEST,
            "Ticket has no linked repository.".into(),
        ),
        TicketGitError::RepoNotFound => (StatusCode::NOT_FOUND, "Repository not found.".into()),
        TicketGitError::RepoNotReady => (
            StatusCode::BAD_REQUEST,
            "Repository is not ready. Verify the path in Settings → Repositories.".into(),
        ),
        TicketGitError::TicketBranchMissing(branch) => (
            StatusCode::BAD_REQUEST,
            format!("Ticket branch `{branch}` was not found in the repository."),
        ),
        TicketGitError::WorktreeAlreadyRemoved => (
            StatusCode::BAD_REQUEST,
            "Worktree has already been removed.".into(),
        ),
        TicketGitError::ActiveRun => (
            StatusCode::CONFLICT,
            "Stop the agent run first. Coppice doesn't remove a worktree an agent is working in."
                .into(),
        ),
        TicketGitError::WorktreeMissing => (
            StatusCode::BAD_REQUEST,
            "Ticket worktree does not exist — rebase requires an existing worktree.".into(),
        ),
        TicketGitError::Conflict {
            kind,
            base_branch,
            paths,
            detail: _,
        } => (
            StatusCode::BAD_REQUEST,
            crate::copy::conflict::conflict_message(conflict_action(kind), &base_branch, &paths),
        ),
        TicketGitError::InvalidBranchName => {
            (StatusCode::BAD_REQUEST, "Invalid base branch name.".into())
        }
        TicketGitError::PushDisabled => (
            StatusCode::FORBIDDEN,
            "Git push is disabled. Set git.push_enabled = true in server config.".into(),
        ),
        TicketGitError::NoRemoteUrl => (
            StatusCode::BAD_REQUEST,
            "Repository has no remote_url. Set one in Settings → Repositories.".into(),
        ),
        TicketGitError::NoForgeToken | TicketGitError::GithubAuthRequired => (
            StatusCode::UNAUTHORIZED,
            "Sign in to GitHub to continue.".into(),
        ),
        TicketGitError::NotGitHub => (
            StatusCode::BAD_REQUEST,
            "Create PR via API requires a GitHub remote_url.".into(),
        ),
        TicketGitError::ReviewShaMismatch => (
            StatusCode::CONFLICT,
            "Not merged. This isn't the commit you reviewed.".into(),
        ),
        TicketGitError::ReviewAcceptanceMissing => (
            StatusCode::CONFLICT,
            "Not merged. Accept again so Coppice knows which commit you reviewed.".into(),
        ),
        TicketGitError::MainCheckoutDirty => (
            StatusCode::BAD_REQUEST,
            "main repository has uncommitted changes — commit or stash before merging".into(),
        ),
        TicketGitError::MergeComment(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Unable to record merge comment.".into(),
        ),
        TicketGitError::Git(msg) => (StatusCode::BAD_REQUEST, msg),
        TicketGitError::GitHubApi(msg) => (StatusCode::BAD_REQUEST, format!("GitHub API: {msg}")),
        TicketGitError::Ticket(e) => {
            let message = ticket_error_message(&e);
            (map_error(e), message)
        }
        TicketGitError::Worktree(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        TicketGitError::Io(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        TicketGitError::Database(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "An internal error occurred.".into(),
        ),
        TicketGitError::Secret(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Unable to decrypt forge token.".into(),
        ),
    };
    TicketGitApiError::Message(status, message)
}

fn ticket_error_message(err: &TicketError) -> String {
    match err {
        TicketError::Validation(message) => message.clone(),
        TicketError::Archived => "ticket is archived; unarchive before continuing".into(),
        TicketError::ActiveRunExists => "An active run already exists for this ticket.".into(),
        _ => err.to_string(),
    }
}

fn conflict_action(kind: GitConflictKind) -> &'static str {
    match kind {
        GitConflictKind::Merge => crate::copy::conflict::MERGE_ACTION,
        GitConflictKind::Rebase => crate::copy::conflict::REBASE_ACTION,
    }
}

fn connector_is_ready(state: &AppState, connector: &str) -> bool {
    if connector == coppice_connectors::MOCK {
        return true;
    }
    matches!(
        state
            .connector_probes
            .get(connector)
            .map(|cached| cached.readiness),
        Some(coppice_connectors::sign_in::Readiness::Ready)
    )
}

async fn git_failure_response(
    state: &AppState,
    pool: &sqlx::PgPool,
    ticket_id: Id,
    err: TicketGitError,
) -> TicketGitApiError {
    match err {
        TicketGitError::Conflict {
            kind,
            base_branch,
            paths,
            detail,
        } => {
            tracing::info!(%detail, ?paths, "git conflict aborted");
            let ready = |connector: &str| connector_is_ready(state, connector);
            let body = conflict_resolve::build_git_conflict_response(
                pool,
                ticket_id,
                kind,
                base_branch,
                paths,
                &ready,
            )
            .await;
            TicketGitApiError::Conflict(Box::new(body))
        }
        TicketGitError::GithubAuthRequired | TicketGitError::NoForgeToken => {
            TicketGitApiError::AuthRequired
        }
        other => map_ticket_git_error_response(other),
    }
}

enum TicketGitApiError {
    Message(StatusCode, String),
    AuthRequired,
    // Boxed so the error type stays small enough for `Result`.
    Conflict(Box<GitConflictHttp>),
}

#[derive(serde::Serialize)]
struct GithubAuthRequiredResponse {
    message: String,
    code: String,
}

impl IntoResponse for TicketGitApiError {
    fn into_response(self) -> Response {
        match self {
            TicketGitApiError::Message(code, message) => {
                (code, Json(ApiMessageResponse { message })).into_response()
            }
            TicketGitApiError::AuthRequired => (
                StatusCode::UNAUTHORIZED,
                Json(GithubAuthRequiredResponse {
                    message: "Sign in to GitHub to continue.".into(),
                    code: "github_auth_required".into(),
                }),
            )
                .into_response(),
            TicketGitApiError::Conflict(body) => {
                (StatusCode::BAD_REQUEST, Json(body)).into_response()
            }
        }
    }
}

fn ticket_git_service<'a>(state: &'a AppState, pool: &'a sqlx::PgPool) -> TicketGitService<'a> {
    TicketGitService::from_state(state, pool)
}

async fn create_git_action_comment(
    pool: &sqlx::PgPool,
    state: &AppState,
    ticket_id: Id,
    user_id: Id,
    body: &str,
) -> Result<(), StatusCode> {
    git_flow::create_git_action_comment(state, pool, ticket_id, Actor::User(user_id), body)
        .await
        .map(|_| ())
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

fn parse_status(status: &str) -> Result<TicketStatus, TicketError> {
    status_from_str(status).ok_or(TicketError::InvalidStatus)
}

fn parse_substatus(substatus: &str) -> Result<Substatus, TicketError> {
    substatus_from_str(substatus).ok_or(TicketError::InvalidSubstatus)
}

fn parse_priority(priority: &str) -> Result<TicketPriority, TicketError> {
    priority_from_str(priority).ok_or(TicketError::InvalidPriority)
}

async fn load_suggested_planner(pool: &sqlx::PgPool) -> Result<Option<Agent>, StatusCode> {
    let agents = AgentService::new(pool).list_agents().await.map_err(|err| {
        tracing::warn!(error = %err, "could not load agents for assignee suggestion");
        StatusCode::INTERNAL_SERVER_ERROR
    })?;
    Ok(planner_for_ticket(&agents).cloned())
}

fn respond_with_suggestion(item: TicketWithDisplay, planner: Option<&Agent>) -> TicketResponse {
    let suggested = suggested_assignee(&item.ticket, planner);
    let mut response = ticket_to_response(item);
    response.suggested_assignee = suggested;
    response
}

fn build_filters(query: ListTicketsQuery) -> Result<TicketFilters, TicketError> {
    let status = match query.status {
        Some(s) => Some(parse_status(&s)?),
        None => None,
    };
    Ok(TicketFilters {
        status,
        assignee_agent_id: query.assignee_agent_id,
        include_archived: query.include_archived,
    })
}

async fn list_tickets(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(board_id): Path<Id>,
    Query(query): Query<ListTicketsQuery>,
) -> Result<Json<Vec<TicketResponse>>, StatusCode> {
    let pool = pool_from_state(&state)?;
    let service = TicketService::new(pool);
    let filters = build_filters(query).map_err(map_error)?;
    let tickets = service
        .list_by_board(board_id, &filters)
        .await
        .map_err(map_error)?;
    let planner = load_suggested_planner(pool).await?;
    let mut responses: Vec<TicketResponse> = tickets
        .into_iter()
        .map(|item| {
            let mut response = respond_with_suggestion(item, planner.as_ref());
            response.description = None;
            response
        })
        .collect();
    attach_split_progress(pool, &mut responses)
        .await
        .map_err(map_error)?;
    attach_waiting_on(pool, &mut responses)
        .await
        .map_err(map_error)?;
    Ok(Json(responses))
}

async fn create_ticket(
    State(state): State<Arc<AppState>>,
    AuthUser { user, .. }: AuthUser,
    Path(board_id): Path<Id>,
    Json(body): Json<CreateTicketBody>,
) -> Result<(StatusCode, Json<TicketResponse>), StatusCode> {
    let pool = pool_from_state(&state)?;
    let service = TicketService::new(pool);
    let priority = match body.priority.as_deref() {
        Some(p) => Some(parse_priority(p).map_err(map_error)?),
        None => None,
    };
    let ticket = service
        .create(
            board_id,
            &body.title,
            &body.description,
            body.repo_id,
            priority,
            &user.email,
            user.id,
        )
        .await
        .map_err(map_error)?;
    let ticket = if body.skip_human_review {
        service
            .set_skip_human_review(ticket.ticket.id, true)
            .await
            .map_err(map_error)?
    } else {
        ticket
    };
    let ticket =
        store_attachment_ids(pool, &state.attachments, ticket, Some(body.attachment_ids)).await?;
    let planner = load_suggested_planner(pool).await?;
    let mut response = respond_with_suggestion(ticket, planner.as_ref());
    response.attachments = load_attachment_summaries(pool, &response.attachment_ids)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok((StatusCode::CREATED, Json(response)))
}

async fn get_ticket(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(ticket_id): Path<Id>,
) -> Result<Json<TicketResponse>, StatusCode> {
    let pool = pool_from_state(&state)?;
    let service = TicketService::new(pool);
    let ticket = service.get(ticket_id).await.map_err(map_error)?;
    let planner = load_suggested_planner(pool).await?;
    let suggested = suggested_assignee(&ticket.ticket, planner.as_ref());
    let mut response = with_approved_plan(&state, pool, ticket)
        .await
        .map_err(map_error)?;
    response.suggested_assignee = suggested;
    attach_split_progress(pool, std::slice::from_mut(&mut response))
        .await
        .map_err(map_error)?;
    attach_waiting_on(pool, std::slice::from_mut(&mut response))
        .await
        .map_err(map_error)?;
    Ok(Json(response))
}

/// Signed-in only. Serves a QA evidence image for the ticket.
async fn get_qa_evidence(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path((ticket_id, file)): Path<(Id, String)>,
) -> Result<impl IntoResponse, StatusCode> {
    let pool = pool_from_state(&state)?;
    TicketService::new(pool)
        .get(ticket_id)
        .await
        .map_err(map_error)?;
    let artifacts = PathBuf::from(&state.config.storage.artifacts_dir);
    let bytes = crate::services::criteria_results::read_qa_evidence(&artifacts, ticket_id, &file)
        .map_err(|err| match err {
        crate::services::criteria_results::QaEvidenceReadError::Invalid => StatusCode::BAD_REQUEST,
        crate::services::criteria_results::QaEvidenceReadError::NotFound => StatusCode::NOT_FOUND,
    })?;
    Ok((
        [
            (
                header::CONTENT_TYPE,
                crate::services::criteria_results::qa_evidence_media_type(&file).to_string(),
            ),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
            (
                header::CONTENT_SECURITY_POLICY,
                "default-src 'none'; sandbox".to_string(),
            ),
            (header::CACHE_CONTROL, "no-store".to_string()),
        ],
        Body::from(bytes),
    ))
}

async fn archive_ticket(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(ticket_id): Path<Id>,
) -> Result<Json<TicketResponse>, RunAgentError> {
    let pool = pool_from_state(&state).map_err(RunAgentError::Status)?;
    let ticket = TicketService::new(pool)
        .archive(ticket_id)
        .await
        .map_err(map_ticket_error_response)?;
    spawn_archived_ticket_cleanup(&state, ticket_id);
    Ok(Json(ticket_to_response(ticket)))
}

/// Off the request path: drop the archived ticket's worktree, branch and run
/// artifacts.
fn spawn_archived_ticket_cleanup(state: &Arc<AppState>, ticket_id: Id) {
    crate::services::worktree_cleanup::spawn_cleanup(state, ticket_id);
    let Some(pool) = state.db.clone() else {
        return;
    };
    let artifacts_dir = state.config.storage.artifacts_dir.clone();
    tokio::spawn(async move {
        if let Err(err) = crate::services::artifact_retention::remove_ticket_run_artifacts(
            &pool,
            std::path::Path::new(&artifacts_dir),
            ticket_id,
        )
        .await
        {
            tracing::warn!(%ticket_id, error = %err, "could not remove archived ticket's run artifacts");
        }
    });
}

async fn unarchive_ticket(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(ticket_id): Path<Id>,
) -> Result<Json<TicketResponse>, StatusCode> {
    let pool = pool_from_state(&state)?;
    let ticket = TicketService::new(pool)
        .unarchive(ticket_id)
        .await
        .map_err(map_error)?;
    Ok(Json(ticket_to_response(ticket)))
}

async fn update_ticket(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(ticket_id): Path<Id>,
    Json(body): Json<UpdateTicketBody>,
) -> Result<Json<TicketResponse>, StatusCode> {
    let pool = pool_from_state(&state)?;
    let service = TicketService::new(pool);
    let priority = match body.priority.as_deref() {
        Some(p) => Some(Some(parse_priority(p).map_err(map_error)?)),
        None => None,
    };
    let has_field_update = body.title.is_some()
        || body.description.is_some()
        || body.repo_id.is_some()
        || body.priority.is_some()
        || body.branch_name.is_some()
        || body.owner_user_id.is_some()
        || body.skip_planning.is_some();
    let ticket = if has_field_update {
        service
            .update_fields(
                ticket_id,
                body.title.as_deref(),
                body.description.as_deref(),
                body.repo_id.map(Some),
                priority,
                body.branch_name.as_deref().map(Some),
                body.owner_user_id.map(Some),
                body.skip_planning,
                true,
            )
            .await
            .map_err(map_error)?
    } else {
        service.get(ticket_id).await.map_err(map_error)?
    };
    let ticket = match body.skip_human_review {
        Some(value) => service
            .set_skip_human_review(ticket_id, value)
            .await
            .map_err(map_error)?,
        None => ticket,
    };
    let ticket = match body.auto_merge {
        Some(value) => service
            .set_auto_merge(ticket_id, value)
            .await
            .map_err(map_error)?,
        None => ticket,
    };
    let ticket =
        store_attachment_ids(pool, &state.attachments, ticket, body.attachment_ids).await?;
    crate::events::publish_ticket_updated(&state.event_bus, &ticket);
    let planner = load_suggested_planner(pool).await?;
    let mut response = respond_with_suggestion(ticket, planner.as_ref());
    response.attachments = load_attachment_summaries(pool, &response.attachment_ids)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(response))
}

pub(super) enum UpdateStatusError {
    Status(StatusCode),
    Message(StatusCode, String),
}

impl IntoResponse for UpdateStatusError {
    fn into_response(self) -> Response {
        match self {
            UpdateStatusError::Status(code) => code.into_response(),
            UpdateStatusError::Message(code, message) => {
                (code, Json(ApiMessageResponse { message })).into_response()
            }
        }
    }
}

fn map_update_status_error(err: TicketError) -> UpdateStatusError {
    match err {
        TicketError::Validation(message)
            if message == DONE_REQUIRES_ACCEPT
                || message == PLAN_REQUIRED
                || message == DONE_COLUMN_HOLDS
                || message == READY_REQUIRES_PLAN
                || crate::copy::review::is_ready_hold(&message)
                || crate::copy::review::is_entry_hold(&message)
                || message.contains("waiting on") =>
        {
            UpdateStatusError::Message(StatusCode::BAD_REQUEST, message)
        }
        other => UpdateStatusError::Status(map_error(other)),
    }
}

async fn update_status(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(ticket_id): Path<Id>,
    Json(body): Json<UpdateStatusBody>,
) -> Result<Json<TicketResponse>, UpdateStatusError> {
    let pool = pool_from_state(&state).map_err(UpdateStatusError::Status)?;
    let service = TicketService::new(pool);
    let status = parse_status(&body.status).map_err(map_update_status_error)?;
    let substatus = match body.substatus {
        Some(s) => Some(Some(parse_substatus(&s).map_err(map_update_status_error)?)),
        None => None,
    };
    let substatus_metadata = body.substatus_metadata.map(Some);
    let previous = service
        .get(ticket_id)
        .await
        .map_err(map_update_status_error)?;
    let mut ticket = service
        .update_status_with_force(ticket_id, status, substatus, substatus_metadata, body.force)
        .await
        .map_err(map_update_status_error)?;
    if previous.ticket.status != TicketStatus::Ready && ticket.ticket.status == TicketStatus::Ready
    {
        if let Err(err) = PlanningService::new(pool).on_entered_ready(ticket_id).await {
            tracing::warn!(error = %err, %ticket_id, "tech lead run did not start");
        }
        ticket = service
            .get(ticket_id)
            .await
            .map_err(map_update_status_error)?;
        publish_ticket_and_runs(&state, pool, &ticket).await;
    }
    if previous.ticket.status != ticket.ticket.status
        && crate::domain::workflow::is_owned_stage(ticket.ticket.status)
    {
        if let Err(err) = StageOwnerService::new(pool, &state.config.workflow)
            .on_entered_review_stage(ticket_id)
            .await
        {
            tracing::warn!(error = %err, %ticket_id, "stage owner run did not start");
        }
        ticket = service
            .get(ticket_id)
            .await
            .map_err(map_update_status_error)?;
    }
    let planner = load_suggested_planner(pool)
        .await
        .map_err(UpdateStatusError::Status)?;
    Ok(Json(respond_with_suggestion(ticket, planner.as_ref())))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlanChangesBody {
    comment: String,
}

async fn start_plan_run(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(ticket_id): Path<Id>,
) -> Result<Json<TicketResponse>, UpdateStatusError> {
    let pool = pool_from_state(&state).map_err(UpdateStatusError::Status)?;
    let current = TicketService::new(pool)
        .get(ticket_id)
        .await
        .map_err(map_update_status_error)?;
    TicketService::ensure_not_archived(&current.ticket).map_err(map_update_status_error)?;
    let outcome = PlanningService::new(pool)
        .start_planning(ticket_id)
        .await
        .map_err(map_plan_error)?;
    if matches!(outcome, StartOutcome::NoPlanner) {
        return Err(UpdateStatusError::Message(
            StatusCode::BAD_REQUEST,
            NO_PM.to_string(),
        ));
    }
    let ticket = TicketService::new(pool)
        .get(ticket_id)
        .await
        .map_err(map_update_status_error)?;
    publish_ticket_and_runs(&state, pool, &ticket).await;
    Ok(Json(ticket_to_response(ticket)))
}

async fn approve_plan(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(ticket_id): Path<Id>,
    body: axum::body::Bytes,
) -> Result<Json<TicketResponse>, UpdateStatusError> {
    let pool = pool_from_state(&state).map_err(UpdateStatusError::Status)?;
    // The body is optional: an empty one leaves the skip / auto-merge flags unchanged.
    let (skip_human_review, auto_merge, accept_recommended) =
        if body.iter().all(u8::is_ascii_whitespace) {
            (None, None, false)
        } else {
            let parsed = serde_json::from_slice::<ApprovePlanBody>(&body)
                .map_err(|_| UpdateStatusError::Status(StatusCode::BAD_REQUEST))?;
            (
                parsed.skip_human_review,
                parsed.auto_merge,
                parsed.accept_recommended.unwrap_or(false),
            )
        };
    PlanningService::new(pool)
        .approve(
            ticket_id,
            &state.config.workflow,
            skip_human_review,
            auto_merge,
            accept_recommended,
        )
        .await
        .map_err(map_plan_error)?;
    let ticket = TicketService::new(pool)
        .get(ticket_id)
        .await
        .map_err(map_update_status_error)?;
    publish_ticket_and_runs(&state, pool, &ticket).await;
    Ok(Json(
        with_approved_plan(&state, pool, ticket)
            .await
            .map_err(map_update_status_error)?,
    ))
}

async fn ask_for_plan_changes(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(ticket_id): Path<Id>,
    Json(body): Json<PlanChangesBody>,
) -> Result<Json<TicketResponse>, UpdateStatusError> {
    let pool = pool_from_state(&state).map_err(UpdateStatusError::Status)?;
    PlanningService::new(pool)
        .ask_for_changes(ticket_id, &body.comment)
        .await
        .map_err(map_plan_error)?;
    let ticket = TicketService::new(pool)
        .get(ticket_id)
        .await
        .map_err(map_update_status_error)?;
    publish_ticket_and_runs(&state, pool, &ticket).await;
    Ok(Json(ticket_to_response(ticket)))
}

#[derive(Deserialize)]
struct PlanAnswersBody {
    answers: Vec<String>,
}

async fn send_plan_answers(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(ticket_id): Path<Id>,
    Json(body): Json<PlanAnswersBody>,
) -> Result<Json<TicketResponse>, UpdateStatusError> {
    let pool = pool_from_state(&state).map_err(UpdateStatusError::Status)?;
    PlanningService::new(pool)
        .send_answers(ticket_id, &body.answers)
        .await
        .map_err(map_plan_error)?;
    let ticket = TicketService::new(pool)
        .get(ticket_id)
        .await
        .map_err(map_update_status_error)?;
    publish_ticket_and_runs(&state, pool, &ticket).await;
    Ok(Json(ticket_to_response(ticket)))
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct VerifyParentBody {
    #[serde(default)]
    agent_id: Option<Id>,
}

async fn attach_split_progress(
    pool: &sqlx::PgPool,
    tickets: &mut [TicketResponse],
) -> Result<(), TicketError> {
    if tickets.is_empty() {
        return Ok(());
    }
    let ids: Vec<Id> = tickets.iter().map(|ticket| ticket.id).collect();
    let progress = SplitAutopilot::new(pool)
        .progress_for(&ids)
        .await
        .map_err(|err| match err {
            crate::services::planning_service::PlanError::Database(err) => {
                TicketError::Database(err)
            }
            crate::services::planning_service::PlanError::Validation(message) => {
                TicketError::Validation(message)
            }
        })?;
    for ticket in tickets {
        if let Some(progress) = progress.get(&ticket.id) {
            ticket.split_progress = Some(progress.clone());
        }
    }
    Ok(())
}

async fn attach_waiting_on(
    pool: &sqlx::PgPool,
    tickets: &mut [TicketResponse],
) -> Result<(), TicketError> {
    if tickets.is_empty() {
        return Ok(());
    }
    let ids: Vec<Id> = tickets.iter().map(|ticket| ticket.id).collect();
    let waiting = DependencyService::new(pool)
        .waiting_on_many(&ids)
        .await
        .map_err(TicketError::from)?;
    for ticket in tickets {
        if let Some(deps) = waiting.get(&ticket.id) {
            ticket.waiting_on = deps.clone();
        }
    }
    Ok(())
}

async fn list_dependencies(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(ticket_id): Path<Id>,
) -> Result<Json<Vec<DependencyLink>>, StatusCode> {
    let pool = pool_from_state(&state)?;
    let list = DependencyService::new(pool)
        .list_all(ticket_id)
        .await
        .map_err(|err| match err {
            DependencyError::Database(err) => {
                tracing::warn!(error = %err, "list dependencies failed");
                StatusCode::INTERNAL_SERVER_ERROR
            }
            DependencyError::NotFound => StatusCode::NOT_FOUND,
            DependencyError::Validation(_) => StatusCode::BAD_REQUEST,
        })?;
    Ok(Json(list))
}

async fn add_dependency(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(ticket_id): Path<Id>,
    Json(body): Json<AddDependencyBody>,
) -> Result<StatusCode, UpdateStatusError> {
    let pool = pool_from_state(&state).map_err(UpdateStatusError::Status)?;
    DependencyService::new(pool)
        .add(ticket_id, body.depends_on_ticket_id)
        .await
        .map_err(map_dependency_error)?;
    publish_ticket_state(&state, pool, ticket_id).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn remove_dependency(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path((ticket_id, depends_on_ticket_id)): Path<(Id, Id)>,
) -> Result<StatusCode, UpdateStatusError> {
    let pool = pool_from_state(&state).map_err(UpdateStatusError::Status)?;
    DependencyService::new(pool)
        .remove(ticket_id, depends_on_ticket_id)
        .await
        .map_err(map_dependency_error)?;
    publish_ticket_state(&state, pool, ticket_id).await;
    Ok(StatusCode::NO_CONTENT)
}

fn map_dependency_error(err: DependencyError) -> UpdateStatusError {
    match err {
        DependencyError::Validation(message) => {
            UpdateStatusError::Message(StatusCode::BAD_REQUEST, message)
        }
        DependencyError::NotFound => UpdateStatusError::Status(StatusCode::NOT_FOUND),
        DependencyError::Database(err) => {
            tracing::warn!(error = %err, "dependency database error");
            UpdateStatusError::Status(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

async fn split_control_response(
    state: &AppState,
    pool: &sqlx::PgPool,
    ticket_id: Id,
) -> Result<Json<TicketResponse>, UpdateStatusError> {
    let ticket = TicketService::new(pool)
        .get(ticket_id)
        .await
        .map_err(map_update_status_error)?;
    let mut response = with_approved_plan(state, pool, ticket)
        .await
        .map_err(map_update_status_error)?;
    attach_split_progress(pool, std::slice::from_mut(&mut response))
        .await
        .map_err(map_update_status_error)?;
    attach_waiting_on(pool, std::slice::from_mut(&mut response))
        .await
        .map_err(map_update_status_error)?;
    publish_ticket_state(state, pool, ticket_id).await;
    Ok(Json(response))
}

async fn split_pause(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(ticket_id): Path<Id>,
) -> Result<Json<TicketResponse>, UpdateStatusError> {
    let pool = pool_from_state(&state).map_err(UpdateStatusError::Status)?;
    SplitAutopilot::new(pool)
        .pause(ticket_id)
        .await
        .map_err(map_plan_error)?;
    split_control_response(&state, pool, ticket_id).await
}

async fn split_resume(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(ticket_id): Path<Id>,
) -> Result<Json<TicketResponse>, UpdateStatusError> {
    let pool = pool_from_state(&state).map_err(UpdateStatusError::Status)?;
    SplitAutopilot::new(pool)
        .resume(ticket_id)
        .await
        .map_err(map_plan_error)?;
    split_control_response(&state, pool, ticket_id).await
}

async fn split_start_next(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(ticket_id): Path<Id>,
) -> Result<Json<TicketResponse>, UpdateStatusError> {
    let pool = pool_from_state(&state).map_err(UpdateStatusError::Status)?;
    SplitAutopilot::new(pool)
        .start_next(ticket_id)
        .await
        .map_err(map_plan_error)?;
    split_control_response(&state, pool, ticket_id).await
}

async fn split_merged_elsewhere(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(ticket_id): Path<Id>,
) -> Result<Json<TicketResponse>, UpdateStatusError> {
    let pool = pool_from_state(&state).map_err(UpdateStatusError::Status)?;
    SplitAutopilot::new(pool)
        .merged_elsewhere(ticket_id)
        .await
        .map_err(map_plan_error)?;
    split_control_response(&state, pool, ticket_id).await
}

async fn verify_parent(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(ticket_id): Path<Id>,
    body: Option<Json<VerifyParentBody>>,
) -> Result<Json<TicketResponse>, UpdateStatusError> {
    let pool = pool_from_state(&state).map_err(UpdateStatusError::Status)?;
    let agent_id = body.and_then(|Json(body)| body.agent_id);
    PlanningService::new(pool)
        .start_verification(ticket_id, agent_id)
        .await
        .map_err(map_plan_error)?;
    let ticket = TicketService::new(pool)
        .get(ticket_id)
        .await
        .map_err(map_update_status_error)?;
    publish_ticket_and_runs(&state, pool, &ticket).await;
    Ok(Json(ticket_to_response(ticket)))
}

pub(super) fn map_plan_error(
    err: crate::services::planning_service::PlanError,
) -> UpdateStatusError {
    match err {
        crate::services::planning_service::PlanError::Validation(message) => {
            UpdateStatusError::Message(StatusCode::BAD_REQUEST, message)
        }
        crate::services::planning_service::PlanError::Database(err) => {
            tracing::warn!(error = %err, "plan request failed");
            UpdateStatusError::Status(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

async fn with_approved_plan(
    state: &AppState,
    pool: &sqlx::PgPool,
    ticket: TicketWithDisplay,
) -> Result<TicketResponse, TicketError> {
    let plan = PlanningService::new(pool)
        .approved_plan(ticket.ticket.id)
        .await
        .map_err(|err| match err {
            crate::services::planning_service::PlanError::Database(err) => {
                TicketError::Database(err)
            }
            crate::services::planning_service::PlanError::Validation(message) => {
                TicketError::Validation(message)
            }
        })?;
    let ticket_id = ticket.ticket.id;
    let status = ticket.ticket.status;
    let description = ticket.ticket.description.clone();
    let mut response = ticket_to_response(ticket);
    let (criteria_commit_sha, criteria) = match &plan {
        Some(plan) => {
            let texts = crate::copy::plan::current_plan_criteria(&description, &plan.markdown);
            let stored = crate::services::criteria_results::CriteriaResultsService::new(pool)
                .get(ticket_id)
                .await?;
            let criteria_commit_sha = stored.as_ref().map(|row| row.commit_sha.clone());
            let criteria = if texts.is_empty() {
                Vec::new()
            } else {
                let reviewed = if stored.is_none() {
                    None
                } else if PlanningService::new(pool)
                    .is_split_parent(ticket_id)
                    .await
                    .map_err(|err| TicketError::Validation(err.to_string()))?
                {
                    Some(crate::workers::job_worker::VERIFIED_RESULTS_SHA.to_string())
                } else {
                    reviewed_commit(state, pool, ticket_id).await?
                };
                crate::services::criteria_results::criteria_view(
                    &texts,
                    stored.as_ref(),
                    reviewed.as_deref(),
                )
            };
            (criteria_commit_sha, criteria)
        }
        None => (None, Vec::new()),
    };
    if status == TicketStatus::PlanReview && response.has_plan {
        let planning = PlanningService::new(pool);
        response.pending_plan = match planning.latest_plan(ticket_id).await {
            Ok(Some(latest)) => Some(PendingPlanResponse {
                plan_id: latest.id,
                revision: latest.revision,
                markdown: latest.body,
                suggest_skip_human_review: latest.suggest_skip_review,
                change_requests: planning
                    .change_requests(ticket_id)
                    .await
                    .map_err(|err| TicketError::Validation(err.to_string()))?,
            }),
            Ok(None) => None,
            Err(err) => return Err(TicketError::Validation(err.to_string())),
        };
    }
    response.approved_plan = plan.map(|plan| ApprovedPlanResponse {
        plan_id: plan.plan_id,
        markdown: plan.markdown,
        steps: plan.steps,
        criteria_commit_sha,
        criteria,
    });
    response.reviewer_brief = reviewer_brief_for_ticket(state, pool, ticket_id, status).await?;
    response.attachments = load_attachment_summaries(pool, &response.attachment_ids)
        .await
        .map_err(|err| match err {
            CommentError::Database(err) => TicketError::Database(err),
            other => TicketError::Validation(other.to_string()),
        })?;
    Ok(response)
}

/// The stored brief, hidden in Human Review when it was written for a different
/// commit than the one review is bound to.
/// The commit Human Review is bound to, or `None` when it can't be read.
async fn reviewed_commit(
    state: &AppState,
    pool: &sqlx::PgPool,
    ticket_id: Id,
) -> Result<Option<String>, TicketError> {
    match ticket_git_service(state, pool)
        .reviewed_head_sha(ticket_id)
        .await
    {
        Ok(sha) => Ok(sha),
        Err(crate::services::ticket_git_service::TicketGitError::Database(err)) => Err(err.into()),
        Err(crate::services::ticket_git_service::TicketGitError::Ticket(err)) => Err(err),
        Err(err) => {
            tracing::debug!(error = %err, "reviewed commit unavailable");
            Ok(None)
        }
    }
}

async fn reviewer_brief_for_ticket(
    state: &AppState,
    pool: &sqlx::PgPool,
    ticket_id: Id,
    status: TicketStatus,
) -> Result<Option<crate::services::reviewer_brief::ReviewerBrief>, TicketError> {
    let brief = crate::services::reviewer_brief::ReviewerBriefService::new(pool)
        .get(ticket_id)
        .await?;
    if status != TicketStatus::WaitForFinalReview {
        return Ok(brief);
    }
    let Some(brief) = brief else {
        return Ok(None);
    };
    let reviewed = reviewed_commit(state, pool, ticket_id).await?;
    if crate::services::reviewer_brief::brief_matches_reviewed_commit(
        &brief.commit_sha,
        reviewed.as_deref(),
    ) {
        Ok(Some(brief))
    } else {
        Ok(None)
    }
}

async fn assign_agent(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(ticket_id): Path<Id>,
    Json(body): Json<AssignAgentBody>,
) -> Result<Json<TicketResponse>, StatusCode> {
    let pool = pool_from_state(&state)?;
    let ticket_svc = TicketService::new(pool);
    ticket_svc
        .assign_agent(ticket_id, body.agent_id)
        .await
        .map_err(map_error)?;
    let mut ticket = ticket_svc
        .clear_pending_recommendation(ticket_id)
        .await
        .map_err(map_error)?;

    if state.config.workflow.auto_start_runs
        && ticket.ticket.assignee_agent_id.is_some()
        && ticket.ticket.repo_id.is_some()
        && ticket.ticket.status != TicketStatus::Done
    {
        if let Ok(run) = RunService::new(pool).start_run(ticket_id).await {
            ticket = ticket_svc.get(ticket_id).await.map_err(map_error)?;
            crate::events::publish_ticket_updated(&state.event_bus, &ticket);
            crate::events::publish_run_active(&state.event_bus, &run);
        }
    }

    let planner = load_suggested_planner(pool).await?;
    Ok(Json(respond_with_suggestion(ticket, planner.as_ref())))
}

async fn run_agent(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(ticket_id): Path<Id>,
    body: axum::body::Bytes,
) -> Result<(StatusCode, Json<SingleRunResponse>), RunAgentError> {
    let pool = pool_from_state(&state).map_err(RunAgentError::Status)?;
    let force = if body.is_empty() {
        false
    } else {
        serde_json::from_slice::<RunAgentBody>(&body)
            .map(|b| b.force)
            .map_err(|_| {
                RunAgentError::Message(StatusCode::BAD_REQUEST, "invalid request body".into())
            })?
    };
    let ticket = TicketService::new(pool)
        .get(ticket_id)
        .await
        .map_err(map_ticket_error_response)?;
    TicketService::ensure_not_archived(&ticket.ticket).map_err(map_ticket_error_response)?;
    if ticket.split_parent {
        return Err(RunAgentError::Message(
            StatusCode::BAD_REQUEST,
            crate::copy::plan::UMBRELLA_NO_WORK.into(),
        ));
    }

    if let Some(agent_id) = ticket.ticket.assignee_agent_id {
        let agent = AgentService::new(pool)
            .get(agent_id)
            .await
            .map_err(|err| match err {
                AgentError::AgentNotFound => RunAgentError::Status(StatusCode::NOT_FOUND),
                other => {
                    tracing::warn!(error = %other, "load assignee for run failed");
                    RunAgentError::Status(StatusCode::INTERNAL_SERVER_ERROR)
                }
            })?;
        let mut registry = state
            .connectors
            .registry_for(&agent.connector, crate::connectors_runtime::READINESS_WAIT)
            .await;
        if !registry.has(&agent.connector)
            && !state.connectors.explicitly_off(&agent.connector)
            && coppice_connectors::get(&agent.connector).is_some()
        {
            // Terminal re-login (or install) does not need a Coppice restart:
            // re-probe, then sync Automatic readiness before refusing.
            let _ = state
                .connector_probes
                .refresh(&state.connectors.config(), &agent.connector)
                .await;
            state.connectors.sync_readiness(
                crate::services::connector_probe_service::automatic_on_connector_ids(
                    &state.connector_probes,
                ),
            );
            registry = state.connectors.registry();
        }
        let readiness = state
            .connector_probes
            .get(&agent.connector)
            .map(|cached| cached.readiness);
        let explicitly_off = state.connectors.explicitly_off(&agent.connector);
        if !registry.has(&agent.connector) {
            return Err(RunAgentError::Message(
                StatusCode::BAD_REQUEST,
                missing_connector_detail(&agent.connector, explicitly_off, readiness),
            ));
        }
        let mut health = state.agent_health.get(agent_id);
        if health.status == AgentHealthStatus::MissingConfig {
            // Saved before the registry last changed, perhaps; check again.
            let (status, detail) = crate::services::agent_health::evaluate_agent_health(
                &agent,
                &registry,
                explicitly_off,
                readiness,
            )
            .await;
            state.agent_health.set(agent_id, status, detail);
            health = state.agent_health.get(agent_id);
        }
        if health.status == AgentHealthStatus::MissingConfig {
            return Err(RunAgentError::Message(
                StatusCode::BAD_REQUEST,
                health
                    .detail
                    .unwrap_or_else(|| "Agent connector is not configured".into()),
            ));
        }
    }

    let service = RunService::new(pool);
    let run = service
        .start_run_with_options(
            ticket_id,
            crate::services::run_service::StartRunOptions {
                force,
                ..Default::default()
            },
        )
        .await
        .map_err(map_run_error_response)?;
    crate::events::publish_run_active(&state.event_bus, &run);
    if let Ok(updated) = TicketService::new(pool).get(ticket_id).await {
        if updated.ticket.status != ticket.ticket.status {
            crate::events::publish_ticket_updated(&state.event_bus, &updated);
        }
    }
    let connector = service
        .agent_connector_for_run(run.agent_id)
        .await
        .map_err(map_run_error_response)?;
    let response = load_single_run_response(&service, run, connector)
        .await
        .map_err(map_run_error_response)?;
    Ok((StatusCode::CREATED, Json(response)))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RestartResponse {
    pending: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    run_id: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    changed_files: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    resume_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    other_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    confirm: Option<String>,
}

fn restart_response(
    choice: Option<crate::services::restart_service::RestartChoice>,
) -> RestartResponse {
    match choice {
        None => RestartResponse {
            pending: false,
            run_id: None,
            changed_files: None,
            resume_label: None,
            other_label: None,
            confirm: None,
        },
        Some(choice) => RestartResponse {
            pending: true,
            run_id: Some(choice.run_id),
            changed_files: Some(choice.changed_files),
            resume_label: Some(choice.resume_label.to_string()),
            other_label: Some(choice.other_label.to_string()),
            confirm: choice.confirm,
        },
    }
}

enum RestartApiError {
    Status(StatusCode),
    Message(StatusCode, String),
}

impl IntoResponse for RestartApiError {
    fn into_response(self) -> Response {
        match self {
            RestartApiError::Status(code) => code.into_response(),
            RestartApiError::Message(code, message) => {
                (code, Json(ApiMessageResponse { message })).into_response()
            }
        }
    }
}

fn map_restart_error(err: RestartError) -> RestartApiError {
    match err {
        RestartError::NothingPending => {
            RestartApiError::Message(StatusCode::NOT_FOUND, ERROR_NONE.to_string())
        }
        RestartError::UseDiscard => {
            RestartApiError::Message(StatusCode::BAD_REQUEST, ERROR_USE_DISCARD.to_string())
        }
        RestartError::UseCancel => {
            RestartApiError::Message(StatusCode::BAD_REQUEST, ERROR_USE_CANCEL.to_string())
        }
        RestartError::Git(detail) => {
            tracing::warn!(error = %detail, "restart worktree action failed");
            RestartApiError::Message(StatusCode::INTERNAL_SERVER_ERROR, git_error(&detail))
        }
        RestartError::Run(RunError::ActiveRunExists)
        | RestartError::Ticket(TicketError::ActiveRunExists)
        | RestartError::Ticket(TicketError::Archived)
        | RestartError::Ticket(TicketError::BranchNameLocked)
        | RestartError::Ticket(TicketError::AlreadyAccepted) => {
            RestartApiError::Status(StatusCode::CONFLICT)
        }
        RestartError::Run(RunError::NotFound)
        | RestartError::Ticket(TicketError::TicketNotFound)
        | RestartError::Ticket(TicketError::BoardNotFound) => {
            RestartApiError::Message(StatusCode::NOT_FOUND, ERROR_NONE.to_string())
        }
        RestartError::Run(RunError::Validation(message))
        | RestartError::Ticket(TicketError::Validation(message)) => {
            // Status-write backstops. The sentences stay off the client.
            if message == "ticket is not waiting after a restart"
                || message == "accepted work is not resumed"
            {
                RestartApiError::Message(StatusCode::NOT_FOUND, ERROR_NONE.to_string())
            } else {
                RestartApiError::Message(StatusCode::BAD_REQUEST, message)
            }
        }
        RestartError::Ticket(
            TicketError::InvalidStatus
            | TicketError::InvalidSubstatus
            | TicketError::InvalidPriority,
        ) => RestartApiError::Status(StatusCode::BAD_REQUEST),
        RestartError::Ticket(TicketError::Database(err))
        | RestartError::Run(RunError::Database(err))
        | RestartError::Database(err) => {
            tracing::warn!(error = %err, "restart action failed");
            RestartApiError::Status(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

async fn get_restart(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(ticket_id): Path<Id>,
) -> Result<Json<RestartResponse>, RestartApiError> {
    let pool = pool_from_state(&state).map_err(RestartApiError::Status)?;
    let choice = RestartService::new(pool)
        .open(ticket_id)
        .await
        .map_err(map_restart_error)?;
    Ok(Json(restart_response(choice)))
}

async fn resume_restart(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(ticket_id): Path<Id>,
) -> Result<Json<RestartResponse>, RestartApiError> {
    let pool = pool_from_state(&state).map_err(RestartApiError::Status)?;
    RestartService::new(pool)
        .resume(ticket_id)
        .await
        .map_err(map_restart_error)?;
    publish_ticket_state(&state, pool, ticket_id).await;
    Ok(Json(restart_response(None)))
}

async fn discard_restart(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(ticket_id): Path<Id>,
) -> Result<Json<RestartResponse>, RestartApiError> {
    let pool = pool_from_state(&state).map_err(RestartApiError::Status)?;
    RestartService::new(pool)
        .discard(ticket_id)
        .await
        .map_err(map_restart_error)?;
    publish_ticket_state(&state, pool, ticket_id).await;
    Ok(Json(restart_response(None)))
}

async fn cancel_restart(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(ticket_id): Path<Id>,
) -> Result<Json<RestartResponse>, RestartApiError> {
    let pool = pool_from_state(&state).map_err(RestartApiError::Status)?;
    RestartService::new(pool)
        .cancel(ticket_id)
        .await
        .map_err(map_restart_error)?;
    publish_ticket_state(&state, pool, ticket_id).await;
    Ok(Json(restart_response(None)))
}

async fn list_runs(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(ticket_id): Path<Id>,
) -> Result<Json<RunsListResponse>, StatusCode> {
    let pool = pool_from_state(&state)?;
    let service = RunService::new(pool);
    let runs = service
        .list_for_ticket(ticket_id)
        .await
        .map_err(map_run_error)?;
    Ok(Json(runs_list_response(runs)))
}

enum FinalApproveError {
    Status(StatusCode),
    Message(StatusCode, String),
}

impl IntoResponse for FinalApproveError {
    fn into_response(self) -> Response {
        match self {
            FinalApproveError::Status(code) => code.into_response(),
            FinalApproveError::Message(code, message) => {
                (code, Json(ApiMessageResponse { message })).into_response()
            }
        }
    }
}

impl From<TicketGitApiError> for FinalApproveError {
    fn from(err: TicketGitApiError) -> Self {
        match err {
            TicketGitApiError::Message(code, message) => FinalApproveError::Message(code, message),
            TicketGitApiError::AuthRequired => FinalApproveError::Message(
                StatusCode::UNAUTHORIZED,
                "Sign in to GitHub to continue.".into(),
            ),
            TicketGitApiError::Conflict(body) => {
                FinalApproveError::Message(StatusCode::BAD_REQUEST, body.message)
            }
        }
    }
}

async fn final_approve(
    State(state): State<Arc<AppState>>,
    AuthUser { user, .. }: AuthUser,
    Path(ticket_id): Path<Id>,
) -> Result<Json<TicketResponse>, FinalApproveError> {
    let pool = pool_from_state(&state).map_err(FinalApproveError::Status)?;
    let updated = AcceptService::new(&state, pool)
        .accept(ticket_id, Actor::User(user.id))
        .await
        .map_err(|err| match err {
            AcceptError::Ticket(err) => FinalApproveError::Status(map_error(err)),
            AcceptError::Conflict => FinalApproveError::Status(StatusCode::CONFLICT),
            AcceptError::Git(err) => map_ticket_git_error_response(err).into(),
            AcceptError::Review(_) | AcceptError::Comment(_) => {
                FinalApproveError::Status(StatusCode::INTERNAL_SERVER_ERROR)
            }
        })?;
    Ok(Json(ticket_to_response(updated)))
}

pub(super) async fn publish_ticket_state(state: &AppState, pool: &sqlx::PgPool, ticket_id: Id) {
    crate::events::publish_ticket_state(&state.event_bus, pool, ticket_id).await;
}

async fn publish_ticket_and_runs(
    state: &AppState,
    pool: &sqlx::PgPool,
    ticket: &crate::services::ticket_service::TicketWithDisplay,
) {
    crate::events::publish_ticket_and_runs(&state.event_bus, pool, ticket).await;
}

async fn ticket_git_info(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(ticket_id): Path<Id>,
) -> Result<Json<TicketGitInfo>, TicketGitApiError> {
    let pool = pool_from_state(&state)
        .map_err(|code| TicketGitApiError::Message(code, "Database unavailable.".into()))?;
    if let Err(err) = GitStateService::new(&state, pool).recheck(ticket_id).await {
        tracing::warn!(%ticket_id, error = %err, "git state recheck failed");
    }
    let info = ticket_git_service(&state, pool)
        .git_info(ticket_id)
        .await
        .map_err(map_ticket_git_error_response)?;
    Ok(Json(info))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MergeBranchBody {
    base_branch: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MergeBranchResponse {
    merge: crate::services::ticket_git_service::MergeBranchResult,
}

async fn merge_ticket_branch(
    State(state): State<Arc<AppState>>,
    AuthUser { user, .. }: AuthUser,
    Path(ticket_id): Path<Id>,
    Json(body): Json<MergeBranchBody>,
) -> Result<Json<MergeBranchResponse>, TicketGitApiError> {
    let pool = pool_from_state(&state)
        .map_err(|code| TicketGitApiError::Message(code, "Database unavailable.".into()))?;
    match TicketMergeFlow::new(&state, pool)
        .merge(ticket_id, body.base_branch.trim(), Actor::User(user.id))
        .await
    {
        Ok(merge) => Ok(Json(MergeBranchResponse { merge })),
        Err(err) => Err(git_failure_response(&state, pool, ticket_id, err).await),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RebaseBranchBody {
    #[serde(default)]
    base_branch: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RebaseBranchResponse {
    rebase: crate::services::ticket_git_service::RebaseBranchResult,
}

async fn rebase_ticket_branch(
    State(state): State<Arc<AppState>>,
    AuthUser { user, .. }: AuthUser,
    Path(ticket_id): Path<Id>,
    Json(body): Json<RebaseBranchBody>,
) -> Result<Json<RebaseBranchResponse>, TicketGitApiError> {
    let pool = pool_from_state(&state)
        .map_err(|code| TicketGitApiError::Message(code, "Database unavailable.".into()))?;
    let base = body
        .base_branch
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let rebase = ticket_git_service(&state, pool)
        .rebase_ticket_branch(ticket_id, base)
        .await;
    publish_ticket_state(&state, pool, ticket_id).await;
    let rebase = match rebase {
        Ok(rebase) => rebase,
        Err(err) => return Err(git_failure_response(&state, pool, ticket_id, err).await),
    };

    let short_sha = rebase.head_sha.get(..7).unwrap_or(&rebase.head_sha);
    let comment_body = format!(
        "**Rebase:** {} (`{short_sha}` onto `{}`)",
        rebase.message, rebase.onto_ref
    );
    create_git_action_comment(pool, &state, ticket_id, user.id, &comment_body)
        .await
        .map_err(|code| {
            TicketGitApiError::Message(code, "Unable to record rebase comment.".into())
        })?;

    Ok(Json(RebaseBranchResponse { rebase }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ResolveConflictBody {
    base_branch: String,
    #[serde(default)]
    files: Vec<String>,
    /// `operation` from the conflict offer. Only a merge conflict reopens a
    /// Done ticket; a missing value is treated as a rebase.
    #[serde(default)]
    operation: Option<String>,
    /// Agent shown in the picker. Missing uses the server preselection rule.
    #[serde(default)]
    agent_id: Option<Id>,
}

enum ResolveConflictApiError {
    Status(StatusCode),
    Message(StatusCode, String),
}

impl IntoResponse for ResolveConflictApiError {
    fn into_response(self) -> Response {
        match self {
            ResolveConflictApiError::Status(code) => code.into_response(),
            ResolveConflictApiError::Message(code, message) => {
                (code, Json(ApiMessageResponse { message })).into_response()
            }
        }
    }
}

fn map_resolve_error(err: ConflictResolveError) -> ResolveConflictApiError {
    match err {
        ConflictResolveError::NoEligibleAgent => ResolveConflictApiError::Message(
            StatusCode::BAD_REQUEST,
            conflict_resolve::no_eligible_agent_message().to_string(),
        ),
        ConflictResolveError::AgentNotEligible => ResolveConflictApiError::Message(
            StatusCode::BAD_REQUEST,
            conflict_resolve::agent_not_eligible_message().to_string(),
        ),
        ConflictResolveError::ConnectorNotReady { assignee } => ResolveConflictApiError::Message(
            StatusCode::BAD_REQUEST,
            crate::copy::conflict::connector_not_ready_reason(&assignee),
        ),
        ConflictResolveError::OtherAgentActive { name } => ResolveConflictApiError::Message(
            StatusCode::CONFLICT,
            conflict_resolve::other_agent_active_message(&name),
        ),
        ConflictResolveError::InvalidBranch => ResolveConflictApiError::Message(
            StatusCode::BAD_REQUEST,
            "Invalid base branch name.".into(),
        ),
        ConflictResolveError::InvalidFiles => ResolveConflictApiError::Message(
            StatusCode::BAD_REQUEST,
            conflict_resolve::invalid_file_list_message().to_string(),
        ),
        ConflictResolveError::Agent(err) => match err {
            AgentError::AgentNotFound => ResolveConflictApiError::Message(
                StatusCode::BAD_REQUEST,
                conflict_resolve::agent_not_eligible_message().to_string(),
            ),
            other => {
                tracing::error!(error = %other, "resolve conflict agent lookup failed");
                ResolveConflictApiError::Status(StatusCode::INTERNAL_SERVER_ERROR)
            }
        },
        ConflictResolveError::Ticket(err) => match err {
            TicketError::TicketNotFound => ResolveConflictApiError::Status(StatusCode::NOT_FOUND),
            TicketError::Archived => ResolveConflictApiError::Message(
                StatusCode::CONFLICT,
                "ticket is archived; unarchive before continuing".into(),
            ),
            TicketError::Validation(message) => {
                ResolveConflictApiError::Message(StatusCode::BAD_REQUEST, message)
            }
            other => {
                tracing::error!(error = %other, "resolve conflict failed");
                ResolveConflictApiError::Status(StatusCode::INTERNAL_SERVER_ERROR)
            }
        },
        ConflictResolveError::Run(err) => match map_run_error_response(err) {
            RunAgentError::Status(code) => ResolveConflictApiError::Status(code),
            RunAgentError::Message(code, message) => {
                ResolveConflictApiError::Message(code, message)
            }
        },
        ConflictResolveError::Comment(err) => {
            tracing::error!(error = %err, "resolve conflict comment failed");
            ResolveConflictApiError::Status(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

async fn resolve_ticket_conflict(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(ticket_id): Path<Id>,
    Json(body): Json<ResolveConflictBody>,
) -> Result<Json<SingleRunResponse>, ResolveConflictApiError> {
    let pool = pool_from_state(&state).map_err(ResolveConflictApiError::Status)?;
    let ready = |connector: &str| connector_is_ready(&state, connector);
    let kind = match body.operation.as_deref() {
        Some("merge") => GitConflictKind::Merge,
        _ => GitConflictKind::Rebase,
    };
    let outcome = conflict_resolve::start_resolve(
        pool,
        ticket_id,
        kind,
        &body.base_branch,
        &body.files,
        body.agent_id,
        &ready,
    )
    .await
    .map_err(map_resolve_error)?;
    crate::events::publish_run_active(&state.event_bus, &outcome.run);

    if let Some(comment_id) = outcome.new_comment_id {
        state.event_bus.publish(AppEvent::CommentCreated {
            comment_id,
            ticket_id,
            author_type: "system".into(),
        });
    }
    if outcome.reopened {
        publish_ticket_state(&state, pool, ticket_id).await;
    }

    let service = RunService::new(pool);
    let connector = service
        .agent_connector_for_run(outcome.run.agent_id)
        .await
        .map_err(|err| match map_run_error_response(err) {
            RunAgentError::Status(code) => ResolveConflictApiError::Status(code),
            RunAgentError::Message(code, message) => {
                ResolveConflictApiError::Message(code, message)
            }
        })?;
    let response = load_single_run_response(&service, outcome.run, connector)
        .await
        .map_err(|err| match map_run_error_response(err) {
            RunAgentError::Status(code) => ResolveConflictApiError::Status(code),
            RunAgentError::Message(code, message) => {
                ResolveConflictApiError::Message(code, message)
            }
        })?;
    Ok(Json(response))
}

async fn remove_ticket_worktree(
    State(state): State<Arc<AppState>>,
    AuthUser { user, .. }: AuthUser,
    Path(ticket_id): Path<Id>,
) -> Result<Json<TicketGitInfo>, TicketGitApiError> {
    let pool = pool_from_state(&state)
        .map_err(|code| TicketGitApiError::Message(code, "Database unavailable.".into()))?;
    let svc = ticket_git_service(&state, pool);
    let info_before = svc
        .git_info(ticket_id)
        .await
        .map_err(map_ticket_git_error_response)?;
    svc.remove_worktree(ticket_id)
        .await
        .map_err(map_ticket_git_error_response)?;
    if let Err(err) = GitStateService::new(&state, pool).recheck(ticket_id).await {
        tracing::warn!(%ticket_id, error = %err, "git state recheck failed");
    }

    let comment_body = format!("**Worktree removed:** `{}`", info_before.worktree_path);
    create_git_action_comment(pool, &state, ticket_id, user.id, &comment_body)
        .await
        .map_err(|code| {
            TicketGitApiError::Message(code, "Unable to record worktree removal comment.".into())
        })?;

    let info = svc
        .git_info(ticket_id)
        .await
        .map_err(map_ticket_git_error_response)?;
    Ok(Json(info))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreatePrBody {
    title: Option<String>,
    body: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PushBranchResponse {
    push: crate::services::ticket_git_service::PushBranchResult,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CreatePrResponse {
    pull_request: crate::services::ticket_git_service::CreatePrResult,
}

async fn push_ticket_branch(
    State(state): State<Arc<AppState>>,
    AuthUser { user, .. }: AuthUser,
    Path(ticket_id): Path<Id>,
) -> Result<Json<PushBranchResponse>, TicketGitApiError> {
    let pool = pool_from_state(&state)
        .map_err(|code| TicketGitApiError::Message(code, "Database unavailable.".into()))?;
    let push = ticket_git_service(&state, pool)
        .push_branch(ticket_id)
        .await;
    publish_ticket_state(&state, pool, ticket_id).await;
    let push = push.map_err(map_ticket_git_error_response)?;

    let comment_body = format!(
        "**Push:** branch `{}` → `{}`",
        push.ticket_branch, push.remote
    );
    create_git_action_comment(pool, &state, ticket_id, user.id, &comment_body)
        .await
        .map_err(|code| {
            TicketGitApiError::Message(code, "Unable to record push comment.".into())
        })?;

    Ok(Json(PushBranchResponse { push }))
}

async fn create_ticket_pr(
    State(state): State<Arc<AppState>>,
    AuthUser { user, .. }: AuthUser,
    Path(ticket_id): Path<Id>,
    Json(body): Json<CreatePrBody>,
) -> Result<Json<CreatePrResponse>, TicketGitApiError> {
    let pool = pool_from_state(&state)
        .map_err(|code| TicketGitApiError::Message(code, "Database unavailable.".into()))?;
    let pull_request = ticket_git_service(&state, pool)
        .create_pr(ticket_id, body.title.as_deref(), body.body.as_deref())
        .await
        .map_err(map_ticket_git_error_response)?;

    let comment_body = format!(
        "**Pull request:** [#{}]({}) — {}",
        pull_request.number, pull_request.pr_url, pull_request.title
    );
    create_git_action_comment(pool, &state, ticket_id, user.id, &comment_body)
        .await
        .map_err(|code| TicketGitApiError::Message(code, "Unable to record PR comment.".into()))?;

    Ok(Json(CreatePrResponse { pull_request }))
}

async fn approve_splits(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(ticket_id): Path<Id>,
) -> Result<Json<Vec<TicketResponse>>, StatusCode> {
    let pool = pool_from_state(&state)?;
    let children = SplitService::new(pool, &state.config.workflow)
        .approve_splits(ticket_id)
        .await
        .map_err(map_split_error)?;

    let ticket_svc = TicketService::new(pool);
    let mut responses = Vec::with_capacity(children.len());
    for child in children {
        let enriched = ticket_svc.get(child.id).await.map_err(map_error)?;
        crate::events::publish_ticket_active_runs(&state.event_bus, pool, child.id).await;
        responses.push(ticket_to_response(enriched));
    }
    Ok(Json(responses))
}

async fn dismiss_splits(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(ticket_id): Path<Id>,
) -> Result<Json<TicketResponse>, StatusCode> {
    let pool = pool_from_state(&state)?;
    let parent = SplitService::new(pool, &state.config.workflow)
        .dismiss_splits(ticket_id)
        .await
        .map_err(map_split_error)?;
    Ok(Json(ticket_to_response(parent)))
}

async fn list_children(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(ticket_id): Path<Id>,
) -> Result<Json<Vec<TicketResponse>>, StatusCode> {
    let pool = pool_from_state(&state)?;
    let children = SplitService::new(pool, &state.config.workflow)
        .list_children(ticket_id)
        .await
        .map_err(map_split_error)?;
    Ok(Json(children.into_iter().map(ticket_to_response).collect()))
}

async fn resolve_blocker(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(ticket_id): Path<Id>,
) -> Result<Json<TicketResponse>, StatusCode> {
    let pool = pool_from_state(&state)?;
    let ticket_svc = TicketService::new(pool);
    let ticket = ticket_svc.get(ticket_id).await.map_err(map_error)?;

    if matches!(
        ticket.ticket.substatus,
        Some(
            Substatus::BlockedByMissingCapability
                | Substatus::BlockedByMissingSecret
                | Substatus::BlockedByPermission
        )
    ) {
        return Err(StatusCode::BAD_REQUEST);
    }

    let updated = ticket_svc
        .update_status(ticket_id, ticket.ticket.status, Some(None), Some(None))
        .await
        .map_err(map_error)?;
    Ok(Json(ticket_to_response(updated)))
}
