//! Pending browser sign-in requests, the card that asks the person, and the
//! follow-up run after they hand the browser back.

use crate::domain::browser_sign_in::{
    card_summary, follow_up_brief, next_attempt, parse_sign_in_target, KIND, SIGN_IN_TTL_HOURS,
};
use crate::domain::comment::{AuthorType, CommentIntent};
use crate::domain::substatus::Substatus;
use crate::domain::Id;
use crate::services::chat_service::ChatService;
use crate::services::comment_service::CommentService;
use crate::services::run_service::{RunService, StartRunOptions};
use crate::services::ticket_service::TicketService;
use serde::Serialize;
use serde_json::{json, Value};
use sqlx::{PgPool, Row};

#[derive(Debug, thiserror::Error)]
pub enum SignInError {
    #[error("not found")]
    NotFound,
    #[error("{0}")]
    Validation(String),
    #[error("{0}")]
    Internal(String),
}

impl From<sqlx::Error> for SignInError {
    fn from(err: sqlx::Error) -> Self {
        Self::Internal(err.to_string())
    }
}

#[derive(Debug, Clone)]
pub struct SignInAsk {
    pub url: String,
    pub reason: String,
    pub tab_id: Option<String>,
    pub agent_id: Id,
    pub run_id: Id,
    pub chat_session_id: Option<Id>,
    pub ticket_id: Option<Id>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignInOutcome {
    /// A new card is waiting. The agent should end its turn.
    Waiting { id: Id, host: String },
    /// A card for this site is already waiting on this run.
    AlreadyWaiting { id: Id, host: String },
    /// A retry already happened. The agent must stop.
    Stop { host: String },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignInCard {
    pub id: String,
    pub host: String,
    pub url: String,
    pub tab_id: Option<String>,
    pub reason: String,
    pub summary: String,
}

#[derive(Debug, Default)]
pub struct SignInDispatch {
    pub ticket_ids: Vec<Id>,
}

pub struct BrowserSignInService<'a> {
    pool: &'a PgPool,
}

impl<'a> BrowserSignInService<'a> {
    pub fn new(pool: &'a PgPool) -> Self {
        Self { pool }
    }

    pub async fn ask(&self, ask: SignInAsk) -> Result<SignInOutcome, SignInError> {
        self.expire_due().await?;
        let target = parse_sign_in_target(&ask.url)
            .ok_or_else(|| SignInError::Validation("Enter an http(s) address.".into()))?;
        let reason = ask.reason.trim();
        if reason.is_empty() {
            return Err(SignInError::Validation(
                "Say why a sign-in is needed.".into(),
            ));
        }
        if ask.chat_session_id.is_none() && ask.ticket_id.is_none() {
            return Err(SignInError::Validation(
                "Sign-in needs a chat or a ticket.".into(),
            ));
        }

        if let Some(existing) = self.pending_for_run(&ask, &target.host).await? {
            return Ok(SignInOutcome::AlreadyWaiting {
                id: existing,
                host: target.host,
            });
        }

        let previous = self.highest_attempt(&ask, &target.host).await?;
        let attempt = next_attempt(previous).map_err(|_| SignInOutcome::Stop {
            host: target.host.clone(),
        });
        let attempt = match attempt {
            Ok(n) => n,
            Err(stop) => return Ok(stop),
        };

        let id = Id::new();
        let summary = card_summary(&target.host);
        sqlx::query(
            r#"
            INSERT INTO browser_sign_in_requests (
                id, host, url, tab_id, reason, agent_id, run_id,
                chat_session_id, ticket_id, attempt, status, expires_at
            )
            VALUES (
                $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, 'pending',
                now() + ($11::int * interval '1 hour')
            )
            "#,
        )
        .bind(id)
        .bind(&target.host)
        .bind(&target.url)
        .bind(ask.tab_id.as_deref())
        .bind(reason)
        .bind(ask.agent_id)
        .bind(ask.run_id)
        .bind(ask.chat_session_id)
        .bind(ask.ticket_id)
        .bind(attempt)
        .bind(SIGN_IN_TTL_HOURS)
        .execute(self.pool)
        .await?;

        if let Some(session_id) = ask.chat_session_id {
            let message = ChatService::new(self.pool)
                .append_agent_message_with_proposals(
                    session_id,
                    ask.run_id,
                    &summary,
                    Some(json!({
                        "proposals": [{
                            "id": id,
                            "type": "browser_sign_in",
                            "status": "pending",
                            "summary": summary,
                            "url": target.url,
                            "host": target.host,
                            "tabId": ask.tab_id,
                            "reason": reason,
                        }]
                    })),
                )
                .await
                .map_err(|err| SignInError::Internal(err.to_string()))?;
            sqlx::query("UPDATE browser_sign_in_requests SET chat_message_id = $2 WHERE id = $1")
                .bind(id)
                .bind(message.id)
                .execute(self.pool)
                .await?;
        }

        if let Some(ticket_id) = ask.ticket_id {
            CommentService::new(self.pool)
                .create(
                    ticket_id,
                    AuthorType::System,
                    None,
                    &format!("{summary}. {reason}"),
                    CommentIntent::SystemEvent,
                    &[],
                    &[],
                )
                .await
                .map_err(|err| SignInError::Internal(err.to_string()))?;
            self.mark_ticket_needs_you(ticket_id, &target.host, &summary)
                .await?;
        }

        Ok(SignInOutcome::Waiting {
            id,
            host: target.host,
        })
    }

