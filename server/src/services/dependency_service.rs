//! Same-board ticket dependencies, met rules, and the Ready+ / work start guard.
use crate::copy::dependency;
use crate::domain::comment::{AuthorType, CommentIntent};
use crate::domain::substatus::TicketStatus;
use crate::domain::ticket::status_from_str;
use crate::domain::Id;
use crate::services::comment_service::{CommentError, CommentService};
use crate::services::ticket_service::TicketError;
use serde::Serialize;
use sqlx::{PgPool, Row};
use std::collections::{HashMap, HashSet, VecDeque};

pub struct DependencyService<'a> {
    pool: &'a PgPool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WaitingOnTicket {
    pub id: Id,
    pub title: String,
}

/// Every dependency link for the Depends-on editor (met and unmet).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DependencyLink {
    pub id: Id,
    pub title: String,
    pub met: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum DependencyError {
    #[error("{0}")]
    Validation(String),
    #[error("ticket not found")]
    NotFound,
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

impl From<DependencyError> for TicketError {
    fn from(err: DependencyError) -> Self {
        match err {
            DependencyError::Validation(message) => TicketError::Validation(message),
            DependencyError::NotFound => TicketError::TicketNotFound,
            DependencyError::Database(err) => TicketError::Database(err),
        }
    }
}

impl From<CommentError> for DependencyError {
    fn from(err: CommentError) -> Self {
        match err {
            CommentError::Database(err) => DependencyError::Database(err),
            CommentError::TicketNotFound => DependencyError::NotFound,
            other => DependencyError::Validation(other.to_string()),
        }
    }
}

impl<'a> DependencyService<'a> {
    pub fn new(pool: &'a PgPool) -> Self {
        Self { pool }
    }

    pub async fn add(
        &self,
        ticket_id: Id,
        depends_on_ticket_id: Id,
    ) -> Result<(), DependencyError> {
        if ticket_id == depends_on_ticket_id {
            return Err(DependencyError::Validation(dependency::SELF_LINK.into()));
        }
        let Some((board_id, _)) = self.ticket_board_title(ticket_id).await? else {
            return Err(DependencyError::NotFound);
        };
        let Some((dep_board, _)) = self.ticket_board_title(depends_on_ticket_id).await? else {
            return Err(DependencyError::Validation(dependency::DEP_NOT_FOUND.into()));
        };
        if board_id != dep_board {
            return Err(DependencyError::Validation(dependency::CROSS_BOARD.into()));
        }
        if self
            .would_cycle(ticket_id, depends_on_ticket_id)
            .await?
        {
            return Err(DependencyError::Validation(dependency::CYCLE.into()));
        }
        sqlx::query(
            r#"
            INSERT INTO ticket_dependencies (ticket_id, depends_on_ticket_id)
            VALUES ($1, $2)
            ON CONFLICT DO NOTHING
            "#,
        )
        .bind(ticket_id)
        .bind(depends_on_ticket_id)
        .execute(self.pool)
        .await?;
        Ok(())
    }

    pub async fn remove(
        &self,
        ticket_id: Id,
        depends_on_ticket_id: Id,
    ) -> Result<(), DependencyError> {
        let result = sqlx::query(
            r#"
            DELETE FROM ticket_dependencies
            WHERE ticket_id = $1 AND depends_on_ticket_id = $2
            "#,
        )
        .bind(ticket_id)
        .bind(depends_on_ticket_id)
        .execute(self.pool)
        .await?;
        if result.rows_affected() == 0 {
            return Err(DependencyError::Validation(dependency::LINK_NOT_FOUND.into()));
        }
        Ok(())
    }

    /// Every linked dependency (met and unmet) for the Depends-on editor.
    pub async fn list_all(
        &self,
        ticket_id: Id,
    ) -> Result<Vec<DependencyLink>, DependencyError> {
        let rows = sqlx::query(
            r#"
            SELECT
                blocker.id,
                blocker.title,
                blocker.repo_id IS NOT NULL AS has_repo,
                blocker.status AS blocker_status,
                blocker.archived_at IS NOT NULL AS archived,
                review.merged_at IS NOT NULL AS merged
            FROM ticket_dependencies dep
            JOIN tickets blocker ON blocker.id = dep.depends_on_ticket_id
            LEFT JOIN ticket_human_reviews review ON review.ticket_id = blocker.id
            WHERE dep.ticket_id = $1
            ORDER BY blocker.created_at, blocker.id
            "#,
        )
        .bind(ticket_id)
        .fetch_all(self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|row| {
                let has_repo: bool = row.get("has_repo");
                let archived: bool = row.get("archived");
                let merged: bool = row.get("merged");
                let status_raw: String = row.get("blocker_status");
                let status = status_from_str(&status_raw).unwrap_or(TicketStatus::Backlog);
                DependencyLink {
                    id: row.get("id"),
                    title: row.get("title"),
                    met: dependency_is_met(has_repo, status, archived, merged),
                }
            })
            .collect())
    }

    /// Unmet dependencies only: id + title for a short label.
    pub async fn waiting_on(
        &self,
        ticket_id: Id,
    ) -> Result<Vec<WaitingOnTicket>, DependencyError> {
        let mut map = self.waiting_on_many(&[ticket_id]).await?;
        Ok(map.remove(&ticket_id).unwrap_or_default())
    }

    /// Batch unmet deps for board list / detail (avoids N+1).
    pub async fn waiting_on_many(
        &self,
        ticket_ids: &[Id],
    ) -> Result<HashMap<Id, Vec<WaitingOnTicket>>, DependencyError> {
        let mut out: HashMap<Id, Vec<WaitingOnTicket>> = HashMap::new();
        if ticket_ids.is_empty() {
            return Ok(out);
        }
        let rows = sqlx::query(
            r#"
            SELECT
                dep.ticket_id AS waiter_id,
                blocker.id AS blocker_id,
                blocker.title AS blocker_title,
                blocker.repo_id IS NOT NULL AS has_repo,
                blocker.status AS blocker_status,
                blocker.archived_at IS NOT NULL AS archived,
                review.merged_at IS NOT NULL AS merged
            FROM ticket_dependencies dep
            JOIN tickets blocker ON blocker.id = dep.depends_on_ticket_id
            LEFT JOIN ticket_human_reviews review ON review.ticket_id = blocker.id
            WHERE dep.ticket_id = ANY($1)
            ORDER BY blocker.created_at, blocker.id
            "#,
        )
        .bind(ticket_ids)
        .fetch_all(self.pool)
        .await?;

        for row in rows {
            let has_repo: bool = row.get("has_repo");
            let archived: bool = row.get("archived");
            let merged: bool = row.get("merged");
            let status_raw: String = row.get("blocker_status");
            let status = status_from_str(&status_raw).unwrap_or(TicketStatus::Backlog);
            if dependency_is_met(has_repo, status, archived, merged) {
                continue;
            }
            let waiter_id: Id = row.get("waiter_id");
            out.entry(waiter_id).or_default().push(WaitingOnTicket {
                id: row.get("blocker_id"),
                title: row.get("blocker_title"),
            });
        }
        Ok(out)
    }

    /// Tickets that list `ticket_id` as a dependency (for later unlock/autopilot).
    pub async fn dependents_of(
        &self,
        ticket_id: Id,
    ) -> Result<Vec<Id>, DependencyError> {
        let rows = sqlx::query_scalar::<_, Id>(
            r#"
            SELECT ticket_id
            FROM ticket_dependencies
            WHERE depends_on_ticket_id = $1
            ORDER BY created_at, ticket_id
            "#,
        )
        .bind(ticket_id)
        .fetch_all(self.pool)
        .await?;
        Ok(rows)
    }

    pub async fn is_met(&self, depends_on_ticket_id: Id) -> Result<bool, DependencyError> {
        let row = sqlx::query(
            r#"
            SELECT
                t.repo_id IS NOT NULL AS has_repo,
                t.status,
                t.archived_at IS NOT NULL AS archived,
                review.merged_at IS NOT NULL AS merged
            FROM tickets t
            LEFT JOIN ticket_human_reviews review ON review.ticket_id = t.id
            WHERE t.id = $1
            "#,
        )
        .bind(depends_on_ticket_id)
        .fetch_optional(self.pool)
        .await?
        .ok_or(DependencyError::NotFound)?;
        let has_repo: bool = row.get("has_repo");
        let archived: bool = row.get("archived");
        let merged: bool = row.get("merged");
        let status_raw: String = row.get("status");
        let status = status_from_str(&status_raw).unwrap_or(TicketStatus::Backlog);
        Ok(dependency_is_met(has_repo, status, archived, merged))
    }

    /// Refuse Ready+ while unmet deps remain, unless `force`.
    /// On force with unmet deps, posts a system warning comment.
    pub async fn guard_status(
        &self,
        ticket_id: Id,
        status: TicketStatus,
        force: bool,
    ) -> Result<(), DependencyError> {
        if !status_requires_clear_deps(status) {
            return Ok(());
        }
        self.guard_or_warn(ticket_id, force, GuardKind::Status)
            .await
    }

    /// Refuse `work_on_ticket` while unmet deps remain, unless `force`.
    pub async fn guard_work_start(
        &self,
        ticket_id: Id,
        force: bool,
    ) -> Result<(), DependencyError> {
        self.guard_or_warn(ticket_id, force, GuardKind::WorkStart)
            .await
    }

    async fn guard_or_warn(
        &self,
        ticket_id: Id,
        force: bool,
        kind: GuardKind,
    ) -> Result<(), DependencyError> {
        let waiting = self.waiting_on(ticket_id).await?;
        if waiting.is_empty() {
            return Ok(());
        }
        let labels: Vec<String> = waiting
            .iter()
            .map(|w| format!("“{}”", w.title))
            .collect();
        if force {
            CommentService::new(self.pool)
                .create(
                    ticket_id,
                    AuthorType::System,
                    None,
                    &dependency::force_warning(&labels),
                    CommentIntent::SystemEvent,
                    &[],
                    &[],
                )
                .await?;
            return Ok(());
        }
        let message = match kind {
            GuardKind::Status => dependency::waiting_blocks_status(&labels),
            GuardKind::WorkStart => dependency::waiting_blocks_run(&labels),
        };
        Err(DependencyError::Validation(message))
    }

    async fn ticket_board_title(
        &self,
        ticket_id: Id,
    ) -> Result<Option<(Id, String)>, DependencyError> {
        let row = sqlx::query(
            "SELECT board_id, title FROM tickets WHERE id = $1",
        )
        .bind(ticket_id)
        .fetch_optional(self.pool)
        .await?;
        Ok(row.map(|r| (r.get("board_id"), r.get("title"))))
    }

    /// True when adding ticket → depends_on would let depends_on reach ticket.
    async fn would_cycle(
        &self,
        ticket_id: Id,
        depends_on_ticket_id: Id,
    ) -> Result<bool, DependencyError> {
        // Walk outward from depends_on along "depends on" edges. If we hit
        // ticket_id, the new edge closes a cycle.
        let rows = sqlx::query(
            "SELECT ticket_id, depends_on_ticket_id FROM ticket_dependencies",
        )
        .fetch_all(self.pool)
        .await?;
        let mut edges: HashMap<Id, Vec<Id>> = HashMap::new();
        for row in rows {
            let from: Id = row.get("ticket_id");
            let to: Id = row.get("depends_on_ticket_id");
            edges.entry(from).or_default().push(to);
        }
        let mut seen = HashSet::new();
        let mut queue = VecDeque::from([depends_on_ticket_id]);
        while let Some(node) = queue.pop_front() {
            if node == ticket_id {
                return Ok(true);
            }
            if !seen.insert(node) {
                continue;
            }
            if let Some(next) = edges.get(&node) {
                queue.extend(next.iter().copied());
            }
        }
        Ok(false)
    }
}

