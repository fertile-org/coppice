use crate::domain::git_state::TicketGitState;
use crate::domain::notification::{Notification, NotificationType};
use crate::domain::Id;
use sqlx::PgPool;
use sqlx::Row;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;
const DEFAULT_LIMIT: i64 = 20;
const MAX_LIMIT: i64 = 100;

pub struct NotificationService<'a> {
    pool: &'a PgPool,
}

struct FanOutInput<'a> {
    kind: NotificationType,
    title: &'a str,
    body: Option<&'a str>,
    ticket_id: Option<Id>,
    run_id: Option<Id>,
    agent_id: Option<Id>,
    comment_id: Option<Id>,
    mention_id: Option<Id>,
    source_key: &'a str,
}

#[derive(Debug, thiserror::Error)]
pub enum NotificationError {
    #[error("notification not found")]
    NotFound,
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

/// Oldest-first page of notifications for a recipient, plus the opaque cursor
/// the client should pass to fetch the next page (or `None` at the end).
pub struct NotificationPage {
    pub items: Vec<Notification>,
    pub next_cursor: Option<String>,
}

impl<'a> NotificationService<'a> {
    pub fn new(pool: &'a PgPool) -> Self {
        Self { pool }
    }

    /// Fan out a run-finished notification to every workspace user. Idempotent
    /// per `(recipient, run_id)`: re-publishing the same finished run will not
    /// create duplicate rows. Only the four terminal statuses produce rows.
    pub async fn create_for_run_finished(
        &self,
        run_id: Id,
        ticket_id: Id,
        agent_id: Id,
        status: &str,
    ) -> Result<Vec<Id>, NotificationError> {
        if !matches!(status, "succeeded" | "blocked" | "failed" | "cancelled") {
            return Ok(Vec::new());
        }

        let agent_name: Option<String> =
            sqlx::query_scalar("SELECT name FROM agents WHERE id = $1")
                .bind(agent_id)
                .fetch_optional(self.pool)
                .await?;

        let ticket_row: Option<(String, Option<String>)> =
            sqlx::query_as("SELECT title, substatus FROM tickets WHERE id = $1")
                .bind(ticket_id)
                .fetch_optional(self.pool)
                .await?;

        let (ticket_title, ticket_substatus) = match ticket_row {
            Some((title, substatus)) => (Some(title), substatus),
            None => (None, None),
        };

        let agent_label = agent_name.as_deref().unwrap_or("Agent").to_string();
        let wording = run_finished_wording(status, ticket_substatus.as_deref());
        let title = format!("{agent_label} run {wording}");
        let body = ticket_title;

        let source_key = format!("agent_run_finished:{run_id}");

        self.fan_out(FanOutInput {
            kind: NotificationType::AgentRunFinished,
            title: &title,
            body: body.as_deref(),
            ticket_id: Some(ticket_id),
            run_id: Some(run_id),
            agent_id: Some(agent_id),
            comment_id: None,
            mention_id: None,
            source_key: &source_key,
        })
        .await
    }

    /// Fan out an agent-mentioned notification to every workspace user.
    /// Idempotent per `(recipient, mention_id)`.
    pub async fn create_for_agent_mentioned(
        &self,
        mention_id: Id,
        ticket_id: Id,
        comment_id: Id,
        mentioned_agent_id: Id,
    ) -> Result<Vec<Id>, NotificationError> {
        let agent_name: Option<String> =
            sqlx::query_scalar("SELECT name FROM agents WHERE id = $1")
                .bind(mentioned_agent_id)
                .fetch_optional(self.pool)
                .await?;

        let ticket_title: Option<String> =
            sqlx::query_scalar("SELECT title FROM tickets WHERE id = $1")
                .bind(ticket_id)
                .fetch_optional(self.pool)
                .await?;

        let agent_label = agent_name.as_deref().unwrap_or("Agent").to_string();
        let title = format!("{agent_label} mentioned on ticket");
        let body = ticket_title;

        let source_key = format!("agent_mentioned:{mention_id}");

        self.fan_out(FanOutInput {
            kind: NotificationType::AgentMentioned,
            title: &title,
            body: body.as_deref(),
            ticket_id: Some(ticket_id),
            run_id: None,
            agent_id: Some(mentioned_agent_id),
            comment_id: Some(comment_id),
            mention_id: Some(mention_id),
            source_key: &source_key,
        })
        .await
    }