    pub async fn list_pending_for_ticket(
        &self,
        ticket_id: Id,
    ) -> Result<Vec<SignInCard>, SignInError> {
        self.expire_due().await?;
        let rows = sqlx::query(
            r#"
            SELECT id, host, url, tab_id, reason
            FROM browser_sign_in_requests
            WHERE ticket_id = $1 AND status = 'pending'
            ORDER BY created_at ASC
            "#,
        )
        .bind(ticket_id)
        .fetch_all(self.pool)
        .await?;
        Ok(rows.iter().map(card_from_row).collect())
    }

    /// Done on a card. Every pending request for that site is resolved.
    pub async fn complete(&self, id: Id) -> Result<SignInDispatch, SignInError> {
        self.expire_due().await?;
        let host = self.host_of_pending(id).await?;
        self.resolve_host(&host).await
    }

    /// Hand back while a tab for this address is showing.
    pub async fn hand_back(&self, url: &str) -> Result<SignInDispatch, SignInError> {
        self.expire_due().await?;
        let Some(target) = parse_sign_in_target(url) else {
            return Ok(SignInDispatch::default());
        };
        let pending: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM browser_sign_in_requests WHERE host = $1 AND status = 'pending'",
        )
        .bind(&target.host)
        .fetch_one(self.pool)
        .await?;
        if pending == 0 {
            return Ok(SignInDispatch::default());
        }
        self.resolve_host(&target.host).await
    }

    pub async fn cancel(&self, id: Id) -> Result<SignInDispatch, SignInError> {
        self.expire_due().await?;
        let row = sqlx::query(
            r#"
            UPDATE browser_sign_in_requests
            SET status = 'cancelled', resolved_at = now()
            WHERE id = $1 AND status = 'pending'
            RETURNING chat_message_id, ticket_id
            "#,
        )
        .bind(id)
        .fetch_optional(self.pool)
        .await?
        .ok_or(SignInError::NotFound)?;
        let message_id: Option<Id> = row.try_get("chat_message_id").ok().flatten();
        let ticket_id: Option<Id> = row.try_get("ticket_id").ok().flatten();
        if let Some(message_id) = message_id {
            self.set_card_status(message_id, id, "rejected", None)
                .await?;
        }
        let mut ticket_ids = Vec::new();
        if let Some(ticket_id) = ticket_id {
            if self.clear_needs_you_if_idle(ticket_id).await? {
                ticket_ids.push(ticket_id);
            }
        }
        Ok(SignInDispatch { ticket_ids })
    }

    /// Start follow-ups the person already approved, now that this run has stopped.
    pub async fn dispatch_after_run(
        &self,
        agent_id: Id,
        ticket_id: Option<Id>,
        chat_session_id: Option<Id>,
    ) -> Result<SignInDispatch, SignInError> {
        self.expire_due().await?;
        let rows = sqlx::query(
            r#"
            SELECT DISTINCT host
            FROM browser_sign_in_requests
            WHERE agent_id = $1
              AND status = 'ready'
              AND (
                ($2::varchar IS NOT NULL AND ticket_id = $2)
                OR ($3::varchar IS NOT NULL AND chat_session_id = $3)
              )
            "#,
        )
        .bind(agent_id)
        .bind(ticket_id)
        .bind(chat_session_id)
        .fetch_all(self.pool)
        .await?;
        let mut dispatch = SignInDispatch::default();
        for row in rows {
            let host: String = row.get("host");
            let part = self.dispatch_host(&host).await?;
            dispatch.ticket_ids.extend(part.ticket_ids);
        }
        Ok(dispatch)
    }

