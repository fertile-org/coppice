use crate::domain::substatus::{
    build_substatus_display, validate_status_substatus_combo, Substatus, SubstatusDisplay,
    TicketStatus,
};
use crate::domain::ticket::{
    priority_from_str, priority_to_str, status_from_str, status_to_str, substatus_from_str,
    substatus_to_str, Ticket, TicketPriority,
};
use crate::domain::workflow::{PendingRecommendation, PendingSplitRecommendation};
use crate::domain::Id;
use crate::knowledge::fts::build_tsquery;
use crate::services::human_review_service::{HumanReview, HumanReviewService};
use crate::services::review_capacity::ReviewCapacityService;
use crate::services::workflow_service::{PlanEntry, WorkflowService};
use serde_json::Value;
use sqlx::{PgPool, Postgres, Row, Transaction};
use std::collections::HashSet;
use time::OffsetDateTime;
pub struct TicketService<'a> {
    pool: &'a PgPool,
}

/// Reviewed SHA and evidence captured before the accept transaction begins.
pub struct PendingAcceptance {
    pub accepted_by: Option<Id>,
    pub head_sha: String,
    pub comment_ids: Vec<Id>,
    pub run_ids: Vec<Id>,
}

enum StatusWrite {
    Direct {
        /// Bypass unmet dependency wait (posts a system warning).
        force: bool,
    },
    /// Clear the blocked substatus after a crash so a run can start again.
    /// Requires an open restart decision; skips the plan gate.
    RestartResume,
}

#[derive(Debug, Default)]
pub struct TicketFilters {
    pub status: Option<TicketStatus>,
    pub assignee_agent_id: Option<Id>,
    pub include_archived: bool,
}

/// Where a text search hit came from. Title beats description, which beats
/// the best-ranked plan or comment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TicketMatchSource {
    Title,
    Description,
    Plan,
    Comment,
    RunSummary,
}