    /// Fan out a compaction-failure notification to every workspace user.
    /// Idempotent per `(recipient, batch_id)`. Success never notifies.
    pub async fn create_for_knowledge_compaction_failed(
        &self,
        batch_id: Id,
        run_id: Option<Id>,
        agent_id: Id,
        error_message: &str,
    ) -> Result<Vec<Id>, NotificationError> {
        let agent_name: Option<String> =
            sqlx::query_scalar("SELECT name FROM agents WHERE id = $1")
                .bind(agent_id)
                .fetch_optional(self.pool)
                .await?;
        let title = format!(
            "Knowledge compaction failed ({})",
            agent_name.as_deref().unwrap_or("Agent")
        );
        let source_key = format!("knowledge_compaction_failed:{batch_id}");

        self.fan_out(FanOutInput {
            kind: NotificationType::KnowledgeCompactionFailed,
            title: &title,
            body: Some(error_message),
            ticket_id: None,
            run_id,
            agent_id: Some(agent_id),
            comment_id: None,
            mention_id: None,
            source_key: &source_key,
        })
        .await
    }

    /// Fan out a "needs action" notification for a Done ticket whose git flow
    /// stopped. Idempotent per `(recipient, ticket, state, transition)`: the
    /// stored outcome time (or the acceptance time for "not merged") tells a
    /// new stop from a repeat of the same one.
    pub async fn create_for_git_needs_action(
        &self,
        ticket_id: Id,
        state: TicketGitState,
        reason: Option<&str>,
    ) -> Result<Vec<Id>, NotificationError> {
        let ticket_title: Option<String> =
            sqlx::query_scalar("SELECT title FROM tickets WHERE id = $1")
                .bind(ticket_id)
                .fetch_optional(self.pool)
                .await?;
        let stamp: Option<i64> = sqlx::query_scalar(
            r#"
            SELECT (EXTRACT(EPOCH FROM COALESCE(git_outcome_at, accepted_at)) * 1000000)::bigint
            FROM ticket_human_reviews
            WHERE ticket_id = $1
            "#,
        )
        .bind(ticket_id)
        .fetch_optional(self.pool)
        .await?;
        let title = format!(
            "Needs action: {}",
            ticket_title.as_deref().unwrap_or("Ticket")
        );
        let body = reason.unwrap_or("Accepted, not merged");
        let source_key = format!(
            "git_needs_action:{ticket_id}:{}:{}",
            state.as_str(),
            stamp.unwrap_or_default()
        );

        self.fan_out(FanOutInput {
            kind: NotificationType::GitNeedsAction,
            title: &title,
            body: Some(body),
            ticket_id: Some(ticket_id),
            run_id: None,
            agent_id: None,
            comment_id: None,
            mention_id: None,
            source_key: &source_key,
        })
        .await
    }

    /// An agent is waiting for a person to sign in. One notice per request.
    pub async fn create_for_browser_sign_in(
        &self,
        ticket_id: Id,
        request_id: Id,
        host: &str,
    ) -> Result<Vec<Id>, NotificationError> {
        let title = format!("Sign in to {host}");
        let source_key = format!("browser_sign_in:{request_id}");
        self.fan_out(FanOutInput {
            kind: NotificationType::BrowserSignIn,
            title: &title,
            body: Some("An agent is waiting for you to sign in."),
            ticket_id: Some(ticket_id),
            run_id: None,
            agent_id: None,
            comment_id: None,
            mention_id: None,
            source_key: &source_key,
        })
        .await
    }

    /// The sign-in ended without the work continuing. One notice per request.
    pub async fn create_for_browser_sign_in_note(
        &self,
        ticket_id: Id,
        request_id: Id,
        title: &str,
        expired: bool,
    ) -> Result<Vec<Id>, NotificationError> {
        let source_key = format!("browser_sign_in_note:{request_id}");
        let body = if expired {
            crate::domain::browser_sign_in::SIGN_IN_EXPIRED_NOTICE
        } else {
            crate::domain::browser_sign_in::SIGN_IN_FAILED_NOTICE
        };
        self.fan_out(FanOutInput {
            kind: NotificationType::BrowserSignInEnded,
            title,
            body: Some(body),
            ticket_id: Some(ticket_id),
            run_id: None,
            agent_id: None,
            comment_id: None,
            mention_id: None,
            source_key: &source_key,
        })
        .await
    }