    async fn resolve_host(&self, host: &str) -> Result<SignInDispatch, SignInError> {
        let rows = sqlx::query(
            r#"
            UPDATE browser_sign_in_requests
            SET status = 'ready', resolved_at = now()
            WHERE host = $1 AND status = 'pending'
            RETURNING id, chat_message_id, ticket_id
            "#,
        )
        .bind(host)
        .fetch_all(self.pool)
        .await?;
        let mut ticket_ids = Vec::new();
        for row in &rows {
            let id: Id = row.get("id");
            let message_id: Option<Id> = row.try_get("chat_message_id").ok().flatten();
            if let Some(message_id) = message_id {
                self.set_card_status(message_id, id, "executed", None)
                    .await?;
            }
            let ticket_id: Option<Id> = row.try_get("ticket_id").ok().flatten();
            if let Some(ticket_id) = ticket_id {
                if self.clear_needs_you_if_idle(ticket_id).await? {
                    ticket_ids.push(ticket_id);
                }
            }
        }
        let mut dispatch = self.dispatch_host(host).await?;
        dispatch.ticket_ids.extend(ticket_ids);
        dispatch.ticket_ids.sort();
        dispatch.ticket_ids.dedup();
        Ok(dispatch)
    }

    async fn dispatch_host(&self, host: &str) -> Result<SignInDispatch, SignInError> {
        let rows = sqlx::query(
            r#"
            SELECT id, agent_id, run_id, chat_session_id, ticket_id, url, reason, attempt
            FROM browser_sign_in_requests
            WHERE host = $1 AND status = 'ready'
            ORDER BY attempt DESC, created_at DESC
            "#,
        )
        .bind(host)
        .fetch_all(self.pool)
        .await?;

        let mut seen = Vec::<(Id, Option<Id>, Option<Id>)>::new();
        let mut ticket_ids = Vec::new();
        for row in rows {
            let agent_id: Id = row.get("agent_id");
            let chat_session_id: Option<Id> = row.try_get("chat_session_id").ok().flatten();
            let ticket_id: Option<Id> = row.try_get("ticket_id").ok().flatten();
            let key = (agent_id, chat_session_id, ticket_id);
            if seen.contains(&key) {
                continue;
            }
            seen.push(key);
            if self
                .run_is_active(agent_id, ticket_id, chat_session_id)
                .await?
            {
                continue;
            }
            let url: String = row.get("url");
            let reason: String = row.get("reason");
            let attempt: i32 = row.get("attempt");
            let original = self.original_ask(ticket_id, chat_session_id).await?;
            let brief = follow_up_brief(host, &url, &reason, attempt, &original);
            let started = if let Some(session_id) = chat_session_id {
                self.start_chat_follow_up(session_id, &brief).await?
            } else if let Some(ticket_id) = ticket_id {
                self.start_ticket_follow_up(ticket_id, agent_id, &brief)
                    .await?
            } else {
                false
            };
            if started {
                sqlx::query(
                    r#"
                    UPDATE browser_sign_in_requests
                    SET status = 'resumed'
                    WHERE host = $1 AND status = 'ready' AND agent_id = $2
                      AND chat_session_id IS NOT DISTINCT FROM $3
                      AND ticket_id IS NOT DISTINCT FROM $4
                    "#,
                )
                .bind(host)
                .bind(agent_id)
                .bind(chat_session_id)
                .bind(ticket_id)
                .execute(self.pool)
                .await?;
                if let Some(ticket_id) = ticket_id {
                    ticket_ids.push(ticket_id);
                }
            }
        }
        Ok(SignInDispatch { ticket_ids })
    }

    async fn start_chat_follow_up(&self, session_id: Id, brief: &str) -> Result<bool, SignInError> {
        let session = ChatService::new(self.pool)
            .get_session_by_id(session_id)
            .await
            .map_err(|err| SignInError::Internal(err.to_string()))?;
        match ChatService::new(self.pool)
            .post_message(
                session_id,
                session.owner_user_id,
                brief,
                &[],
                None,
                Vec::new(),
            )
            .await
        {
            Ok(_) => Ok(true),
            Err(crate::services::chat_service::ChatError::ActiveRunExists) => Ok(false),
            Err(err) => Err(SignInError::Internal(err.to_string())),
        }
    }