#[derive(Clone, Copy)]
enum GuardKind {
    Status,
    WorkStart,
}

pub fn status_requires_clear_deps(status: TicketStatus) -> bool {
    matches!(
        status,
        TicketStatus::Ready
            | TicketStatus::InProgress
            | TicketStatus::InReview
            | TicketStatus::InQa
            | TicketStatus::WaitForFinalReview
            | TicketStatus::Done
    )
}

/// Repo ticket → merged_at; no-repo → Done; archived → met.
pub fn dependency_is_met(
    has_repo: bool,
    status: TicketStatus,
    archived: bool,
    merged: bool,
) -> bool {
    if archived {
        return true;
    }
    if has_repo {
        merged
    } else {
        status == TicketStatus::Done
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ticket::status_to_str;

    async fn seed_board(pool: &PgPool) -> (Id, Id, Id) {
        let board_id = Id::new();
        sqlx::query("INSERT INTO boards (id, name, slug) VALUES ($1, 'Deps', $2)")
            .bind(board_id)
            .bind(format!("deps-{board_id}"))
            .execute(pool)
            .await
            .expect("board");
        let a = insert_ticket(pool, board_id, "A", None).await;
        let b = insert_ticket(pool, board_id, "B", None).await;
        (board_id, a, b)
    }

    async fn insert_ticket(
        pool: &PgPool,
        board_id: Id,
        title: &str,
        repo_id: Option<Id>,
    ) -> Id {
        let id = Id::new();
        sqlx::query(
            r#"
            INSERT INTO tickets (id, board_id, repo_id, title, status, created_by)
            VALUES ($1, $2, $3, $4, 'backlog', 'test')
            "#,
        )
        .bind(id)
        .bind(board_id)
        .bind(repo_id)
        .bind(title)
        .execute(pool)
        .await
        .expect("ticket");
        id
    }

    #[tokio::test]
    async fn rejects_self_cross_board_and_cycle() {
        let pool = crate::db::shared_test_pool().await.expect("pool");
        let _ = crate::db::truncate_test_workspace(&pool).await;
        let svc = DependencyService::new(&pool);
        let (board_a, a, b) = seed_board(&pool).await;

        let err = svc.add(a, a).await.expect_err("self");
        assert!(matches!(err, DependencyError::Validation(ref m) if m == dependency::SELF_LINK));

        let board_b = Id::new();
        sqlx::query("INSERT INTO boards (id, name, slug) VALUES ($1, 'Other', $2)")
            .bind(board_b)
            .bind(format!("other-{board_b}"))
            .execute(&pool)
            .await
            .expect("board b");
        let other = insert_ticket(&pool, board_b, "Other", None).await;
        let err = svc.add(a, other).await.expect_err("cross-board");
        assert!(matches!(err, DependencyError::Validation(ref m) if m == dependency::CROSS_BOARD));

        svc.add(a, b).await.expect("a→b");
        let err = svc.add(b, a).await.expect_err("cycle");
        assert!(matches!(err, DependencyError::Validation(ref m) if m == dependency::CYCLE));

        // Longer cycle A→B→C→A
        let c = insert_ticket(&pool, board_a, "C", None).await;
        svc.add(b, c).await.expect("b→c");
        let err = svc.add(c, a).await.expect_err("long cycle");
        assert!(matches!(err, DependencyError::Validation(ref m) if m == dependency::CYCLE));
    }

    #[tokio::test]
    async fn met_rule_repo_merged_no_repo_done_archived() {
        let pool = crate::db::shared_test_pool().await.expect("pool");
        let _ = crate::db::truncate_test_workspace(&pool).await;
        let svc = DependencyService::new(&pool);
        let board_id = Id::new();
        sqlx::query("INSERT INTO boards (id, name, slug) VALUES ($1, 'Met', $2)")
            .bind(board_id)
            .bind(format!("met-{board_id}"))
            .execute(&pool)
            .await
            .expect("board");

        let repo_id = Id::new();
        sqlx::query(
            "INSERT INTO repos (id, name, local_path, default_branch, verification_status) VALUES ($1, 'R', '/tmp/x', 'main', 'ready')",
        )
        .bind(repo_id)
        .execute(&pool)
        .await
        .expect("repo");

        let with_repo = insert_ticket(&pool, board_id, "Repo", Some(repo_id)).await;
        assert!(!svc.is_met(with_repo).await.expect("met"));
        sqlx::query(
            "INSERT INTO ticket_human_reviews (ticket_id, head_sha, merged_sha, merged_at) VALUES ($1, 'abc', 'abc', now())",
        )
        .bind(with_repo)
        .execute(&pool)
        .await
        .expect("merged");
        assert!(svc.is_met(with_repo).await.expect("merged met"));

        let no_repo = insert_ticket(&pool, board_id, "No repo", None).await;
        assert!(!svc.is_met(no_repo).await.expect("open"));
        sqlx::query("UPDATE tickets SET status = $2 WHERE id = $1")
            .bind(no_repo)
            .bind(status_to_str(TicketStatus::Done))
            .execute(&pool)
            .await
            .expect("done");
        assert!(svc.is_met(no_repo).await.expect("done met"));

        let archived = insert_ticket(&pool, board_id, "Archived", Some(repo_id)).await;
        sqlx::query("UPDATE tickets SET archived_at = now() WHERE id = $1")
            .bind(archived)
            .execute(&pool)
            .await
            .expect("archive");
        assert!(svc.is_met(archived).await.expect("archived met"));
    }

    #[tokio::test]
    async fn waiting_on_empties_when_blocker_done_no_repo() {
        let pool = crate::db::shared_test_pool().await.expect("pool");
        let _ = crate::db::truncate_test_workspace(&pool).await;
        let svc = DependencyService::new(&pool);
        let (_board, waiter, blocker) = seed_board(&pool).await;
        svc.add(waiter, blocker).await.expect("link");
        let waiting = svc.waiting_on(waiter).await.expect("waiting");
        assert_eq!(waiting.len(), 1);
        assert_eq!(waiting[0].id, blocker);

        sqlx::query("UPDATE tickets SET status = $2 WHERE id = $1")
            .bind(blocker)
            .bind(status_to_str(TicketStatus::Done))
            .execute(&pool)
            .await
            .expect("done");
        assert!(svc.waiting_on(waiter).await.expect("clear").is_empty());
    }

    #[tokio::test]
    async fn guard_blocks_ready_unless_forced() {
        let pool = crate::db::shared_test_pool().await.expect("pool");
        let _ = crate::db::truncate_test_workspace(&pool).await;
        let svc = DependencyService::new(&pool);
        let (_board, waiter, blocker) = seed_board(&pool).await;
        svc.add(waiter, blocker).await.expect("link");

        let err = svc
            .guard_status(waiter, TicketStatus::Ready, false)
            .await
            .expect_err("blocked");
        assert!(matches!(err, DependencyError::Validation(_)));

        svc.guard_status(waiter, TicketStatus::PlanReview, false)
            .await
            .expect("plan review ok");

        svc.guard_status(waiter, TicketStatus::Ready, true)
            .await
            .expect("forced");
        let comments: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM ticket_comments WHERE ticket_id = $1 AND intent = 'system_event'",
        )
        .bind(waiter)
        .fetch_one(&pool)
        .await
        .expect("comments");
        assert_eq!(comments, 1);
    }
}