    async fn fan_out(&self, input: FanOutInput<'_>) -> Result<Vec<Id>, NotificationError> {
        let user_ids: Vec<Id> = sqlx::query_scalar("SELECT id FROM users ORDER BY created_at")
            .fetch_all(self.pool)
            .await?;

        let mut created = Vec::new();
        for user_id in user_ids {
            let id = Id::new();
            let inserted: Option<Id> = sqlx::query_scalar(
                r#"
                INSERT INTO notifications (
                    id, recipient_user_id, type, title, body,
                    ticket_id, run_id, agent_id, comment_id, mention_id,
                    source_key
                )
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
                ON CONFLICT (recipient_user_id, source_key) DO NOTHING
                RETURNING id
                "#,
            )
            .bind(id)
            .bind(user_id)
            .bind(input.kind.as_str())
            .bind(input.title)
            .bind(input.body)
            .bind(input.ticket_id)
            .bind(input.run_id)
            .bind(input.agent_id)
            .bind(input.comment_id)
            .bind(input.mention_id)
            .bind(input.source_key)
            .fetch_optional(self.pool)
            .await?;

            if let Some(id) = inserted {
                created.push(id);
            }
        }

        Ok(created)
    }

    /// Newest-first listing with keyset pagination over `(created_at DESC, id DESC)`.
    pub async fn list_for_user(
        &self,
        recipient_user_id: Id,
        filter: NotificationFilter,
        limit: Option<i64>,
        cursor: Option<&str>,
    ) -> Result<NotificationPage, NotificationError> {
        let limit = limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
        let fetch = limit + 1;

        let cursor = cursor.map(decode_cursor);

        let rows = if let Some((ts, id)) = cursor {
            sqlx::query(
                r#"
                SELECT
                    id, recipient_user_id, type, title, body,
                    ticket_id, run_id, agent_id, comment_id, mention_id,
                    source_key, read_at, created_at
                FROM notifications
                WHERE recipient_user_id = $1
                  AND ($2 = 'all' OR read_at IS NULL)
                  AND (created_at, id) < ($3, $4)
                ORDER BY created_at DESC, id DESC
                LIMIT $5
                "#,
            )
            .bind(recipient_user_id)
            .bind(filter.as_db_str())
            .bind(ts)
            .bind(id)
            .bind(fetch)
            .fetch_all(self.pool)
            .await?
        } else {
            sqlx::query(
                r#"
                SELECT
                    id, recipient_user_id, type, title, body,
                    ticket_id, run_id, agent_id, comment_id, mention_id,
                    source_key, read_at, created_at
                FROM notifications
                WHERE recipient_user_id = $1
                  AND ($2 = 'all' OR read_at IS NULL)
                ORDER BY created_at DESC, id DESC
                LIMIT $3
                "#,
            )
            .bind(recipient_user_id)
            .bind(filter.as_db_str())
            .bind(fetch)
            .fetch_all(self.pool)
            .await?
        };

        let mut items: Vec<Notification> = rows.iter().map(row_to_notification).collect();
        let has_more = items.len() as i64 > limit;
        if has_more {
            items.truncate(limit as usize);
        }

        let next_cursor = if has_more {
            items.last().map(|n| encode_cursor(n.created_at, n.id))
        } else {
            None
        };

        Ok(NotificationPage { items, next_cursor })
    }

    pub async fn unread_count(&self, recipient_user_id: Id) -> Result<i64, NotificationError> {
        let count: i64 = sqlx::query_scalar(
            r#"
            SELECT COUNT(*) FROM notifications
            WHERE recipient_user_id = $1 AND read_at IS NULL
            "#,
        )
        .bind(recipient_user_id)
        .fetch_one(self.pool)
        .await?;
        Ok(count)
    }

    /// Mark a single notification read. Only succeeds for notifications owned
    /// by `recipient_user_id`; other users' notifications are treated as not
    /// found so callers can return a 404 without leaking existence.
    pub async fn mark_read(
        &self,
        notification_id: Id,
        recipient_user_id: Id,
    ) -> Result<(), NotificationError> {
        let result = sqlx::query(
            r#"
            UPDATE notifications
            SET read_at = COALESCE(read_at, now())
            WHERE id = $1 AND recipient_user_id = $2 AND read_at IS NULL
            "#,
        )
        .bind(notification_id)
        .bind(recipient_user_id)
        .execute(self.pool)
        .await?;

        if result.rows_affected() == 0 {
            // Distinguish "not found / not yours" from "already read": an
            // already-read row is not an error.
            let exists: bool = sqlx::query_scalar(
                r#"
                SELECT EXISTS(
                    SELECT 1 FROM notifications
                    WHERE id = $1 AND recipient_user_id = $2
                )
                "#,
            )
            .bind(notification_id)
            .bind(recipient_user_id)
            .fetch_one(self.pool)
            .await?;

            if !exists {
                return Err(NotificationError::NotFound);
            }
        }

        Ok(())
    }