    async fn start_ticket_follow_up(
        &self,
        ticket_id: Id,
        agent_id: Id,
        brief: &str,
    ) -> Result<bool, SignInError> {
        let comment = CommentService::new(self.pool)
            .create(
                ticket_id,
                AuthorType::System,
                None,
                brief,
                CommentIntent::SystemEvent,
                &[],
                &[],
            )
            .await
            .map_err(|err| SignInError::Internal(err.to_string()))?;
        match RunService::new(self.pool)
            .start_run_for_agent(
                ticket_id,
                agent_id,
                "work_on_ticket",
                StartRunOptions {
                    trigger_comment_id: Some(comment.id),
                    ..StartRunOptions::default()
                },
            )
            .await
        {
            Ok(_) => Ok(true),
            Err(crate::services::run_service::RunError::ActiveRunExists) => Ok(false),
            Err(err) => Err(SignInError::Internal(err.to_string())),
        }
    }

    async fn original_ask(
        &self,
        ticket_id: Option<Id>,
        chat_session_id: Option<Id>,
    ) -> Result<String, SignInError> {
        if let Some(ticket_id) = ticket_id {
            let ticket = TicketService::new(self.pool)
                .get(ticket_id)
                .await
                .map_err(|err| SignInError::Internal(err.to_string()))?;
            let title = ticket.ticket.title.trim();
            let description = ticket.ticket.description.trim();
            if description.is_empty() {
                return Ok(title.to_string());
            }
            return Ok(format!("{title}. {description}"));
        }
        if let Some(session_id) = chat_session_id {
            let body: Option<String> = sqlx::query_scalar(
                r#"
                SELECT body FROM chat_messages
                WHERE session_id = $1 AND role = 'human'
                ORDER BY seq ASC
                LIMIT 1
                "#,
            )
            .bind(session_id)
            .fetch_optional(self.pool)
            .await?;
            return Ok(body.unwrap_or_else(|| "The earlier chat.".into()));
        }
        Ok("The earlier work.".into())
    }

    async fn pending_for_run(
        &self,
        ask: &SignInAsk,
        host: &str,
    ) -> Result<Option<Id>, SignInError> {
        let id: Option<Id> = sqlx::query_scalar(
            r#"
            SELECT id FROM browser_sign_in_requests
            WHERE run_id = $1 AND host = $2 AND status = 'pending'
            LIMIT 1
            "#,
        )
        .bind(ask.run_id)
        .bind(host)
        .fetch_optional(self.pool)
        .await?;
        Ok(id)
    }

    async fn highest_attempt(&self, ask: &SignInAsk, host: &str) -> Result<i32, SignInError> {
        let max: Option<i32> = sqlx::query_scalar(
            r#"
            SELECT MAX(attempt) FROM browser_sign_in_requests
            WHERE agent_id = $1 AND host = $2
              AND status IN ('pending', 'ready', 'resumed')
              AND (
                ($3::varchar IS NOT NULL AND ticket_id = $3)
                OR ($4::varchar IS NOT NULL AND chat_session_id = $4)
              )
            "#,
        )
        .bind(ask.agent_id)
        .bind(host)
        .bind(ask.ticket_id)
        .bind(ask.chat_session_id)
        .fetch_one(self.pool)
        .await?;
        Ok(max.unwrap_or(0))
    }

    async fn host_of_pending(&self, id: Id) -> Result<String, SignInError> {
        let host: Option<String> = sqlx::query_scalar(
            "SELECT host FROM browser_sign_in_requests WHERE id = $1 AND status = 'pending'",
        )
        .bind(id)
        .fetch_optional(self.pool)
        .await?;
        host.ok_or(SignInError::NotFound)
    }

    async fn run_is_active(
        &self,
        agent_id: Id,
        ticket_id: Option<Id>,
        chat_session_id: Option<Id>,
    ) -> Result<bool, SignInError> {
        let active: bool = sqlx::query_scalar(
            r#"
            SELECT EXISTS (
                SELECT 1 FROM agent_runs
                WHERE agent_id = $1
                  AND status IN ('queued', 'running')
                  AND (
                    ($2::varchar IS NOT NULL AND ticket_id = $2)
                    OR ($3::varchar IS NOT NULL AND chat_session_id = $3)
                  )
            )
            "#,
        )
        .bind(agent_id)
        .bind(ticket_id)
        .bind(chat_session_id)
        .fetch_one(self.pool)
        .await?;
        Ok(active)
    }