impl TicketMatchSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Description => "description",
            Self::Plan => "plan",
            Self::Comment => "comment",
            Self::RunSummary => "run_summary",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "title" => Some(Self::Title),
            "description" => Some(Self::Description),
            "plan" => Some(Self::Plan),
            "comment" => Some(Self::Comment),
            "run_summary" => Some(Self::RunSummary),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TicketSearchHit {
    pub ticket: Ticket,
    pub matched_in: Option<TicketMatchSource>,
    pub snippet: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum TicketError {
    #[error("ticket not found")]
    TicketNotFound,
    #[error("board not found")]
    BoardNotFound,
    #[error("invalid status")]
    InvalidStatus,
    #[error("invalid substatus")]
    InvalidSubstatus,
    #[error("invalid priority")]
    InvalidPriority,
    #[error("an active run already exists for this ticket")]
    ActiveRunExists,
    #[error("ticket is archived; unarchive before continuing")]
    Archived,
    #[error("ticket branch name is locked after the first worktree run")]
    BranchNameLocked,
    #[error("validation error: {0}")]
    Validation(String),
    /// The ticket was not waiting for final review, or another accept won.
    #[error("already accepted")]
    AlreadyAccepted,
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

/// A sign-in note that already ended. A later status change can clear it.
fn terminal_sign_in_note(metadata: &Option<serde_json::Value>) -> bool {
    matches!(
        metadata
            .as_ref()
            .and_then(|value| value.get("kind"))
            .and_then(|value| value.as_str()),
        Some(
            crate::domain::browser_sign_in::CANCELLED_KIND
                | crate::domain::browser_sign_in::EXPIRED_KIND
                | crate::domain::browser_sign_in::FAILED_KIND
        )
    )
}

/// The approved plan is the newest ticket_plans row, written for the ticket's
/// current content. Same rule as [`TicketService::approved_plan_is_current`].
fn plan_is_current(
    ticket: &Ticket,
    latest_plan_id: Option<Id>,
    latest_plan_version: Option<i32>,
) -> bool {
    match (
        ticket.approved_plan_id,
        ticket.approved_plan_content_version,
    ) {
        (Some(approved_id), Some(approved_version)) => {
            approved_version == ticket.content_version
                && latest_plan_id == Some(approved_id)
                && latest_plan_version == Some(ticket.content_version)
        }
        _ => false,
    }
}

fn plan_error(err: crate::services::planning_service::PlanError) -> TicketError {
    match err {
        crate::services::planning_service::PlanError::Database(err) => TicketError::Database(err),
        crate::services::planning_service::PlanError::Validation(message) => {
            TicketError::Validation(message)
        }
    }
}

/// Columns returned by aliased ticket list queries (keep in sync with `row_to_ticket`).
const TICKET_COLUMNS_ALIASED: &str = r#"
                t.id, t.board_id, t.repo_id, t.title, t.description,
                t.status, t.substatus, t.substatus_metadata, t.priority,
                t.assignee_agent_id, t.owner_user_id, t.branch_name,
                t.pending_assign_recommendation, t.parent_ticket_id,
                t.pending_split_recommendation, t.clarification_round,
                t.skip_planning, t.skip_human_review, t.auto_merge, t.content_version,
                t.approved_plan_id, t.approved_plan_content_version,
                t.created_by, t.created_by_id, t.created_at, t.updated_at, t.archived_at,
                t.attachment_ids
"#;

pub struct TicketWithDisplay {
    pub ticket: Ticket,
    pub substatus_display: Option<SubstatusDisplay>,
    pub last_activity_at: OffsetDateTime,
    pub has_active_run: bool,
    pub human_review: Option<HumanReview>,
    /// True when the current content version has an approved plan.
    pub plan_approved: bool,
    /// Status of the newest `plan_ticket` run, when one exists.
    pub latest_plan_run_status: Option<String>,
    /// The planner's question round, when it asked one.
    pub plan_questions: Option<crate::services::planning_service::PlanQuestionsState>,
    /// In Plan Review: a plan comment exists to approve. False elsewhere.
    pub has_plan: bool,
    /// Split into sub-tickets at Plan Review; gets no implementation run.
    pub split_parent: bool,
    /// Every sub-ticket is Done and merged, so Verify parent ticket can run.
    pub verify_available: bool,
}

impl<'a> TicketService<'a> {
    pub fn new(pool: &'a PgPool) -> Self {
        Self { pool }
    }

    pub async fn list_by_board(
        &self,
        board_id: Id,
        filters: &TicketFilters,
    ) -> Result<Vec<TicketWithDisplay>, TicketError> {
        self.ensure_board_exists(board_id).await?;

        let mut query = format!(
            r#"
            SELECT
                {TICKET_COLUMNS_ALIASED}
            FROM tickets t
            WHERE t.board_id = $1
            "#,
        );
        let mut bind_index = 2;

        if !filters.include_archived {
            query.push_str(" AND t.archived_at IS NULL");
        }
        if filters.status.is_some() {
            query.push_str(&format!(" AND t.status = ${bind_index}"));
            bind_index += 1;
        }
        if filters.assignee_agent_id.is_some() {
            query.push_str(&format!(" AND t.assignee_agent_id = ${bind_index}"));
        }
        query.push_str(" ORDER BY t.created_at ASC");

        let mut q = sqlx::query(&query).bind(board_id);
        if let Some(status) = filters.status {
            q = q.bind(status_to_str(status));
        }
        if let Some(agent_id) = filters.assignee_agent_id {
            q = q.bind(agent_id);
        }

        let rows = q.fetch_all(self.pool).await?;
        let active_ticket_ids = self.active_ticket_ids_for_board(board_id).await?;
        let active: std::collections::HashSet<Id> = active_ticket_ids.into_iter().collect();
        self.enrich_many(rows.iter().map(row_to_ticket).collect(), &active)
            .await
    }

    /// Newest activity first. No text query lists tickets and leaves `matched_in`
    /// and `snippet` empty. A query matches title and description with `ILIKE`,
    /// and every plan revision plus comment bodies (except `system_event`) with
    /// full text. One row per ticket. Archived tickets are included only when
    /// `include_archived` is set. Done tickets are included either way.
    /// `board_id: None` searches every board.
    pub async fn search(
        &self,
        board_id: Option<Id>,
        query: Option<&str>,
        status: Option<TicketStatus>,
        limit: i64,
        include_archived: bool,
    ) -> Result<Vec<TicketSearchHit>, TicketError> {
        let Some(text) = query.map(str::trim).filter(|q| !q.is_empty()) else {
            return self
                .search_list(board_id, status, limit, include_archived)
                .await;
        };
        self.search_text(board_id, text, status, limit, include_archived)
            .await
    }

    async fn search_list(
        &self,
        board_id: Option<Id>,
        status: Option<TicketStatus>,
        limit: i64,
        include_archived: bool,
    ) -> Result<Vec<TicketSearchHit>, TicketError> {
        let sql = format!(
            r#"
            SELECT
                {TICKET_COLUMNS_ALIASED},
                NULL::text AS matched_in,
                NULL::text AS snippet
            FROM tickets t
            WHERE ($1::bool OR t.archived_at IS NULL)
              AND ($2::varchar IS NULL OR t.board_id = $2)
              AND ($3::text IS NULL OR t.status = $3)
            ORDER BY t.updated_at DESC, t.id
            LIMIT $4
            "#,
        );
        let rows = sqlx::query(&sql)
            .bind(include_archived)
            .bind(board_id)
            .bind(status.map(status_to_str))
            .bind(limit)
            .fetch_all(self.pool)
            .await?;
        rows.iter().map(search_hit_from_row).collect()
    }

    async fn search_text(
        &self,
        board_id: Option<Id>,
        text: &str,
        status: Option<TicketStatus>,
        limit: i64,
        include_archived: bool,
    ) -> Result<Vec<TicketSearchHit>, TicketError> {
        let pattern = ilike_pattern(text);
        // None when the query is only wildcards or stopwords: ILIKE still runs.
        let tsquery = build_tsquery("", text);
        let sql = format!(
            r#"
            WITH query AS (
                SELECT CASE
                    WHEN $3::text IS NULL THEN NULL::tsquery
                    ELSE to_tsquery('simple'::regconfig, coppice_unaccent($3))
                         || to_tsquery('english'::regconfig, coppice_unaccent($3))
                END AS q
            ),
            title_hits AS (
                SELECT t.id AS ticket_id, 'title'::text AS matched_in,
                       NULL::varchar AS source_id, 3 AS prec, 0::real AS rank
                FROM tickets t
                WHERE ($5::bool OR t.archived_at IS NULL)
                  AND ($1::varchar IS NULL OR t.board_id = $1)
                  AND ($4::text IS NULL OR t.status = $4)
                  AND t.title ILIKE $2
            ),
            description_hits AS (
                SELECT t.id AS ticket_id, 'description'::text AS matched_in,
                       NULL::varchar AS source_id, 2 AS prec, 0::real AS rank
                FROM tickets t
                WHERE ($5::bool OR t.archived_at IS NULL)
                  AND ($1::varchar IS NULL OR t.board_id = $1)
                  AND ($4::text IS NULL OR t.status = $4)
                  AND t.description ILIKE $2
            ),
            plan_hits AS (
                SELECT DISTINCT ON (plan.ticket_id)
                    plan.ticket_id AS ticket_id,
                    'plan'::text AS matched_in,
                    plan.id AS source_id,
                    1 AS prec,
                    ts_rank_cd(plan.search_vector, query.q) AS rank
                FROM ticket_plans plan
                JOIN tickets t ON t.id = plan.ticket_id
                CROSS JOIN query
                WHERE query.q IS NOT NULL
                  AND plan.search_vector @@ query.q
                  AND ($5::bool OR t.archived_at IS NULL)
                  AND ($1::varchar IS NULL OR t.board_id = $1)
                  AND ($4::text IS NULL OR t.status = $4)
                ORDER BY plan.ticket_id, rank DESC, plan.revision DESC, plan.id
            ),
            comment_hits AS (
                SELECT DISTINCT ON (c.ticket_id)
                    c.ticket_id AS ticket_id,
                    CASE
                        WHEN c.intent IN ('implementation_done', 'blocked') THEN 'run_summary'
                        ELSE 'comment'
                    END AS matched_in,
                    c.id AS source_id,
                    1 AS prec,
                    ts_rank_cd(c.search_vector, query.q) AS rank
                FROM ticket_comments c
                JOIN tickets t ON t.id = c.ticket_id
                CROSS JOIN query
                WHERE query.q IS NOT NULL
                  AND c.intent <> 'system_event'
                  AND c.search_vector @@ query.q
                  AND ($5::bool OR t.archived_at IS NULL)
                  AND ($1::varchar IS NULL OR t.board_id = $1)
                  AND ($4::text IS NULL OR t.status = $4)
                ORDER BY c.ticket_id, rank DESC, c.created_at DESC, c.id
            ),
            best AS (
                SELECT DISTINCT ON (ticket_id) ticket_id, matched_in, source_id
                FROM (
                    SELECT ticket_id, matched_in, source_id, prec, rank FROM title_hits
                    UNION ALL
                    SELECT ticket_id, matched_in, source_id, prec, rank FROM description_hits
                    UNION ALL
                    SELECT ticket_id, matched_in, source_id, prec, rank FROM plan_hits
                    UNION ALL
                    SELECT ticket_id, matched_in, source_id, prec, rank FROM comment_hits
                ) hits
                ORDER BY ticket_id, prec DESC, rank DESC, matched_in
            ),
            -- Headlines run only for the rows that survive the limit.
            limited AS MATERIALIZED (
                SELECT
                    {TICKET_COLUMNS_ALIASED},
                    best.matched_in,
                    best.source_id
                FROM best
                JOIN tickets t ON t.id = best.ticket_id
                ORDER BY t.updated_at DESC, t.id
                LIMIT $6
            )
            SELECT l.*,
                CASE
                    WHEN l.matched_in = 'title' THEN l.title
                    WHEN l.matched_in = 'description' THEN l.description
                    WHEN l.matched_in = 'plan' THEN (
                        SELECT ts_headline(
                            'simple'::regconfig,
                            plan.body,
                            query.q,
                            'MaxFragments=1, MaxWords=24, MinWords=1'
                        )
                        FROM ticket_plans plan
                        CROSS JOIN query
                        WHERE plan.id = l.source_id AND query.q IS NOT NULL
                    )
                    WHEN l.source_id IS NOT NULL THEN (
                        SELECT ts_headline(
                            'simple'::regconfig,
                            comment.body,
                            query.q,
                            'MaxFragments=1, MaxWords=24, MinWords=1'
                        )
                        FROM ticket_comments comment
                        CROSS JOIN query
                        WHERE comment.id = l.source_id AND query.q IS NOT NULL
                    )
                    ELSE NULL
                END AS snippet
            FROM limited l
            ORDER BY l.updated_at DESC, l.id
            "#,
        );
        let rows = sqlx::query(&sql)
            .bind(board_id)
            .bind(pattern)
            .bind(tsquery)
            .bind(status.map(status_to_str))
            .bind(include_archived)
            .bind(limit)
            .fetch_all(self.pool)
            .await?;
        rows.iter().map(search_hit_from_row).collect()
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn create(
        &self,
        board_id: Id,
        title: &str,
        description: &str,
        repo_id: Option<Id>,
        priority: Option<TicketPriority>,
        created_by: &str,
        created_by_id: Id,
    ) -> Result<TicketWithDisplay, TicketError> {
        self.create_with_source(
            board_id,
            title,
            description,
            repo_id,
            priority,
            created_by,
            created_by_id,
            None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn create_with_source(
        &self,
        board_id: Id,
        title: &str,
        description: &str,
        repo_id: Option<Id>,
        priority: Option<TicketPriority>,
        created_by: &str,
        created_by_id: Id,
        source_chat_session_id: Option<Id>,
    ) -> Result<TicketWithDisplay, TicketError> {
        self.ensure_board_exists(board_id).await?;

        let repo_id = self
            .resolve_repo_id(board_id, repo_id, source_chat_session_id)
            .await?;

        let id = Id::new();
        let status = TicketStatus::Backlog;
        let priority_str = priority_to_str(priority_for_create(priority));

        let row = sqlx::query(
            r#"
            INSERT INTO tickets (
                id, board_id, repo_id, title, description, status, priority,
                created_by, created_by_id, source_chat_session_id
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
            RETURNING
                id, board_id, repo_id, title, description,
                status, substatus, substatus_metadata, priority,
                assignee_agent_id, owner_user_id, branch_name,
                pending_assign_recommendation, parent_ticket_id,
                pending_split_recommendation, clarification_round,
                skip_planning, skip_human_review, auto_merge, content_version,
                approved_plan_id, approved_plan_content_version,
                created_by, created_by_id, created_at, updated_at, archived_at, attachment_ids
            "#,
        )
        .bind(id)
        .bind(board_id)
        .bind(repo_id)
        .bind(title)
        .bind(description)
        .bind(status_to_str(status))
        .bind(priority_str)
        .bind(created_by)
        .bind(created_by_id)
        .bind(source_chat_session_id)
        .fetch_one(self.pool)
        .await?;

        self.enrich_row(&row).await
    }

    /// Insert a ticket inside an open transaction. Caller enriches after commit.
    #[allow(clippy::too_many_arguments)]
    pub async fn create_with_source_in_tx(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        board_id: Id,
        title: &str,
        description: &str,
        repo_id: Option<Id>,
        priority: Option<TicketPriority>,
        created_by: &str,
        created_by_id: Id,
        source_chat_session_id: Option<Id>,
    ) -> Result<Ticket, TicketError> {
        let repo_id = self
            .resolve_repo_id(board_id, repo_id, source_chat_session_id)
            .await?;
        let id = Id::new();
        let status = TicketStatus::Backlog;
        let priority_str = priority_to_str(priority_for_create(priority));
        let row = sqlx::query(
            r#"
            INSERT INTO tickets (
                id, board_id, repo_id, title, description, status, priority,
                created_by, created_by_id, source_chat_session_id
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
            RETURNING
                id, board_id, repo_id, title, description,
                status, substatus, substatus_metadata, priority,
                assignee_agent_id, owner_user_id, branch_name,
                pending_assign_recommendation, parent_ticket_id,
                pending_split_recommendation, clarification_round,
                skip_planning, skip_human_review, auto_merge, content_version,
                approved_plan_id, approved_plan_content_version,
                created_by, created_by_id, created_at, updated_at, archived_at, attachment_ids
            "#,
        )
        .bind(id)
        .bind(board_id)
        .bind(repo_id)
        .bind(title)
        .bind(description)
        .bind(status_to_str(status))
        .bind(priority_str)
        .bind(created_by)
        .bind(created_by_id)
        .bind(source_chat_session_id)
        .fetch_one(&mut **tx)
        .await?;
        Ok(row_to_ticket(&row))
    }

    pub async fn create_child(
        &self,
        parent: &Ticket,
        title: &str,
        description: &str,
        created_by_id: Id,
    ) -> Result<TicketWithDisplay, TicketError> {
        self.ensure_board_exists(parent.board_id).await?;
        let mut tx = self.pool.begin().await?;
        let ticket = self
            .create_child_in_tx(&mut tx, parent, title, description, created_by_id)
            .await?;
        tx.commit().await?;
        self.enrich_ticket(ticket, false).await
    }

    /// Insert a Backlog child inside an open transaction. No plan approval.
    pub async fn create_child_in_tx(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        parent: &Ticket,
        title: &str,
        description: &str,
        created_by_id: Id,
    ) -> Result<Ticket, TicketError> {
        let id = Id::new();
        let status = TicketStatus::Backlog;
        let priority_str = priority_to_str(priority_for_create(None));

        let row = sqlx::query(
            r#"
            INSERT INTO tickets (
                id, board_id, repo_id, title, description, status, priority,
                parent_ticket_id, skip_human_review, auto_merge,
                created_by, created_by_id
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
            RETURNING
                id, board_id, repo_id, title, description,
                status, substatus, substatus_metadata, priority,
                assignee_agent_id, owner_user_id, branch_name,
                pending_assign_recommendation, parent_ticket_id,
                pending_split_recommendation, clarification_round,
                skip_planning, skip_human_review, auto_merge, content_version,
                approved_plan_id, approved_plan_content_version,
                created_by, created_by_id, created_at, updated_at, archived_at, attachment_ids
            "#,
        )
        .bind(id)
        .bind(parent.board_id)
        .bind(parent.repo_id)
        .bind(title)
        .bind(description)
        .bind(status_to_str(status))
        .bind(priority_str)
        .bind(parent.id)
        .bind(parent.skip_human_review)
        .bind(parent.auto_merge)
        .bind("agent")
        .bind(created_by_id)
        .fetch_one(&mut **tx)
        .await?;

        Ok(row_to_ticket(&row))
    }

    pub async fn set_pending_split_recommendation(
        &self,
        ticket_id: Id,
        recommendation: PendingSplitRecommendation,
    ) -> Result<TicketWithDisplay, TicketError> {
        let value = serde_json::to_value(recommendation)
            .map_err(|e| TicketError::Validation(format!("pending split recommendation: {e}")))?;

        let row = sqlx::query(
            r#"
            UPDATE tickets
            SET pending_split_recommendation = $2, updated_at = now()
            WHERE id = $1
            RETURNING
                id, board_id, repo_id, title, description,
                status, substatus, substatus_metadata, priority,
                assignee_agent_id, owner_user_id, branch_name,
                pending_assign_recommendation, parent_ticket_id,
                pending_split_recommendation, clarification_round,
                skip_planning, skip_human_review, auto_merge, content_version,
                approved_plan_id, approved_plan_content_version,
                created_by, created_by_id, created_at, updated_at, archived_at, attachment_ids
            "#,
        )
        .bind(ticket_id)
        .bind(&value)
        .fetch_optional(self.pool)
        .await?
        .ok_or(TicketError::TicketNotFound)?;

        let ticket = row_to_ticket(&row);
        let has_active_run = self.ticket_has_active_run(ticket.id).await?;
        self.enrich_ticket(ticket, has_active_run).await
    }

    pub async fn get(&self, ticket_id: Id) -> Result<TicketWithDisplay, TicketError> {
        let row = sqlx::query(
            r#"
            SELECT
                id, board_id, repo_id, title, description,
                status, substatus, substatus_metadata, priority,
                assignee_agent_id, owner_user_id, branch_name,
                pending_assign_recommendation, parent_ticket_id,
                pending_split_recommendation, clarification_round,
                skip_planning, skip_human_review, auto_merge, content_version,
                approved_plan_id, approved_plan_content_version,
                created_by, created_by_id, created_at, updated_at, archived_at, attachment_ids
            FROM tickets
            WHERE id = $1
            "#,
        )
        .bind(ticket_id)
        .fetch_optional(self.pool)
        .await?
        .ok_or(TicketError::TicketNotFound)?;

        let ticket = row_to_ticket(&row);
        let has_active_run = self.ticket_has_active_run(ticket.id).await?;
        self.enrich_ticket(ticket, has_active_run).await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn update_fields(
        &self,
        ticket_id: Id,
        title: Option<&str>,
        description: Option<&str>,
        repo_id: Option<Option<Id>>,
        priority: Option<Option<TicketPriority>>,
        branch_name: Option<Option<&str>>,
        owner_user_id: Option<Option<Id>>,
        skip_planning: Option<bool>,
        human_edit: bool,
    ) -> Result<TicketWithDisplay, TicketError> {
        let current = self.get(ticket_id).await?;
        Self::ensure_not_archived(&current.ticket)?;
        let title = title.unwrap_or(&current.ticket.title);
        let description = description.unwrap_or(&current.ticket.description);
        let repo_id = match repo_id {
            Some(value) => value,
            None => current.ticket.repo_id,
        };
        let priority = match priority {
            Some(value) => value,
            None => current.ticket.priority,
        };
        let branch_name = match branch_name {
            Some(value) => {
                if current.ticket.branch_name.is_some()
                    || ticket_has_worktree_bearing_run(self.pool, ticket_id).await?
                {
                    return Err(TicketError::BranchNameLocked);
                }
                if let Some(name) = value {
                    if !crate::services::worktree_service::is_valid_branch_name(name) {
                        return Err(TicketError::Validation(
                            "branch name must be a valid git branch".into(),
                        ));
                    }
                }
                value.map(str::to_string)
            }
            None => current.ticket.branch_name.clone(),
        };
        let owner_user_id = match owner_user_id {
            Some(value) => value,
            None => current.ticket.owner_user_id,
        };
        let priority_str = priority.map(priority_to_str);
        let content_changed = human_edit
            && (*title != current.ticket.title || description != current.ticket.description);
        let version_delta: i32 = i32::from(content_changed);
        let skip_planning = skip_planning.unwrap_or(current.ticket.skip_planning);

        let row = sqlx::query(
            r#"
            UPDATE tickets
            SET
                title = $2,
                description = $3,
                repo_id = $4,
                priority = $5,
                branch_name = $6,
                owner_user_id = $7,
                content_version = content_version + $8,
                skip_planning = $9,
                updated_at = now()
            WHERE id = $1
            RETURNING
                id, board_id, repo_id, title, description,
                status, substatus, substatus_metadata, priority,
                assignee_agent_id, owner_user_id, branch_name,
                pending_assign_recommendation, parent_ticket_id,
                pending_split_recommendation, clarification_round,
                skip_planning, skip_human_review, auto_merge, content_version,
                approved_plan_id, approved_plan_content_version,
                created_by, created_by_id, created_at, updated_at, archived_at, attachment_ids
            "#,
        )
        .bind(ticket_id)
        .bind(title)
        .bind(description)
        .bind(repo_id)
        .bind(priority_str)
        .bind(&branch_name)
        .bind(owner_user_id)
        .bind(version_delta)
        .bind(skip_planning)
        .fetch_optional(self.pool)
        .await?
        .ok_or(TicketError::TicketNotFound)?;

        self.enrich_row(&row).await
    }

    /// Opt a ticket in or out of auto-accept after review. Not a content edit.
    pub async fn set_skip_human_review(
        &self,
        ticket_id: Id,
        skip_human_review: bool,
    ) -> Result<TicketWithDisplay, TicketError> {
        let current = self.get(ticket_id).await?;
        Self::ensure_not_archived(&current.ticket)?;
        let row = sqlx::query(
            r#"
            UPDATE tickets
            SET skip_human_review = $2, updated_at = now()
            WHERE id = $1
            RETURNING
                id, board_id, repo_id, title, description,
                status, substatus, substatus_metadata, priority,
                assignee_agent_id, owner_user_id, branch_name,
                pending_assign_recommendation, parent_ticket_id,
                pending_split_recommendation, clarification_round,
                skip_planning, skip_human_review, auto_merge, content_version,
                approved_plan_id, approved_plan_content_version,
                created_by, created_by_id, created_at, updated_at, archived_at, attachment_ids
            "#,
        )
        .bind(ticket_id)
        .bind(skip_human_review)
        .fetch_optional(self.pool)
        .await?
        .ok_or(TicketError::TicketNotFound)?;
        self.enrich_row(&row).await
    }

    /// Opt a ticket in or out of merge-after-accept. Needs a repository.
    pub async fn set_auto_merge(
        &self,
        ticket_id: Id,
        auto_merge: bool,
    ) -> Result<TicketWithDisplay, TicketError> {
        let current = self.get(ticket_id).await?;
        Self::ensure_not_archived(&current.ticket)?;
        if auto_merge && current.ticket.repo_id.is_none() {
            return Err(TicketError::Validation(
                "Auto merge needs a repository on the ticket.".into(),
            ));
        }
        let row = sqlx::query(
            r#"
            UPDATE tickets
            SET auto_merge = $2, updated_at = now()
            WHERE id = $1
            RETURNING
                id, board_id, repo_id, title, description,
                status, substatus, substatus_metadata, priority,
                assignee_agent_id, owner_user_id, branch_name,
                pending_assign_recommendation, parent_ticket_id,
                pending_split_recommendation, clarification_round,
                skip_planning, skip_human_review, auto_merge, content_version,
                approved_plan_id, approved_plan_content_version,
                created_by, created_by_id, created_at, updated_at, archived_at, attachment_ids
            "#,
        )
        .bind(ticket_id)
        .bind(auto_merge)
        .fetch_optional(self.pool)
        .await?
        .ok_or(TicketError::TicketNotFound)?;
        self.enrich_row(&row).await
    }

    pub async fn set_attachment_ids(
        &self,
        ticket_id: Id,
        attachment_ids: &[Id],
    ) -> Result<TicketWithDisplay, TicketError> {
        let current = self.get(ticket_id).await?;
        Self::ensure_not_archived(&current.ticket)?;
        let row = sqlx::query(
            r#"
            UPDATE tickets
            SET attachment_ids = $2, updated_at = now()
            WHERE id = $1
            RETURNING
                id, board_id, repo_id, title, description,
                status, substatus, substatus_metadata, priority,
                assignee_agent_id, owner_user_id, branch_name,
                pending_assign_recommendation, parent_ticket_id,
                pending_split_recommendation, clarification_round,
                skip_planning, skip_human_review, auto_merge, content_version,
                approved_plan_id, approved_plan_content_version,
                created_by, created_by_id, created_at, updated_at, archived_at, attachment_ids
            "#,
        )
        .bind(ticket_id)
        .bind(attachment_ids)
        .fetch_optional(self.pool)
        .await?
        .ok_or(TicketError::TicketNotFound)?;
        self.enrich_row(&row).await
    }

    pub async fn update_status(
        &self,
        ticket_id: Id,
        status: TicketStatus,
        substatus: Option<Option<Substatus>>,
        substatus_metadata: Option<Option<Value>>,
    ) -> Result<TicketWithDisplay, TicketError> {
        self.update_status_with_force(ticket_id, status, substatus, substatus_metadata, false)
            .await
    }

    pub async fn update_status_with_force(
        &self,
        ticket_id: Id,
        status: TicketStatus,
        substatus: Option<Option<Substatus>>,
        substatus_metadata: Option<Option<Value>>,
        force: bool,
    ) -> Result<TicketWithDisplay, TicketError> {
        self.write_status(
            ticket_id,
            status,
            substatus,
            substatus_metadata,
            StatusWrite::Direct { force },
        )
        .await
    }

    /// Clear the blocked substatus left by a crash so the run can resume.
    pub async fn clear_interrupted_block(
        &self,
        ticket_id: Id,
    ) -> Result<TicketWithDisplay, TicketError> {
        let current = self.get(ticket_id).await?;
        self.write_status(
            ticket_id,
            current.ticket.status,
            Some(None),
            Some(None),
            StatusWrite::RestartResume,
        )
        .await
    }

    /// Write the acceptance comment, the acceptance row, and Done in one
    /// transaction. Callers publish events only after this returns.
    /// `acceptance` is the reviewed SHA and the evidence read before BEGIN.
    pub async fn accept_to_done_with_comment(
        &self,
        ticket_id: Id,
        author_type: crate::domain::comment::AuthorType,
        author_id: Option<Id>,
        body: &str,
        acceptance: Option<PendingAcceptance>,
    ) -> Result<(TicketWithDisplay, Id), TicketError> {
        use crate::domain::comment::CommentIntent;

        let current = self.get(ticket_id).await?;
        Self::ensure_not_archived(&current.ticket)?;
        if WorkflowService::final_approve(current.ticket.status).is_err() {
            return Err(TicketError::AlreadyAccepted);
        }
        if let Some(msg) = validate_status_substatus_combo(TicketStatus::Done, None, &None) {
            return Err(TicketError::Validation(msg.to_string()));
        }
        crate::services::dependency_service::DependencyService::new(self.pool)
            .guard_status(ticket_id, TicketStatus::Done, false)
            .await?;

        let mut tx = self.pool.begin().await?;
        sqlx::query("SELECT id FROM tickets WHERE id = $1 FOR UPDATE")
            .bind(ticket_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(TicketError::TicketNotFound)?;
        let row = sqlx::query(
            r#"
            UPDATE tickets
            SET status = $2, substatus = NULL, substatus_metadata = NULL, updated_at = now()
            WHERE id = $1 AND status = $3
            RETURNING
                id, board_id, repo_id, title, description,
                status, substatus, substatus_metadata, priority,
                assignee_agent_id, owner_user_id, branch_name,
                pending_assign_recommendation, parent_ticket_id,
                pending_split_recommendation, clarification_round,
                skip_planning, skip_human_review, auto_merge, content_version,
                approved_plan_id, approved_plan_content_version,
                created_by, created_by_id, created_at, updated_at, archived_at, attachment_ids
            "#,
        )
        .bind(ticket_id)
        .bind(status_to_str(TicketStatus::Done))
        .bind(status_to_str(TicketStatus::WaitForFinalReview))
        .fetch_optional(&mut *tx)
        .await?;
        let Some(row) = row else {
            tx.rollback().await?;
            return Err(TicketError::AlreadyAccepted);
        };
        let comment = crate::services::comment_service::insert_comment(
            &mut *tx,
            ticket_id,
            author_type,
            author_id,
            body,
            CommentIntent::SystemEvent,
            &[],
            &[],
        )
        .await
        .map_err(|err| match err {
            crate::services::comment_service::CommentError::Database(err) => {
                TicketError::Database(err)
            }
            other => TicketError::Validation(other.to_string()),
        })?;
        if let Some(acceptance) = acceptance {
            crate::services::human_review_service::upsert_acceptance(
                &mut *tx,
                ticket_id,
                acceptance.accepted_by,
                &acceptance.head_sha,
                &acceptance.comment_ids,
                &acceptance.run_ids,
            )
            .await
            .map_err(|err| match err {
                crate::services::human_review_service::HumanReviewError::Database(err) => {
                    TicketError::Database(err)
                }
            })?;
        }
        tx.commit().await?;

        if let Err(err) = ReviewCapacityService::new(self.pool)
            .after_status_write(
                current.ticket.board_id,
                ticket_id,
                current.ticket.status,
                TicketStatus::Done,
            )
            .await
        {
            tracing::warn!(%ticket_id, error = %err, "review release after accept failed");
        }
        let ticket = self.enrich_row(&row).await?;
        Ok((ticket, comment.id))
    }

    async fn write_status(
        &self,
        ticket_id: Id,
        status: TicketStatus,
        substatus: Option<Option<Substatus>>,
        substatus_metadata: Option<Option<Value>>,
        write: StatusWrite,
    ) -> Result<TicketWithDisplay, TicketError> {
        let current = self.get(ticket_id).await?;
        Self::ensure_not_archived(&current.ticket)?;
        match write {
            StatusWrite::Direct { force } => {
                let plan = self.plan_entry(&current.ticket).await?;
                if let Some(msg) =
                    WorkflowService::direct_status_change_error(current.ticket.status, status, plan)
                {
                    return Err(TicketError::Validation(msg.to_string()));
                }
                if let Some(message) = ReviewCapacityService::new(self.pool)
                    .direct_status_block(ticket_id, current.ticket.status, status)
                    .await?
                {
                    return Err(TicketError::Validation(message));
                }
                crate::services::dependency_service::DependencyService::new(self.pool)
                    .guard_status(ticket_id, status, force)
                    .await?;
            }
            StatusWrite::RestartResume => {
                let pending: bool = sqlx::query_scalar(
                    r#"
                    SELECT EXISTS(
                        SELECT 1 FROM run_restart_decisions
                        WHERE ticket_id = $1 AND resolved_at IS NULL
                    )
                    "#,
                )
                .bind(ticket_id)
                .fetch_one(self.pool)
                .await?;
                if !pending {
                    return Err(TicketError::Validation(
                        "ticket is not waiting after a restart".into(),
                    ));
                }
                if status == TicketStatus::Done {
                    return Err(TicketError::Validation(
                        "accepted work is not resumed".into(),
                    ));
                }
            }
        }
        let substatus = match substatus {
            Some(value) => value,
            None => current.ticket.substatus,
        };
        let substatus_metadata = match substatus_metadata {
            Some(value) => value,
            None => current.ticket.substatus_metadata.clone(),
        };

        if let Some(msg) = validate_status_substatus_combo(status, substatus, &substatus_metadata) {
            return Err(TicketError::Validation(msg.to_string()));
        }

        let substatus_str = substatus.map(substatus_to_str);

        let row = sqlx::query(
            r#"
            UPDATE tickets
            SET
                status = $2,
                substatus = $3,
                substatus_metadata = $4,
                updated_at = now()
            WHERE id = $1
            RETURNING
                id, board_id, repo_id, title, description,
                status, substatus, substatus_metadata, priority,
                assignee_agent_id, owner_user_id, branch_name,
                pending_assign_recommendation, parent_ticket_id,
                pending_split_recommendation, clarification_round,
                skip_planning, skip_human_review, auto_merge, content_version,
                approved_plan_id, approved_plan_content_version,
                created_by, created_by_id, created_at, updated_at, archived_at, attachment_ids
            "#,
        )
        .bind(ticket_id)
        .bind(status_to_str(status))
        .bind(substatus_str)
        .bind(&substatus_metadata)
        .fetch_optional(self.pool)
        .await?
        .ok_or(TicketError::TicketNotFound)?;

        ReviewCapacityService::new(self.pool)
            .after_status_write(
                current.ticket.board_id,
                ticket_id,
                current.ticket.status,
                status,
            )
            .await?;

        self.enrich_row(&row).await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn apply_workflow_update(
        &self,
        ticket_id: Id,
        status: Option<TicketStatus>,
        substatus: Option<Option<Substatus>>,
        substatus_metadata: Option<Option<Value>>,
        assignee: Option<Option<Id>>,
        pending_recommendation: Option<Option<PendingRecommendation>>,
        clarification_round_delta: i32,
    ) -> Result<TicketWithDisplay, TicketError> {
        let current = self.get(ticket_id).await?;
        Self::ensure_not_archived(&current.ticket)?;

        let status = status.unwrap_or(current.ticket.status);
        let mut substatus = match substatus {
            Some(value) => value,
            None => current.ticket.substatus,
        };
        let mut substatus_metadata = match substatus_metadata {
            Some(value) => value,
            None => current.ticket.substatus_metadata.clone(),
        };
        if status != current.ticket.status && terminal_sign_in_note(&substatus_metadata) {
            substatus = None;
            substatus_metadata = None;
        }
        let assignee_agent_id = match assignee {
            Some(value) => value,
            None => current.ticket.assignee_agent_id,
        };
        let pending_assign_recommendation = match pending_recommendation {
            Some(None) => None,
            Some(Some(rec)) => Some(
                serde_json::to_value(rec)
                    .map_err(|e| TicketError::Validation(format!("pending recommendation: {e}")))?,
            ),
            None => current.ticket.pending_assign_recommendation.clone(),
        };
        let clarification_round = current
            .ticket
            .clarification_round
            .saturating_add(clarification_round_delta);

        let plan = self.plan_entry(&current.ticket).await?;
        if let Some(msg) =
            WorkflowService::direct_status_change_error(current.ticket.status, status, plan)
        {
            return Err(TicketError::Validation(msg.to_string()));
        }

        if let Some(msg) = validate_status_substatus_combo(status, substatus, &substatus_metadata) {
            return Err(TicketError::Validation(msg.to_string()));
        }

        let substatus_str = substatus.map(substatus_to_str);

        let row = sqlx::query(
            r#"
            UPDATE tickets
            SET
                status = $2,
                substatus = $3,
                substatus_metadata = $4,
                assignee_agent_id = $5,
                pending_assign_recommendation = $6,
                clarification_round = $7,
                updated_at = now()
            WHERE id = $1
            RETURNING
                id, board_id, repo_id, title, description,
                status, substatus, substatus_metadata, priority,
                assignee_agent_id, owner_user_id, branch_name,
                pending_assign_recommendation, parent_ticket_id,
                pending_split_recommendation, clarification_round,
                skip_planning, skip_human_review, auto_merge, content_version,
                approved_plan_id, approved_plan_content_version,
                created_by, created_by_id, created_at, updated_at, archived_at, attachment_ids
            "#,
        )
        .bind(ticket_id)
        .bind(status_to_str(status))
        .bind(substatus_str)
        .bind(&substatus_metadata)
        .bind(assignee_agent_id)
        .bind(&pending_assign_recommendation)
        .bind(clarification_round)
        .fetch_optional(self.pool)
        .await?
        .ok_or(TicketError::TicketNotFound)?;

        ReviewCapacityService::new(self.pool)
            .after_status_write(
                current.ticket.board_id,
                ticket_id,
                current.ticket.status,
                status,
            )
            .await?;

        self.enrich_row(&row).await
    }

    pub async fn clear_pending_recommendation(
        &self,
        ticket_id: Id,
    ) -> Result<TicketWithDisplay, TicketError> {
        let row = sqlx::query(
            r#"
            UPDATE tickets
            SET pending_assign_recommendation = NULL, updated_at = now()
            WHERE id = $1
            RETURNING
                id, board_id, repo_id, title, description,
                status, substatus, substatus_metadata, priority,
                assignee_agent_id, owner_user_id, branch_name,
                pending_assign_recommendation, parent_ticket_id,
                pending_split_recommendation, clarification_round,
                skip_planning, skip_human_review, auto_merge, content_version,
                approved_plan_id, approved_plan_content_version,
                created_by, created_by_id, created_at, updated_at, archived_at, attachment_ids
            "#,
        )
        .bind(ticket_id)
        .fetch_optional(self.pool)
        .await?
        .ok_or(TicketError::TicketNotFound)?;

        self.enrich_row(&row).await
    }

    pub async fn clear_pending_split_recommendation(
        &self,
        ticket_id: Id,
    ) -> Result<TicketWithDisplay, TicketError> {
        let row = sqlx::query(
            r#"
            UPDATE tickets
            SET pending_split_recommendation = NULL, updated_at = now()
            WHERE id = $1
            RETURNING
                id, board_id, repo_id, title, description,
                status, substatus, substatus_metadata, priority,
                assignee_agent_id, owner_user_id, branch_name,
                pending_assign_recommendation, parent_ticket_id,
                pending_split_recommendation, clarification_round,
                skip_planning, skip_human_review, auto_merge, content_version,
                approved_plan_id, approved_plan_content_version,
                created_by, created_by_id, created_at, updated_at, archived_at, attachment_ids
            "#,
        )
        .bind(ticket_id)
        .fetch_optional(self.pool)
        .await?
        .ok_or(TicketError::TicketNotFound)?;

        self.enrich_row(&row).await
    }

    pub async fn list_children(
        &self,
        parent_ticket_id: Id,
    ) -> Result<Vec<TicketWithDisplay>, TicketError> {
        self.get(parent_ticket_id).await?;

        let rows = sqlx::query(
            r#"
            SELECT
                id, board_id, repo_id, title, description,
                status, substatus, substatus_metadata, priority,
                assignee_agent_id, owner_user_id, branch_name,
                pending_assign_recommendation, parent_ticket_id,
                pending_split_recommendation, clarification_round,
                skip_planning, skip_human_review, auto_merge, content_version,
                approved_plan_id, approved_plan_content_version,
                created_by, created_by_id, created_at, updated_at, archived_at, attachment_ids
            FROM tickets
            WHERE parent_ticket_id = $1
            ORDER BY
                array_position(
                    (SELECT child_order FROM ticket_plan_splits WHERE parent_ticket_id = $1),
                    id
                ) NULLS LAST,
                created_at ASC,
                id ASC
            "#,
        )
        .bind(parent_ticket_id)
        .fetch_all(self.pool)
        .await?;

        let tickets: Vec<Ticket> = rows.iter().map(row_to_ticket).collect();
        let ids: Vec<Id> = tickets.iter().map(|ticket| ticket.id).collect();
        let active: std::collections::HashSet<Id> = sqlx::query_scalar(
            "SELECT DISTINCT ticket_id FROM agent_runs WHERE ticket_id = ANY($1) AND status IN ('queued', 'running')",
        )
        .bind(&ids)
        .fetch_all(self.pool)
        .await?
        .into_iter()
        .collect();
        self.enrich_many(tickets, &active).await
    }

    pub async fn assign_agent(
        &self,
        ticket_id: Id,
        agent_id: Option<Id>,
    ) -> Result<TicketWithDisplay, TicketError> {
        let current = self.get(ticket_id).await?;
        Self::ensure_not_archived(&current.ticket)?;

        let row = sqlx::query(
            r#"
            UPDATE tickets
            SET assignee_agent_id = $2, updated_at = now()
            WHERE id = $1
            RETURNING
                id, board_id, repo_id, title, description,
                status, substatus, substatus_metadata, priority,
                assignee_agent_id, owner_user_id, branch_name,
                pending_assign_recommendation, parent_ticket_id,
                pending_split_recommendation, clarification_round,
                skip_planning, skip_human_review, auto_merge, content_version,
                approved_plan_id, approved_plan_content_version,
                created_by, created_by_id, created_at, updated_at, archived_at, attachment_ids
            "#,
        )
        .bind(ticket_id)
        .bind(agent_id)
        .fetch_optional(self.pool)
        .await?
        .ok_or(TicketError::TicketNotFound)?;

        self.enrich_row(&row).await
    }

    pub async fn archive(&self, ticket_id: Id) -> Result<TicketWithDisplay, TicketError> {
        let current = self.get(ticket_id).await?;
        if self.ticket_has_active_run(ticket_id).await? {
            return Err(TicketError::ActiveRunExists);
        }
        if current.ticket.archived_at.is_some() {
            return Ok(current);
        }
        if let Err(err) =
            crate::services::browser_sign_in_service::BrowserSignInService::new(self.pool)
                .cancel_open_for_ticket(
                    ticket_id,
                    "Sign-in cancelled because the ticket was archived.",
                )
                .await
        {
            tracing::warn!(%ticket_id, error = %err, "could not cancel an open sign-in");
        }

        let row = sqlx::query(
            r#"
            UPDATE tickets
            SET archived_at = now(), updated_at = now()
            WHERE id = $1 AND archived_at IS NULL
            RETURNING
                id, board_id, repo_id, title, description,
                status, substatus, substatus_metadata, priority,
                assignee_agent_id, owner_user_id, branch_name,
                pending_assign_recommendation, parent_ticket_id,
                pending_split_recommendation, clarification_round,
                skip_planning, skip_human_review, auto_merge, content_version,
                approved_plan_id, approved_plan_content_version,
                created_by, created_by_id, created_at, updated_at, archived_at, attachment_ids
            "#,
        )
        .bind(ticket_id)
        .fetch_optional(self.pool)
        .await?
        .ok_or(TicketError::TicketNotFound)?;

        self.enrich_row(&row).await
    }

    pub async fn unarchive(&self, ticket_id: Id) -> Result<TicketWithDisplay, TicketError> {
        let current = self.get(ticket_id).await?;
        if current.ticket.archived_at.is_none() {
            return Ok(current);
        }

        let row = sqlx::query(
            r#"
            UPDATE tickets
            SET archived_at = NULL, updated_at = now()
            WHERE id = $1 AND archived_at IS NOT NULL
            RETURNING
                id, board_id, repo_id, title, description,
                status, substatus, substatus_metadata, priority,
                assignee_agent_id, owner_user_id, branch_name,
                pending_assign_recommendation, parent_ticket_id,
                pending_split_recommendation, clarification_round,
                skip_planning, skip_human_review, auto_merge, content_version,
                approved_plan_id, approved_plan_content_version,
                created_by, created_by_id, created_at, updated_at, archived_at, attachment_ids
            "#,
        )
        .bind(ticket_id)
        .fetch_optional(self.pool)
        .await?
        .ok_or(TicketError::TicketNotFound)?;

        self.enrich_row(&row).await
    }

    pub fn ensure_not_archived(ticket: &Ticket) -> Result<(), TicketError> {
        if ticket.archived_at.is_some() {
            Err(TicketError::Archived)
        } else {
            Ok(())
        }
    }

    pub async fn compute_last_activity_at(
        &self,
        ticket_id: Id,
    ) -> Result<OffsetDateTime, TicketError> {
        let row = sqlx::query(
            r#"
            SELECT GREATEST(
                t.updated_at,
                COALESCE(
                    (SELECT MAX(c.created_at) FROM ticket_comments c WHERE c.ticket_id = t.id),
                    t.updated_at
                )
            ) AS last_activity_at
            FROM tickets t
            WHERE t.id = $1
            "#,
        )
        .bind(ticket_id)
        .fetch_optional(self.pool)
        .await?
        .ok_or(TicketError::TicketNotFound)?;

        Ok(row.get("last_activity_at"))
    }

    async fn ensure_board_exists(&self, board_id: Id) -> Result<(), TicketError> {
        let exists =
            sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM boards WHERE id = $1)")
                .bind(board_id)
                .fetch_one(self.pool)
                .await?;

        if !exists {
            return Err(TicketError::BoardNotFound);
        }
        Ok(())
    }

    /// Chat create (a source session, no repo yet) uses the board default, then
    /// the single-repo helper. HTTP create has no source, so it stays on the helper:
    /// an explicit "None" is not replaced by the board default.
    async fn resolve_repo_id(
        &self,
        board_id: Id,
        repo_id: Option<Id>,
        source_chat_session_id: Option<Id>,
    ) -> Result<Option<Id>, TicketError> {
        if let Some(id) = repo_id {
            return Ok(Some(id));
        }
        if source_chat_session_id.is_some() {
            if let Some(id) = self.board_default_repo_id(board_id).await? {
                return Ok(Some(id));
            }
        }
        self.default_repo_id().await
    }

    async fn board_default_repo_id(&self, board_id: Id) -> Result<Option<Id>, TicketError> {
        let selected =
            sqlx::query_scalar::<_, Option<Id>>("SELECT default_repo_id FROM boards WHERE id = $1")
                .bind(board_id)
                .fetch_optional(self.pool)
                .await?;
        Ok(selected.flatten())
    }

    async fn default_repo_id(&self) -> Result<Option<Id>, TicketError> {
        let ids = sqlx::query_scalar::<_, Id>("SELECT id FROM repos LIMIT 2")
            .fetch_all(self.pool)
            .await?;

        Ok(match ids.as_slice() {
            [only] => Some(*only),
            _ => None,
        })
    }

    async fn active_ticket_ids_for_board(&self, board_id: Id) -> Result<HashSet<Id>, TicketError> {
        let rows = sqlx::query_scalar::<_, Id>(
            r#"
            SELECT DISTINCT ar.ticket_id
            FROM agent_runs ar
            INNER JOIN tickets t ON t.id = ar.ticket_id
            WHERE t.board_id = $1
              AND ar.status IN ('queued', 'running')
            "#,
        )
        .bind(board_id)
        .fetch_all(self.pool)
        .await?;
        Ok(rows.into_iter().collect())
    }

    pub(crate) async fn ticket_has_active_run(&self, ticket_id: Id) -> Result<bool, TicketError> {
        sqlx::query_scalar::<_, bool>(
            r#"
            SELECT EXISTS(
                SELECT 1
                FROM agent_runs
                WHERE ticket_id = $1
                  AND status IN ('queued', 'running')
            )
            "#,
        )
        .bind(ticket_id)
        .fetch_one(self.pool)
        .await
        .map_err(TicketError::from)
    }

    async fn enrich_row(
        &self,
        row: &sqlx::postgres::PgRow,
    ) -> Result<TicketWithDisplay, TicketError> {
        let ticket = row_to_ticket(row);
        let has_active_run = self.ticket_has_active_run(ticket.id).await?;
        self.enrich_ticket(ticket, has_active_run).await
    }

    async fn enrich_ticket(
        &self,
        ticket: Ticket,
        has_active_run: bool,
    ) -> Result<TicketWithDisplay, TicketError> {
        let active = if has_active_run {
            std::collections::HashSet::from([ticket.id])
        } else {
            std::collections::HashSet::new()
        };
        let mut enriched = self.enrich_many(vec![ticket], &active).await?;
        Ok(enriched.remove(0))
    }

    /// Display fields for many tickets in a fixed number of queries, however
    /// many tickets there are. Order is kept.
    async fn enrich_many(
        &self,
        tickets: Vec<Ticket>,
        active: &std::collections::HashSet<Id>,
    ) -> Result<Vec<TicketWithDisplay>, TicketError> {
        if tickets.is_empty() {
            return Ok(Vec::new());
        }
        let ids: Vec<Id> = tickets.iter().map(|ticket| ticket.id).collect();
        let rows = sqlx::query(
            r#"
            SELECT
                t.id,
                agent.name AS agent_name,
                GREATEST(t.updated_at, COALESCE(last_comment.at, t.updated_at)) AS last_activity_at,
                latest_plan.id AS latest_plan_id,
                latest_plan.content_version AS latest_plan_version,
                plan_run.status AS latest_plan_run_status,
                questions.questions AS plan_questions,
                questions.answers AS plan_answers,
                questions.answered_at IS NULL AS plan_questions_waiting,
                questions.ticket_id IS NOT NULL AS has_plan_questions,
                questions.round AS plan_questions_round,
                split.parent_ticket_id IS NOT NULL AS split_parent
            FROM tickets t
            LEFT JOIN agents agent ON agent.id = t.assignee_agent_id
            LEFT JOIN LATERAL (
                SELECT max(c.created_at) AS at FROM ticket_comments c WHERE c.ticket_id = t.id
            ) last_comment ON true
            LEFT JOIN LATERAL (
                SELECT p.id, p.content_version FROM ticket_plans p
                WHERE p.ticket_id = t.id
                ORDER BY p.revision DESC
                LIMIT 1
            ) latest_plan ON true
            LEFT JOIN LATERAL (
                SELECT r.status FROM agent_runs r
                WHERE r.ticket_id = t.id AND r.job_type = $2
                ORDER BY r.created_at DESC
                LIMIT 1
            ) plan_run ON true
            LEFT JOIN LATERAL (
                SELECT q.ticket_id, q.questions, q.answers, q.answered_at, q.round
                FROM ticket_plan_questions q
                WHERE q.ticket_id = t.id
                ORDER BY q.round DESC
                LIMIT 1
            ) questions ON true
            LEFT JOIN ticket_plan_splits split ON split.parent_ticket_id = t.id
            WHERE t.id = ANY($1)
            "#,
        )
        .bind(&ids)
        .bind(crate::domain::workflow::JOB_TYPE_PLAN_TICKET)
        .fetch_all(self.pool)
        .await?;
        let mut by_id: std::collections::HashMap<Id, sqlx::postgres::PgRow> = rows
            .into_iter()
            .map(|row| (row.get::<Id, _>("id"), row))
            .collect();
        let mut reviews = HumanReviewService::new(self.pool).get_many(&ids).await?;
        let planning = crate::services::planning_service::PlanningService::new(self.pool);

        let mut out = Vec::with_capacity(tickets.len());
        for ticket in tickets {
            let row = by_id
                .remove(&ticket.id)
                .ok_or(TicketError::TicketNotFound)?;
            let agent_name: Option<String> = row.get("agent_name");
            let substatus_display = build_substatus_display(
                ticket.substatus,
                &ticket.substatus_metadata,
                agent_name.as_deref(),
            );
            let latest_plan_id: Option<Id> = row.get("latest_plan_id");
            let latest_plan_version: Option<i32> = row.get("latest_plan_version");
            let plan_approved = plan_is_current(&ticket, latest_plan_id, latest_plan_version);
            let plan_questions = if row.get::<bool, _>("has_plan_questions") {
                let questions: serde_json::Value = row.get("plan_questions");
                let answers: Option<serde_json::Value> = row.get("plan_answers");
                Some(crate::services::planning_service::PlanQuestionsState {
                    questions: serde_json::from_value(questions).unwrap_or_default(),
                    answers: answers
                        .and_then(|answers| serde_json::from_value(answers).ok())
                        .unwrap_or_default(),
                    waiting: row.get("plan_questions_waiting"),
                    round: row
                        .get::<Option<i16>, _>("plan_questions_round")
                        .unwrap_or(1),
                })
            } else {
                None
            };
            let split_parent: bool = row.get("split_parent");
            // Rare: only split parents need the sub-ticket check.
            let verify_available = split_parent
                && planning
                    .verify_available(ticket.id)
                    .await
                    .map_err(plan_error)?;
            out.push(TicketWithDisplay {
                has_active_run: active.contains(&ticket.id),
                has_plan: ticket.status == TicketStatus::PlanReview && latest_plan_id.is_some(),
                human_review: reviews.remove(&ticket.id),
                last_activity_at: row.get("last_activity_at"),
                latest_plan_run_status: row.get("latest_plan_run_status"),
                substatus_display,
                plan_approved,
                plan_questions,
                split_parent,
                verify_available,
                ticket,
            });
        }
        Ok(out)
    }
}

impl<'a> TicketService<'a> {
    pub async fn plan_entry(&self, ticket: &Ticket) -> Result<PlanEntry, TicketError> {
        if ticket.skip_planning {
            return Ok(PlanEntry {
                skip_planning: true,
                approved_for_current_version: false,
            });
        }
        Ok(PlanEntry {
            skip_planning: false,
            approved_for_current_version: self.approved_plan_is_current(ticket).await?,
        })
    }

    pub async fn approved_plan_is_current(&self, ticket: &Ticket) -> Result<bool, TicketError> {
        let (Some(approved_id), Some(approved_version)) = (
            ticket.approved_plan_id,
            ticket.approved_plan_content_version,
        ) else {
            return Ok(false);
        };
        if approved_version != ticket.content_version {
            return Ok(false);
        }
        let row = sqlx::query(
            r#"
            SELECT id, content_version
            FROM ticket_plans
            WHERE ticket_id = $1
            ORDER BY revision DESC
            LIMIT 1
            "#,
        )
        .bind(ticket.id)
        .fetch_optional(self.pool)
        .await?;
        let Some(row) = row else {
            return Ok(false);
        };
        let id: Id = row.get("id");
        let version: i32 = row.get("content_version");
        Ok(id == approved_id && version == ticket.content_version)
    }
}

async fn ticket_has_worktree_bearing_run(
    pool: &sqlx::PgPool,
    ticket_id: Id,
) -> Result<bool, TicketError> {
    sqlx::query_scalar::<_, bool>(
        r#"
        SELECT EXISTS(
            SELECT 1
            FROM agent_runs
            WHERE ticket_id = $1
              AND (worktree_path IS NOT NULL OR branch_name IS NOT NULL)
        )
        "#,
    )
    .bind(ticket_id)
    .fetch_one(pool)
    .await
    .map_err(TicketError::from)
}

fn priority_for_create(priority: Option<TicketPriority>) -> TicketPriority {
    priority.unwrap_or(TicketPriority::Medium)
}

fn ilike_pattern(query: &str) -> String {
    let escaped = query
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{escaped}%")
}

fn search_hit_from_row(row: &sqlx::postgres::PgRow) -> Result<TicketSearchHit, TicketError> {
    let matched_in = match row.get::<Option<String>, _>("matched_in") {
        None => None,
        Some(value) => Some(
            TicketMatchSource::parse(&value)
                .ok_or_else(|| TicketError::Validation(format!("unknown match source {value}")))?,
        ),
    };
    Ok(TicketSearchHit {
        ticket: row_to_ticket(row),
        matched_in,
        snippet: row.get("snippet"),
    })
}

fn row_to_ticket(row: &sqlx::postgres::PgRow) -> Ticket {
    let status_str: String = row.get("status");
    let status = status_from_str(&status_str).unwrap_or(TicketStatus::Backlog);

    let substatus: Option<String> = row.get("substatus");
    let substatus = substatus.as_deref().and_then(substatus_from_str);

    let priority: Option<String> = row.get("priority");
    let priority = priority.as_deref().and_then(priority_from_str);

    Ticket {
        id: row.get("id"),
        board_id: row.get("board_id"),
        repo_id: row.get("repo_id"),
        title: row.get("title"),
        description: row.get("description"),
        status,
        substatus,
        substatus_metadata: row.get("substatus_metadata"),
        priority,
        assignee_agent_id: row.get("assignee_agent_id"),
        owner_user_id: row.get("owner_user_id"),
        branch_name: row.get("branch_name"),
        pending_assign_recommendation: row.get("pending_assign_recommendation"),
        parent_ticket_id: row.get("parent_ticket_id"),
        pending_split_recommendation: row.get("pending_split_recommendation"),
        clarification_round: row.get("clarification_round"),
        skip_planning: row.get("skip_planning"),
        skip_human_review: row.get("skip_human_review"),
        auto_merge: row.get("auto_merge"),
        content_version: row.get("content_version"),
        approved_plan_id: row.get("approved_plan_id"),
        approved_plan_content_version: row.get("approved_plan_content_version"),
        created_by: row.get("created_by"),
        created_by_id: row.get("created_by_id"),
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
        archived_at: row.get("archived_at"),
        attachment_ids: row.get("attachment_ids"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::comment_service::CommentService;

    #[tokio::test]
    async fn two_accepts_at_once_keep_the_winners_review_row() {
        let pool = crate::db::shared_test_pool().await.expect("pool");
        let dir = tempfile::tempdir().expect("repo");
        let path = dir.path();
        std::process::Command::new("git")
            .args(["init", "-b", "main"])
            .current_dir(path)
            .output()
            .expect("git init");
        std::fs::write(path.join("README.md"), "hi\n").expect("readme");
        std::process::Command::new("git")
            .args(["add", "README.md"])
            .current_dir(path)
            .output()
            .expect("git add");
        std::process::Command::new("git")
            .args(["commit", "-m", "init"])
            .env("GIT_AUTHOR_NAME", "test")
            .env("GIT_AUTHOR_EMAIL", "test@localhost")
            .env("GIT_COMMITTER_NAME", "test")
            .env("GIT_COMMITTER_EMAIL", "test@localhost")
            .current_dir(path)
            .output()
            .expect("git commit");
        let head = String::from_utf8(
            std::process::Command::new("git")
                .args(["rev-parse", "HEAD"])
                .current_dir(path)
                .output()
                .expect("rev-parse")
                .stdout,
        )
        .expect("sha")
        .trim()
        .to_string();

        let user_id = Id::new();
        sqlx::query(
            "INSERT INTO users (id, email, password_hash, role) VALUES ($1, $2, 'x', 'member')",
        )
        .bind(user_id)
        .bind(format!("accept-{user_id}@example.com"))
        .execute(&pool)
        .await
        .expect("user");
        let board_id = Id::new();
        sqlx::query("INSERT INTO boards (id, name, slug) VALUES ($1, 'Board', $2)")
            .bind(board_id)
            .bind(format!("board-{board_id}"))
            .execute(&pool)
            .await
            .expect("board");
        let repo_id = Id::new();
        sqlx::query(
            "INSERT INTO repos (id, name, local_path, default_branch, verification_status) VALUES ($1, 'Repo', $2, 'main', 'ready')",
        )
        .bind(repo_id)
        .bind(path.to_string_lossy().as_ref())
        .execute(&pool)
        .await
        .expect("repo");
        let ticket_id = Id::new();
        sqlx::query(
            "INSERT INTO tickets (id, board_id, repo_id, title, status, created_by, branch_name) VALUES ($1, $2, $3, 'Accept me', 'wait_for_final_review', 'test', 'main')",
        )
        .bind(ticket_id)
        .bind(board_id)
        .bind(repo_id)
        .execute(&pool)
        .await
        .expect("ticket");

        let base = crate::test_state().await;
        let state = std::sync::Arc::new(crate::AppState {
            db: Some(pool.clone()),
            ..(*base).clone()
        });
        let person = crate::services::git_flow::Actor::User(user_id);
        let coppice = crate::services::git_flow::Actor::Coppice;
        let (left, right) = tokio::join!(
            async {
                crate::services::accept_service::AcceptService::new(&state, &pool)
                    .accept(ticket_id, person)
                    .await
            },
            async {
                crate::services::accept_service::AcceptService::new(&state, &pool)
                    .accept(ticket_id, coppice)
                    .await
            },
        );
        let wins = usize::from(left.is_ok()) + usize::from(right.is_ok());
        assert_eq!(wins, 1);
        let err = left
            .as_ref()
            .err()
            .or(right.as_ref().err())
            .expect("one refusal");
        assert!(
            matches!(err, crate::services::accept_service::AcceptError::Conflict),
            "{err:?}"
        );
        let person_won = left.is_ok();
        let (accepted_by, by_coppice, stored_sha): (Option<Id>, bool, String) = sqlx::query_as(
            "SELECT accepted_by, accepted_by_coppice, head_sha FROM ticket_human_reviews WHERE ticket_id = $1",
        )
        .bind(ticket_id)
        .fetch_one(&pool)
        .await
        .expect("review");
        if person_won {
            assert_eq!(accepted_by, Some(user_id));
            assert!(!by_coppice);
        } else {
            assert_eq!(accepted_by, None);
            assert!(by_coppice);
        }
        assert_eq!(stored_sha, head.trim().to_ascii_lowercase());
        let comments: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM ticket_comments WHERE ticket_id = $1 AND body LIKE 'Accepted%'",
        )
        .bind(ticket_id)
        .fetch_one(&pool)
        .await
        .expect("comments");
        assert_eq!(comments, 1);
    }

    #[tokio::test]
    async fn description_attachment_ids_round_trip_and_are_readable() {
        let pool = crate::db::shared_test_pool().await.expect("pool");
        let user_id = Id::new();
        sqlx::query(
            "INSERT INTO users (id, email, password_hash, role) VALUES ($1, $2, 'x', 'member')",
        )
        .bind(user_id)
        .bind(format!("attach-{user_id}@example.com"))
        .execute(&pool)
        .await
        .expect("user");

        let board_id = Id::new();
        sqlx::query("INSERT INTO boards (id, name, slug) VALUES ($1, $2, $3)")
            .bind(board_id)
            .bind("attach board")
            .bind(format!("attach-{board_id}"))
            .execute(&pool)
            .await
            .expect("board");

        let tickets = TicketService::new(&pool);
        let created = tickets
            .create(board_id, "Shot", "see file", None, None, "ada", user_id)
            .await
            .expect("ticket");
        assert!(created.ticket.attachment_ids.is_empty());

        let attachment_id = Id::new();
        CommentService::new(&pool)
            .create_attachment(attachment_id, "shot.png", "image/png", 4, "unused", user_id)
            .await
            .expect("attachment");

        let other = Id::new();
        sqlx::query(
            "INSERT INTO users (id, email, password_hash, role) VALUES ($1, $2, 'x', 'member')",
        )
        .bind(other)
        .bind(format!("other-{other}@example.com"))
        .execute(&pool)
        .await
        .expect("other user");

        let updated = tickets
            .set_attachment_ids(created.ticket.id, &[attachment_id])
            .await
            .expect("set");
        assert_eq!(updated.ticket.attachment_ids, vec![attachment_id]);

        let loaded = tickets.get(created.ticket.id).await.expect("get");
        assert_eq!(loaded.ticket.attachment_ids, vec![attachment_id]);

        assert!(CommentService::new(&pool)
            .user_can_access_attachment(attachment_id, other)
            .await
            .expect("access"));
    }

    #[tokio::test]
    async fn create_child_defaults_priority_to_medium() {
        let pool = crate::db::shared_test_pool().await.expect("pool");
        let user_id = Id::new();
        sqlx::query(
            "INSERT INTO users (id, email, password_hash, role) VALUES ($1, $2, 'x', 'member')",
        )
        .bind(user_id)
        .bind(format!("child-pri-{user_id}@example.com"))
        .execute(&pool)
        .await
        .expect("user");

        let board_id = Id::new();
        sqlx::query("INSERT INTO boards (id, name, slug) VALUES ($1, $2, $3)")
            .bind(board_id)
            .bind("child priority board")
            .bind(format!("child-pri-{board_id}"))
            .execute(&pool)
            .await
            .expect("board");

        let tickets = TicketService::new(&pool);
        let parent = tickets
            .create(
                board_id,
                "Parent",
                "",
                None,
                Some(TicketPriority::High),
                "ada",
                user_id,
            )
            .await
            .expect("parent");

        let child = tickets
            .create_child(&parent.ticket, "Child", "split work", user_id)
            .await
            .expect("child");
        assert_eq!(child.ticket.priority, Some(TicketPriority::Medium));
        assert_eq!(child.ticket.parent_ticket_id, Some(parent.ticket.id));
    }
}