    pub async fn mark_all_read(&self, recipient_user_id: Id) -> Result<u64, NotificationError> {
        let result = sqlx::query(
            r#"
            UPDATE notifications
            SET read_at = COALESCE(read_at, now())
            WHERE recipient_user_id = $1 AND read_at IS NULL
            "#,
        )
        .bind(recipient_user_id)
        .execute(self.pool)
        .await?;
        Ok(result.rows_affected())
    }
}

#[derive(Debug, Clone, Copy)]
pub enum NotificationFilter {
    All,
    Unread,
}

impl NotificationFilter {
    pub fn parse(raw: Option<&str>) -> Self {
        match raw.map(str::to_ascii_lowercase).as_deref() {
            Some("all") => NotificationFilter::All,
            _ => NotificationFilter::Unread,
        }
    }

    fn as_db_str(self) -> &'static str {
        match self {
            NotificationFilter::All => "all",
            NotificationFilter::Unread => "unread",
        }
    }
}

fn encode_cursor(ts: OffsetDateTime, id: Id) -> String {
    let rfc = ts.format(&Rfc3339).unwrap_or_default();
    let raw = format!("{rfc}|{id}");
    hex::encode(raw.as_bytes())
}

fn decode_cursor(raw: &str) -> (OffsetDateTime, Id) {
    let decoded = hex::decode(raw.as_bytes()).ok();
    let text = decoded
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .unwrap_or_default();
    let (ts_str, id_str) = text.split_once('|').unwrap_or(("", ""));
    let ts = OffsetDateTime::parse(ts_str, &Rfc3339).unwrap_or(OffsetDateTime::UNIX_EPOCH);
    let id = Id::parse_str(id_str).unwrap_or_else(|_| Id::nil());
    (ts, id)
}

fn row_to_notification(row: &sqlx::postgres::PgRow) -> Notification {
    let type_str: String = row.get("type");
    let kind = NotificationType::parse_str(&type_str).unwrap_or(NotificationType::AgentRunFinished);

    Notification {
        id: row.get("id"),
        recipient_user_id: row.get("recipient_user_id"),
        kind,
        title: row.get("title"),
        body: row.get("body"),
        ticket_id: row.get("ticket_id"),
        run_id: row.get("run_id"),
        agent_id: row.get("agent_id"),
        comment_id: row.get("comment_id"),
        mention_id: row.get("mention_id"),
        source_key: row.get("source_key"),
        read_at: row.get("read_at"),
        created_at: row.get("created_at"),
    }
}

/// Prefer the ticket outcome over the run status string when a blocked run
/// left the ticket Failed (`blocked_by_error`). Shared by bell notifications
/// and the `agent_run.finished` WS event so toast and bell stay aligned.
pub(crate) fn run_finished_wording<'a>(
    status: &'a str,
    ticket_substatus: Option<&str>,
) -> &'a str {
    if status == "blocked" && ticket_substatus == Some("blocked_by_error") {
        "failed"
    } else {
        status
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocked_by_error_notifies_as_failed() {
        assert_eq!(
            run_finished_wording("blocked", Some("blocked_by_error")),
            "failed"
        );
        assert_eq!(
            run_finished_wording("blocked", Some("blocked_by_missing_secret")),
            "blocked"
        );
        assert_eq!(run_finished_wording("blocked", None), "blocked");
        assert_eq!(run_finished_wording("failed", Some("blocked_by_error")), "failed");
        assert_eq!(run_finished_wording("succeeded", None), "succeeded");
    }

    #[test]
    fn cursor_roundtrip() {
        let ts = OffsetDateTime::now_utc();
        let id = Id::new();
        let encoded = encode_cursor(ts, id);
        let (dec_ts, dec_id) = decode_cursor(&encoded);
        assert_eq!(dec_id, id);
        assert_eq!(dec_ts.unix_timestamp(), ts.unix_timestamp());
    }

    #[test]
    fn decode_garbage_cursor_yields_epoch_and_nil() {
        let (ts, id) = decode_cursor("not-real-hex");
        assert_eq!(id, Id::nil());
        assert_eq!(ts, OffsetDateTime::UNIX_EPOCH);
    }

    #[test]
    fn filter_defaults_to_unread() {
        assert!(matches!(
            NotificationFilter::parse(None),
            NotificationFilter::Unread
        ));
        assert!(matches!(
            NotificationFilter::parse(Some("all")),
            NotificationFilter::All
        ));
        assert!(matches!(
            NotificationFilter::parse(Some("ALL")),
            NotificationFilter::All
        ));
        assert!(matches!(
            NotificationFilter::parse(Some("unread")),
            NotificationFilter::Unread
        ));
        assert!(matches!(
            NotificationFilter::parse(Some("garbage")),
            NotificationFilter::Unread
        ));
    }
}