    async fn mark_ticket_needs_you(
        &self,
        ticket_id: Id,
        host: &str,
        summary: &str,
    ) -> Result<(), SignInError> {
        let ticket = TicketService::new(self.pool)
            .get(ticket_id)
            .await
            .map_err(|err| SignInError::Internal(err.to_string()))?;
        TicketService::new(self.pool)
            .update_status(
                ticket_id,
                ticket.ticket.status,
                Some(Some(Substatus::WaitingForHuman)),
                Some(Some(json!({
                    "kind": KIND,
                    "reason": summary,
                    "host": host,
                }))),
            )
            .await
            .map_err(|err| SignInError::Internal(err.to_string()))?;
        Ok(())
    }

    async fn clear_needs_you_if_idle(&self, ticket_id: Id) -> Result<bool, SignInError> {
        let pending: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM browser_sign_in_requests WHERE ticket_id = $1 AND status = 'pending'",
        )
        .bind(ticket_id)
        .fetch_one(self.pool)
        .await?;
        if pending > 0 {
            return Ok(false);
        }
        let ticket = TicketService::new(self.pool)
            .get(ticket_id)
            .await
            .map_err(|err| SignInError::Internal(err.to_string()))?;
        let kind = ticket
            .ticket
            .substatus_metadata
            .as_ref()
            .and_then(|m| m.get("kind"))
            .and_then(|v| v.as_str());
        if kind != Some(KIND) {
            return Ok(false);
        }
        TicketService::new(self.pool)
            .update_status(ticket_id, ticket.ticket.status, Some(None), Some(None))
            .await
            .map_err(|err| SignInError::Internal(err.to_string()))?;
        Ok(true)
    }

    async fn set_card_status(
        &self,
        message_id: Id,
        request_id: Id,
        status: &str,
        summary: Option<&str>,
    ) -> Result<(), SignInError> {
        let meta: Option<Value> =
            sqlx::query_scalar("SELECT action_metadata FROM chat_messages WHERE id = $1")
                .bind(message_id)
                .fetch_optional(self.pool)
                .await?;
        let Some(mut meta) = meta else {
            return Ok(());
        };
        let request = request_id.to_string();
        if let Some(items) = meta.get_mut("proposals").and_then(|v| v.as_array_mut()) {
            for item in items {
                if item.get("id").and_then(|v| v.as_str()) == Some(request.as_str()) {
                    item["status"] = json!(status);
                    if let Some(summary) = summary {
                        item["summary"] = json!(summary);
                    }
                }
            }
        }
        sqlx::query("UPDATE chat_messages SET action_metadata = $2 WHERE id = $1")
            .bind(message_id)
            .bind(meta)
            .execute(self.pool)
            .await?;
        Ok(())
    }

    async fn expire_due(&self) -> Result<(), SignInError> {
        let rows = sqlx::query(
            r#"
            UPDATE browser_sign_in_requests
            SET status = 'expired', resolved_at = now()
            WHERE status = 'pending' AND expires_at <= now()
            RETURNING id, chat_message_id, ticket_id
            "#,
        )
        .fetch_all(self.pool)
        .await?;
        for row in rows {
            let id: Id = row.get("id");
            let message_id: Option<Id> = row.try_get("chat_message_id").ok().flatten();
            if let Some(message_id) = message_id {
                self.set_card_status(
                    message_id,
                    id,
                    "rejected",
                    Some("This sign-in request expired."),
                )
                .await?;
            }
            if let Some(ticket_id) = row.try_get("ticket_id").ok().flatten() {
                self.clear_needs_you_if_idle(ticket_id).await?;
            }
        }
        Ok(())
    }
}

fn card_from_row(row: &sqlx::postgres::PgRow) -> SignInCard {
    let host: String = row.get("host");
    SignInCard {
        id: row.get::<Id, _>("id").to_string(),
        summary: card_summary(&host),
        host,
        url: row.get("url"),
        tab_id: row.try_get("tab_id").ok().flatten(),
        reason: row.get("reason"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn chat_sign_in_waits_until_the_run_stops_then_continues() {
        let Ok(pool) = crate::db::shared_test_pool().await else {
            return;
        };
        let _ = crate::db::truncate_test_workspace(&pool).await;

        let agents = crate::services::agent_service::AgentService::new(&pool);
        let agent = agents
            .create(
                "Browser sign-in",
                "Operator",
                &[],
                "You browse.",
                Some("claude-code"),
                None,
                None,
                None,
                Some(true),
            )
            .await
            .expect("agent");
        let user_id = Id::new();
        sqlx::query(
            "INSERT INTO users (id, email, password_hash, role) VALUES ($1, $2, 'x', 'member')",
        )
        .bind(user_id)
        .bind(format!("sign-in-{user_id}@example.com"))
        .execute(&pool)
        .await
        .expect("user");
        let session_id = Id::new();
        sqlx::query(
            "INSERT INTO chat_sessions (id, owner_user_id, agent_id, status) VALUES ($1, $2, $3, 'active')",
        )
        .bind(session_id)
        .bind(user_id)
        .bind(agent.id)
        .execute(&pool)
        .await
        .expect("session");
        sqlx::query(
            "INSERT INTO chat_messages (id, session_id, seq, role, body) VALUES ($1, $2, 1, 'human', 'Read the draft')",
        )
        .bind(Id::new())
        .bind(session_id)
        .execute(&pool)
        .await
        .expect("human message");
        let run_id = Id::new();
        sqlx::query(
            r#"
            INSERT INTO agent_runs (
                id, chat_session_id, agent_id, job_type, status,
                sandbox_profile_id, context_profile
            )
            VALUES ($1, $2, $3, 'chat_turn', 'running', 'default', 'conversation')
            "#,
        )
        .bind(run_id)
        .bind(session_id)
        .bind(agent.id)
        .execute(&pool)
        .await
        .expect("run");

        let svc = BrowserSignInService::new(&pool);
        let outcome = svc
            .ask(SignInAsk {
                url: "https://user:secret@substack.com/inbox".into(),
                reason: "The draft is behind a login.".into(),
                tab_id: Some("tab-1".into()),
                agent_id: agent.id,
                run_id,
                chat_session_id: Some(session_id),
                ticket_id: None,
            })
            .await
            .expect("ask");
        let SignInOutcome::Waiting { id, host } = outcome else {
            panic!("expected a new request, got {outcome:?}");
        };
        assert_eq!(host, "substack.com");

        let stored_url: String =
            sqlx::query_scalar("SELECT url FROM browser_sign_in_requests WHERE id = $1")
                .bind(id)
                .fetch_one(&pool)
                .await
                .expect("url");
        assert!(!stored_url.contains("secret"));

        let again = svc
            .ask(SignInAsk {
                url: "https://substack.com/inbox".into(),
                reason: "Still the login.".into(),
                tab_id: None,
                agent_id: agent.id,
                run_id,
                chat_session_id: Some(session_id),
                ticket_id: None,
            })
            .await
            .expect("second ask");
        assert!(matches!(again, SignInOutcome::AlreadyWaiting { .. }));

        let early = svc.complete(id).await.expect("complete while running");
        assert!(early.ticket_ids.is_empty());
        let status: String =
            sqlx::query_scalar("SELECT status FROM browser_sign_in_requests WHERE id = $1")
                .bind(id)
                .fetch_one(&pool)
                .await
                .expect("status");
        assert_eq!(status, "ready");
        let runs: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM agent_runs WHERE chat_session_id = $1")
                .bind(session_id)
                .fetch_one(&pool)
                .await
                .expect("count");
        assert_eq!(runs, 1, "a running turn must not start another");

        sqlx::query("UPDATE agent_runs SET status = 'succeeded' WHERE id = $1")
            .bind(run_id)
            .execute(&pool)
            .await
            .expect("finish");
        svc.dispatch_after_run(agent.id, None, Some(session_id))
            .await
            .expect("dispatch");
        let runs: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM agent_runs WHERE chat_session_id = $1 AND status = 'queued'",
        )
        .bind(session_id)
        .fetch_one(&pool)
        .await
        .expect("queued");
        assert_eq!(runs, 1);
        let resumed: String =
            sqlx::query_scalar("SELECT status FROM browser_sign_in_requests WHERE id = $1")
                .bind(id)
                .fetch_one(&pool)
                .await
                .expect("resumed");
        assert_eq!(resumed, "resumed");
    }
}
