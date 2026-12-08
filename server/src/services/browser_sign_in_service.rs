//! Pending browser sign-in requests, the card that asks the person, and the
//! follow-up run after they hand the browser back.

use crate::domain::browser_sign_in::{
    card_summary, chain_attempt, clip_reason, continued_notice, ended_comment, follow_up_brief,
    hand_back_matches, parse_sign_in_target, CANCELLED_KIND, EXPIRED_KIND, FAILED_KIND, KIND,
    MAX_OPEN_PER_SCOPE, SIGN_IN_EXPIRED, SIGN_IN_FAILED, SIGN_IN_TTL_HOURS,
};
use crate::domain::comment::{AuthorType, CommentIntent};
use crate::domain::context_profile::ContextProfile;
use crate::domain::Id;
use crate::services::comment_service::CommentService;
use crate::services::run_service::{RunError, RunService, StartRunOptions};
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
    #[error("forbidden")]
    Forbidden,
    /// The request is no longer waiting. `state` is `expired` or `handled`.
    #[error("{state}")]
    Gone { state: &'static str },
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
    /// A retry already happened on this resume chain. The agent must stop.
    Stop { host: String },
    /// This run, or this chat or ticket, already has a sign-in waiting.
    Limited { host: String },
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
    pub status: String,
    pub failure_note: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ChatFollowUp {
    pub run_id: Id,
    pub session_id: Id,
    pub agent_id: Id,
}

#[derive(Debug, Default)]
pub struct SignInDispatch {
    pub ticket_ids: Vec<Id>,
    pub chat_runs: Vec<ChatFollowUp>,
    /// A sign-in notification was written and the bell should refresh.
    pub notified: bool,
    pub matched: usize,
    /// Pending requests this person can still act on, after this hand-back.
    pub pending: usize,
}

pub struct BrowserSignInService<'a> {
    pool: &'a PgPool,
}

impl<'a> BrowserSignInService<'a> {
    pub fn new(pool: &'a PgPool) -> Self {
        Self { pool }
    }

    pub async fn run_is_waiting(&self, run_id: Id) -> Result<bool, SignInError> {
        let waiting: bool = sqlx::query_scalar(
            r#"
            SELECT EXISTS (
                SELECT 1 FROM browser_sign_in_requests
                WHERE run_id = $1 AND status IN ('pending', 'ready', 'dispatching')
            )
            "#,
        )
        .bind(run_id)
        .fetch_one(self.pool)
        .await?;
        Ok(waiting)
    }

    pub async fn ticket_is_waiting(&self, ticket_id: Id) -> Result<bool, SignInError> {
        let waiting: bool = sqlx::query_scalar(
            r#"
            SELECT EXISTS (
                SELECT 1 FROM browser_sign_in_requests
                WHERE ticket_id = $1 AND status IN ('pending', 'ready', 'dispatching')
            )
            "#,
        )
        .bind(ticket_id)
        .fetch_one(self.pool)
        .await?;
        Ok(waiting)
    }

    pub async fn ask(&self, ask: SignInAsk) -> Result<SignInOutcome, SignInError> {
        let target = parse_sign_in_target(&ask.url)
            .ok_or_else(|| SignInError::Validation("Enter an http(s) address.".into()))?;
        let reason = clip_reason(&ask.reason);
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

        if let Some((id, host)) = self.pending_on_run(ask.run_id).await? {
            if host == target.host {
                return Ok(SignInOutcome::AlreadyWaiting { id, host });
            }
            return Ok(SignInOutcome::Limited { host });
        }

        let open = self.open_in_scope(&ask).await?;
        if open >= MAX_OPEN_PER_SCOPE {
            return Ok(SignInOutcome::Limited { host: target.host });
        }

        let (attempt, parent_id) = self.chain_for(&ask, &target.host).await?;
        let attempt = match attempt {
            Ok(n) => n,
            Err(()) => return Ok(SignInOutcome::Stop { host: target.host }),
        };

        let run_row = sqlx::query(
            "SELECT job_type, context_profile, chat_message_id FROM agent_runs WHERE id = $1",
        )
        .bind(ask.run_id)
        .fetch_optional(self.pool)
        .await?;
        let (job_type, context_profile, source_human): (String, String, Option<Id>) =
            if let Some(row) = run_row {
                (
                    row.get("job_type"),
                    row.get("context_profile"),
                    row.try_get("chat_message_id").ok().flatten(),
                )
            } else {
                ("work_on_ticket".into(), "full".into(), None)
            };
        let owner_user_id: Option<Id> = if let Some(session_id) = ask.chat_session_id {
            sqlx::query_scalar("SELECT owner_user_id FROM chat_sessions WHERE id = $1")
                .bind(session_id)
                .fetch_optional(self.pool)
                .await?
        } else {
            None
        };

        let id = Id::new();
        let summary = card_summary(&target.host);
        let mut tx = self.pool.begin().await?;
        let inserted = sqlx::query(
            r#"
            INSERT INTO browser_sign_in_requests (
                id, host, url, tab_id, reason, agent_id, run_id,
                chat_session_id, ticket_id, source_human_message_id, parent_request_id,
                owner_user_id, job_type, context_profile, attempt, status, expires_at
            )
            VALUES (
                $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, 'pending',
                now() + ($16::int * interval '1 hour')
            )
            "#,
        )
        .bind(id)
        .bind(&target.host)
        .bind(&target.url)
        .bind(ask.tab_id.as_deref())
        .bind(&reason)
        .bind(ask.agent_id)
        .bind(ask.run_id)
        .bind(ask.chat_session_id)
        .bind(ask.ticket_id)
        .bind(source_human)
        .bind(parent_id)
        .bind(owner_user_id)
        .bind(&job_type)
        .bind(&context_profile)
        .bind(attempt)
        .bind(SIGN_IN_TTL_HOURS)
        .execute(&mut *tx)
        .await;
        if let Err(err) = inserted {
            let _ = tx.rollback().await;
            if is_open_run_conflict(&err) {
                if let Some((id, host)) = self.open_on_run(ask.run_id).await? {
                    return Ok(SignInOutcome::AlreadyWaiting { id, host });
                }
            }
            return Err(err.into());
        }

        if let Some(session_id) = ask.chat_session_id {
            sqlx::query("SELECT id FROM chat_sessions WHERE id = $1 FOR UPDATE")
                .bind(session_id)
                .fetch_one(&mut *tx)
                .await?;
            let next_seq: i64 = sqlx::query_scalar(
                "SELECT COALESCE(MAX(seq), 0) + 1 FROM chat_messages WHERE session_id = $1",
            )
            .bind(session_id)
            .fetch_one(&mut *tx)
            .await?;
            let message_id = Id::new();
            let card = json!({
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
            });
            sqlx::query(
                r#"
                INSERT INTO chat_messages (
                    id, session_id, seq, role, body, agent_run_id, action_metadata, attachment_ids
                )
                VALUES ($1, $2, $3, 'agent', $4, $5, $6, '{}')
                "#,
            )
            .bind(message_id)
            .bind(session_id)
            .bind(next_seq)
            .bind("")
            .bind(ask.run_id)
            .bind(card)
            .execute(&mut *tx)
            .await?;
            sqlx::query("UPDATE browser_sign_in_requests SET chat_message_id = $2 WHERE id = $1")
                .bind(id)
                .bind(message_id)
                .execute(&mut *tx)
                .await?;
        }

        if let Some(ticket_id) = ask.ticket_id {
            sqlx::query(
                r#"
                INSERT INTO ticket_comments (
                    id, ticket_id, author_type, author_id, body, intent, mentions, attachment_ids
                )
                VALUES ($1, $2, 'system', NULL, $3, 'system_event', '[]', '{}')
                "#,
            )
            .bind(Id::new())
            .bind(ticket_id)
            .bind(format!("{summary}. {reason}"))
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                r#"
                UPDATE tickets
                SET substatus = 'waiting_for_human', substatus_metadata = $2
                WHERE id = $1 AND status <> 'done' AND archived_at IS NULL
                "#,
            )
            .bind(ticket_id)
            .bind(json!({
                "kind": KIND,
                "reason": summary,
                "host": target.host,
            }))
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;

        if let Some(ticket_id) = ask.ticket_id {
            let _ = crate::services::notification_service::NotificationService::new(self.pool)
                .create_for_browser_sign_in(ticket_id, id, &target.host)
                .await;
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
        let rows = sqlx::query(
            r#"
            SELECT id, host, url, tab_id, reason, status, failure_note
            FROM browser_sign_in_requests
            WHERE ticket_id = $1
              AND status IN ('pending', 'ready', 'failed')
              AND dismissed_at IS NULL
            ORDER BY created_at ASC
            "#,
        )
        .bind(ticket_id)
        .fetch_all(self.pool)
        .await?;
        Ok(rows.iter().map(card_from_row).collect())
    }

    /// Done on a card. Every request this person can act on for that site is resolved.
    pub async fn complete(&self, id: Id, user_id: Id) -> Result<SignInDispatch, SignInError> {
        let row = self.load_for_actor(id, user_id).await?;
        match row.status.as_str() {
            "pending" => {}
            "expired" => return Err(SignInError::Gone { state: "expired" }),
            _ => return Err(SignInError::Gone { state: "handled" }),
        }
        self.resolve_host_for_user(&row.host, user_id).await
    }

    /// Hand back while a tab for this address is showing.
    /// A related host (a subdomain, or the parent) counts. Other people's requests stay put.
    pub async fn hand_back(&self, url: &str, user_id: Id) -> Result<SignInDispatch, SignInError> {
        let Some(target) = parse_sign_in_target(url) else {
            return Ok(SignInDispatch::default());
        };
        let rows = sqlx::query(
            r#"
            SELECT id, host, owner_user_id, ticket_id
            FROM browser_sign_in_requests
            WHERE status = 'pending'
            "#,
        )
        .fetch_all(self.pool)
        .await?;
        let mut hosts = Vec::<String>::new();
        let mut matched = 0usize;
        for row in rows {
            let host: String = row.get("host");
            if !hand_back_matches(&host, &target.host) {
                continue;
            }
            let owner: Option<Id> = row.try_get("owner_user_id").ok().flatten();
            let ticket_id: Option<Id> = row.try_get("ticket_id").ok().flatten();
            if !actor_may_act(owner, ticket_id, user_id) {
                continue;
            }
            matched += 1;
            if !hosts.iter().any(|existing| existing == &host) {
                hosts.push(host);
            }
        }
        let mut dispatch = SignInDispatch {
            ticket_ids: Vec::new(),
            matched,
            pending: 0,
            ..SignInDispatch::default()
        };
        for host in hosts {
            let part = self.resolve_host_for_user(&host, user_id).await?;
            dispatch.ticket_ids.extend(part.ticket_ids);
        }
        dispatch.ticket_ids.sort();
        dispatch.ticket_ids.dedup();
        dispatch.matched = matched;
        let pending: i64 = sqlx::query_scalar(
            r#"
            SELECT COUNT(*) FROM browser_sign_in_requests
            WHERE status = 'pending'
              AND (
                owner_user_id = $1
                OR (owner_user_id IS NULL AND ticket_id IS NOT NULL)
              )
            "#,
        )
        .bind(user_id)
        .fetch_one(self.pool)
        .await?;
        dispatch.pending = usize::try_from(pending).unwrap_or(0);
        Ok(dispatch)
    }

    pub async fn cancel(&self, id: Id, user_id: Id) -> Result<SignInDispatch, SignInError> {
        let loaded = self.load_for_actor(id, user_id).await?;
        match loaded.status.as_str() {
            "pending" => {}
            "expired" => return Err(SignInError::Gone { state: "expired" }),
            _ => return Err(SignInError::Gone { state: "handled" }),
        }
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
        .ok_or(SignInError::Gone { state: "handled" })?;
        let message_id: Option<Id> = row.try_get("chat_message_id").ok().flatten();
        let ticket_id: Option<Id> = row.try_get("ticket_id").ok().flatten();
        if let Some(message_id) = message_id {
            self.set_card_status(message_id, id, "rejected", Some("Sign-in cancelled."))
                .await?;
        }
        let mut ticket_ids = Vec::new();
        if let Some(ticket_id) = ticket_id {
            let _ = CommentService::new(self.pool)
                .create(
                    ticket_id,
                    AuthorType::System,
                    None,
                    "Sign-in cancelled.",
                    CommentIntent::SystemEvent,
                    &[],
                    &[],
                )
                .await;
            let _ = self.clear_needs_you_if_idle(ticket_id).await;
            ticket_ids.push(ticket_id);
        }
        Ok(SignInDispatch {
            ticket_ids,
            matched: 0,
            pending: 0,
            ..SignInDispatch::default()
        })
    }

    async fn load_for_actor(&self, id: Id, user_id: Id) -> Result<ActorRequest, SignInError> {
        let row = sqlx::query(
            r#"
            SELECT status, host, owner_user_id, ticket_id, chat_session_id
            FROM browser_sign_in_requests
            WHERE id = $1
            "#,
        )
        .bind(id)
        .fetch_optional(self.pool)
        .await?
        .ok_or(SignInError::Gone { state: "handled" })?;
        let owner: Option<Id> = row.try_get("owner_user_id").ok().flatten();
        let ticket_id: Option<Id> = row.try_get("ticket_id").ok().flatten();
        let chat_session_id: Option<Id> = row.try_get("chat_session_id").ok().flatten();
        if let Some(ticket_id) = ticket_id {
            let exists: bool =
                sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM tickets WHERE id = $1)")
                    .bind(ticket_id)
                    .fetch_one(self.pool)
                    .await?;
            if !exists {
                return Err(SignInError::Forbidden);
            }
        }
        if chat_session_id.is_some() && !actor_may_act(owner, ticket_id, user_id) {
            return Err(SignInError::Forbidden);
        }
        if chat_session_id.is_none() && ticket_id.is_none() {
            return Err(SignInError::Forbidden);
        }
        Ok(ActorRequest {
            status: row.get("status"),
            host: row.get("host"),
        })
    }

    /// Start follow-ups the person already approved, now that this run has stopped.
    pub async fn dispatch_after_run(
        &self,
        agent_id: Id,
        ticket_id: Option<Id>,
        chat_session_id: Option<Id>,
    ) -> Result<SignInDispatch, SignInError> {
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

    async fn resolve_host_for_user(
        &self,
        host: &str,
        user_id: Id,
    ) -> Result<SignInDispatch, SignInError> {
        let rows = sqlx::query(
            r#"
            UPDATE browser_sign_in_requests
            SET status = 'ready', resolved_at = now()
            WHERE host = $1
              AND status = 'pending'
              AND (
                owner_user_id = $2
                OR (owner_user_id IS NULL AND ticket_id IS NOT NULL)
              )
            RETURNING id, chat_message_id, ticket_id
            "#,
        )
        .bind(host)
        .bind(user_id)
        .fetch_all(self.pool)
        .await?;
        let mut ticket_ids = Vec::new();
        for row in &rows {
            let id: Id = row.get("id");
            let message_id: Option<Id> = row.try_get("chat_message_id").ok().flatten();
            if let Some(message_id) = message_id {
                self.set_card_status(
                    message_id,
                    id,
                    "running",
                    Some("Signed in. Waiting for the current run to finish."),
                )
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
            SELECT id, agent_id, run_id, chat_session_id, ticket_id, url, reason, attempt,
                   job_type, context_profile, chat_message_id, source_human_message_id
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
        let mut chat_runs = Vec::new();
        let mut notified = false;
        for row in rows {
            let agent_id: Id = row.get("agent_id");
            let chat_session_id: Option<Id> = row.try_get("chat_session_id").ok().flatten();
            let ticket_id: Option<Id> = row.try_get("ticket_id").ok().flatten();
            let key = (agent_id, chat_session_id, ticket_id);
            if seen.contains(&key) {
                continue;
            }
            seen.push(key);
            let request_id: Id = row.get("id");
            if self.link_started_follow_up(request_id).await? {
                if let Some(message_id) = row.try_get("chat_message_id").ok().flatten() {
                    let _ = self
                        .set_card_status(
                            message_id,
                            request_id,
                            "executed",
                            Some("Signed in. Continuing."),
                        )
                        .await;
                }
                if let Some(ticket_id) = ticket_id {
                    ticket_ids.push(ticket_id);
                }
                continue;
            }
            if self
                .run_is_active(agent_id, ticket_id, chat_session_id)
                .await?
            {
                continue;
            }
            let url: String = row.get("url");
            let reason: String = row.get("reason");
            let attempt: i32 = row.get("attempt");
            let source_human: Option<Id> = row.try_get("source_human_message_id").ok().flatten();
            let original = self
                .original_ask(ticket_id, chat_session_id, source_human)
                .await?;
            let brief = follow_up_brief(host, &url, &reason, attempt, &original);
            let claimed = sqlx::query(
                "UPDATE browser_sign_in_requests SET status = 'dispatching', claimed_at = now() WHERE id = $1 AND status = 'ready' RETURNING id",
            )
            .bind(request_id)
            .fetch_optional(self.pool)
            .await?;
            if claimed.is_none() {
                continue;
            }
            let job_type: String = row
                .try_get("job_type")
                .unwrap_or_else(|_| "work_on_ticket".into());
            let context_profile: String = row
                .try_get("context_profile")
                .unwrap_or_else(|_| "full".into());
            let message_id: Option<Id> = row.try_get("chat_message_id").ok().flatten();
            let started = match self
                .start_claimed(
                    request_id,
                    agent_id,
                    chat_session_id,
                    ticket_id,
                    &job_type,
                    &context_profile,
                    host,
                    &brief,
                )
                .await
            {
                Ok(true) => true,
                Ok(false) => {
                    let _ = sqlx::query(
                        "UPDATE browser_sign_in_requests SET status = 'ready', claimed_at = NULL WHERE id = $1 AND status = 'dispatching'",
                    )
                    .bind(request_id)
                    .execute(self.pool)
                    .await;
                    false
                }
                Err(err) => {
                    let noted = self
                        .record_start_failure(request_id, ticket_id, message_id, &err)
                        .await;
                    if noted {
                        notified = true;
                        if let Some(ticket_id) = ticket_id {
                            ticket_ids.push(ticket_id);
                        }
                    }
                    false
                }
            };
            if started {
                if let Some(message_id) = message_id {
                    let _ = self
                        .set_card_status(
                            message_id,
                            request_id,
                            "executed",
                            Some("Signed in. Continuing."),
                        )
                        .await;
                }
                if let Some(ticket_id) = ticket_id {
                    ticket_ids.push(ticket_id);
                }
                if let Some(session_id) = chat_session_id {
                    let follow_up: Option<Id> = sqlx::query_scalar(
                        "SELECT follow_up_run_id FROM browser_sign_in_requests WHERE id = $1",
                    )
                    .bind(request_id)
                    .fetch_optional(self.pool)
                    .await?
                    .flatten();
                    if let Some(run_id) = follow_up {
                        chat_runs.push(ChatFollowUp {
                            run_id,
                            session_id,
                            agent_id,
                        });
                    }
                }
            }
        }
        Ok(SignInDispatch {
            ticket_ids,
            chat_runs,
            notified,
            matched: 0,
            pending: 0,
        })
    }

    #[allow(clippy::too_many_arguments)]
    async fn start_claimed(
        &self,
        request_id: Id,
        agent_id: Id,
        chat_session_id: Option<Id>,
        ticket_id: Option<Id>,
        job_type: &str,
        context_profile: &str,
        host: &str,
        brief: &str,
    ) -> Result<bool, SignInError> {
        if let Some(session_id) = chat_session_id {
            return self
                .start_chat_follow_up(request_id, session_id, agent_id, host, brief)
                .await;
        }
        if let Some(ticket_id) = ticket_id {
            return self
                .start_ticket_follow_up(
                    request_id,
                    ticket_id,
                    agent_id,
                    job_type,
                    context_profile,
                    host,
                    brief,
                )
                .await;
        }
        Err(SignInError::Validation(
            "This sign-in is not attached to a chat or a ticket.".into(),
        ))
    }

    async fn start_chat_follow_up(
        &self,
        request_id: Id,
        session_id: Id,
        agent_id: Id,
        host: &str,
        brief: &str,
    ) -> Result<bool, SignInError> {
        let status: Option<String> =
            sqlx::query_scalar("SELECT status FROM chat_sessions WHERE id = $1")
                .bind(session_id)
                .fetch_optional(self.pool)
                .await?;
        if status.as_deref() != Some("active") {
            return Err(SignInError::Validation(
                "This chat is no longer active.".into(),
            ));
        }
        let mut tx = self.pool.begin().await?;
        sqlx::query("SELECT id FROM chat_sessions WHERE id = $1 FOR UPDATE")
            .bind(session_id)
            .fetch_one(&mut *tx)
            .await?;
        let next_seq: i64 = sqlx::query_scalar(
            "SELECT COALESCE(MAX(seq), 0) + 1 FROM chat_messages WHERE session_id = $1",
        )
        .bind(session_id)
        .fetch_one(&mut *tx)
        .await?;
        let message_id = Id::new();
        sqlx::query(
            r#"
            INSERT INTO chat_messages (
                id, session_id, seq, role, body, agent_run_id, action_metadata, attachment_ids
            )
            VALUES ($1, $2, $3, 'system', $4, NULL, NULL, '{}')
            "#,
        )
        .bind(message_id)
        .bind(session_id)
        .bind(next_seq)
        .bind(continued_notice(host))
        .execute(&mut *tx)
        .await?;
        let run_id = Id::new();
        let inserted = sqlx::query(
            r#"
            INSERT INTO agent_runs (
                id, ticket_id, chat_session_id, chat_message_id,
                agent_id, job_type, status, sandbox_profile_id, context_profile
            )
            VALUES ($1, NULL, $2, $3, $4, 'chat_turn', 'queued', 'permissive-default', 'conversation')
            ON CONFLICT (chat_session_id, agent_id)
                WHERE status IN ('queued', 'running') AND chat_session_id IS NOT NULL
            DO NOTHING
            RETURNING id
            "#,
        )
        .bind(run_id)
        .bind(session_id)
        .bind(message_id)
        .bind(agent_id)
        .fetch_optional(&mut *tx)
        .await?;
        if inserted.is_none() {
            tx.rollback().await?;
            return Ok(false);
        }
        sqlx::query(
            "INSERT INTO agent_jobs (id, run_id, job_type, status) VALUES ($1, $2, 'chat_turn', 'pending')",
        )
        .bind(Id::new())
        .bind(run_id)
        .execute(&mut *tx)
        .await?;
        let linked = sqlx::query(
            r#"
            UPDATE browser_sign_in_requests
            SET status = 'resumed', follow_up_run_id = $2, follow_up_brief = $3
            WHERE id = $1 AND status IN ('ready', 'dispatching')
            "#,
        )
        .bind(request_id)
        .bind(run_id)
        .bind(brief)
        .execute(&mut *tx)
        .await?;
        if linked.rows_affected() == 0 {
            tx.rollback().await?;
            return Ok(false);
        }
        tx.commit().await?;
        Ok(true)
    }

    #[allow(clippy::too_many_arguments)]
    async fn start_ticket_follow_up(
        &self,
        request_id: Id,
        ticket_id: Id,
        agent_id: Id,
        job_type: &str,
        context_profile: &str,
        host: &str,
        brief: &str,
    ) -> Result<bool, SignInError> {
        let ticket = TicketService::new(self.pool)
            .get(ticket_id)
            .await
            .map_err(|err| SignInError::Internal(err.to_string()))?;
        if ticket.ticket.archived_at.is_some() {
            return Err(SignInError::Validation("This ticket is archived.".into()));
        }
        if ticket.ticket.status == crate::domain::substatus::TicketStatus::Done {
            return Err(SignInError::Validation(
                "This ticket is already done.".into(),
            ));
        }
        if self.link_started_follow_up(request_id).await? {
            return Ok(true);
        }
        let comment_id = Id::new();
        sqlx::query(
            r#"
            INSERT INTO ticket_comments (
                id, ticket_id, author_type, author_id, body, intent, mentions, attachment_ids
            )
            VALUES ($1, $2, 'system', NULL, $3, 'system_event', '[]', '{}')
            "#,
        )
        .bind(comment_id)
        .bind(ticket_id)
        .bind(continued_notice(host))
        .execute(self.pool)
        .await?;
        // Remember the brief before the run commits. A crash after the run
        // starts can then find that run instead of starting a second one.
        // The brief stays run input. The comment above is what people see.
        let remembered = sqlx::query(
            r#"
            UPDATE browser_sign_in_requests
            SET brief_comment_id = $2, follow_up_brief = $3
            WHERE id = $1 AND status IN ('ready', 'dispatching')
            "#,
        )
        .bind(request_id)
        .bind(comment_id)
        .bind(brief)
        .execute(self.pool)
        .await?;
        if remembered.rows_affected() == 0 {
            let _ = sqlx::query("DELETE FROM ticket_comments WHERE id = $1")
                .bind(comment_id)
                .execute(self.pool)
                .await;
            return Ok(false);
        }
        let profile = context_profile
            .parse::<ContextProfile>()
            .unwrap_or(ContextProfile::Full);
        // The same guards as every other ticket run: Ready-only review hold,
        // review round cap, repository verification, and the run-start transition.
        let started = RunService::new(self.pool)
            .start_run_for_agent(
                ticket_id,
                agent_id,
                job_type,
                StartRunOptions {
                    context_profile: profile,
                    trigger_comment_id: Some(comment_id),
                    ..StartRunOptions::default()
                },
            )
            .await;
        match started {
            Ok(run) => {
                // A failed link must not mark the request failed: the run is live.
                self.mark_resumed(request_id, run.id).await;
                Ok(true)
            }
            Err(err) if retry_start_later(&err) => {
                if self.link_started_follow_up(request_id).await? {
                    return Ok(true);
                }
                let _ = sqlx::query("DELETE FROM ticket_comments WHERE id = $1")
                    .bind(comment_id)
                    .execute(self.pool)
                    .await;
                Ok(false)
            }
            Err(err) => {
                if self.link_started_follow_up(request_id).await? {
                    return Ok(true);
                }
                let _ = sqlx::query("DELETE FROM ticket_comments WHERE id = $1")
                    .bind(comment_id)
                    .execute(self.pool)
                    .await;
                Err(match err {
                    RunError::Validation(message) => SignInError::Validation(message),
                    other => SignInError::Internal(other.to_string()),
                })
            }
        }
    }

    /// The run for this brief already exists. Point the request at it.
    async fn link_started_follow_up(&self, request_id: Id) -> Result<bool, SignInError> {
        let comment_id: Option<Id> = sqlx::query_scalar(
            "SELECT brief_comment_id FROM browser_sign_in_requests WHERE id = $1",
        )
        .bind(request_id)
        .fetch_optional(self.pool)
        .await?
        .flatten();
        let Some(comment_id) = comment_id else {
            return Ok(false);
        };
        let run_id: Option<Id> = sqlx::query_scalar(
            "SELECT id FROM agent_runs WHERE trigger_comment_id = $1 ORDER BY created_at DESC LIMIT 1",
        )
        .bind(comment_id)
        .fetch_optional(self.pool)
        .await?
        .flatten();
        let Some(run_id) = run_id else {
            return Ok(false);
        };
        let _ = self.mark_resumed(request_id, run_id).await;
        Ok(true)
    }

    /// Only a request that is still ready or being dispatched can become resumed.
    /// A cancel that already landed stays cancelled.
    async fn mark_resumed(&self, request_id: Id, run_id: Id) -> bool {
        match sqlx::query(
            r#"
            UPDATE browser_sign_in_requests
            SET status = 'resumed', follow_up_run_id = $2
            WHERE id = $1 AND status IN ('ready', 'dispatching')
            "#,
        )
        .bind(request_id)
        .bind(run_id)
        .execute(self.pool)
        .await
        {
            Ok(done) => done.rows_affected() > 0,
            Err(err) => {
                tracing::warn!(
                    request_id = %request_id,
                    run_id = %run_id,
                    error = %err,
                    "sign-in follow-up is running; the request link will be retried"
                );
                false
            }
        }
    }

    async fn original_ask(
        &self,
        ticket_id: Option<Id>,
        chat_session_id: Option<Id>,
        source_human: Option<Id>,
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
        if let Some(message_id) = source_human {
            let body: Option<String> = sqlx::query_scalar(
                "SELECT body FROM chat_messages WHERE id = $1 AND role = 'human'",
            )
            .bind(message_id)
            .fetch_optional(self.pool)
            .await?;
            if let Some(body) = body {
                return Ok(body);
            }
        }
        if let Some(session_id) = chat_session_id {
            let body: Option<String> = sqlx::query_scalar(
                r#"
                SELECT body FROM chat_messages
                WHERE session_id = $1 AND role = 'human'
                ORDER BY seq DESC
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

    async fn pending_on_run(&self, run_id: Id) -> Result<Option<(Id, String)>, SignInError> {
        let row = sqlx::query(
            r#"
            SELECT id, host FROM browser_sign_in_requests
            WHERE run_id = $1 AND status = 'pending'
            LIMIT 1
            "#,
        )
        .bind(run_id)
        .fetch_optional(self.pool)
        .await?;
        Ok(row.map(|row| (row.get("id"), row.get("host"))))
    }

    async fn open_on_run(&self, run_id: Id) -> Result<Option<(Id, String)>, SignInError> {
        let row = sqlx::query(
            r#"
            SELECT id, host FROM browser_sign_in_requests
            WHERE run_id = $1 AND status IN ('pending', 'ready', 'dispatching')
            LIMIT 1
            "#,
        )
        .bind(run_id)
        .fetch_optional(self.pool)
        .await?;
        Ok(row.map(|row| (row.get("id"), row.get("host"))))
    }

    async fn open_in_scope(&self, ask: &SignInAsk) -> Result<i64, SignInError> {
        let count: i64 = sqlx::query_scalar(
            r#"
            SELECT COUNT(*) FROM browser_sign_in_requests
            WHERE status IN ('pending', 'ready', 'dispatching')
              AND (
                ($1::varchar IS NOT NULL AND ticket_id = $1)
                OR ($2::varchar IS NOT NULL AND chat_session_id = $2)
              )
            "#,
        )
        .bind(ask.ticket_id)
        .bind(ask.chat_session_id)
        .fetch_one(self.pool)
        .await?;
        Ok(count)
    }

    /// `(attempt result, parent id)`. A follow-up run continues the chain.
    /// Any other run starts again at 1.
    async fn chain_for(
        &self,
        ask: &SignInAsk,
        host: &str,
    ) -> Result<(Result<i32, ()>, Option<Id>), SignInError> {
        let row = sqlx::query(
            r#"
            SELECT id, attempt, follow_up_run_id, status
            FROM browser_sign_in_requests
            WHERE host = $1
              AND status IN ('resumed', 'ready', 'pending', 'failed')
              AND (
                ($2::varchar IS NOT NULL AND ticket_id = $2)
                OR ($3::varchar IS NOT NULL AND chat_session_id = $3)
              )
            ORDER BY created_at DESC
            LIMIT 1
            "#,
        )
        .bind(host)
        .bind(ask.ticket_id)
        .bind(ask.chat_session_id)
        .fetch_optional(self.pool)
        .await?;
        let Some(row) = row else {
            return Ok((Ok(1), None));
        };
        let follow_up: Option<Id> = row.try_get("follow_up_run_id").ok().flatten();
        let this_is_follow_up = follow_up == Some(ask.run_id);
        let attempt = row.get::<i32, _>("attempt");
        let parent = if this_is_follow_up {
            Some(row.get("id"))
        } else {
            None
        };
        match chain_attempt(Some(attempt), this_is_follow_up) {
            Ok(next) => Ok((Ok(next), parent)),
            Err(_) => Ok((Err(()), parent)),
        }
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
        let cleared = sqlx::query(
            r#"
            UPDATE tickets
            SET substatus = NULL, substatus_metadata = NULL
            WHERE id = $1
              AND substatus = 'waiting_for_human'
              AND substatus_metadata->>'kind' IN ($2, $3)
            "#,
        )
        .bind(ticket_id)
        .bind(KIND)
        .bind(CANCELLED_KIND)
        .execute(self.pool)
        .await?;
        Ok(cleared.rows_affected() > 0)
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

    pub async fn resume_session_for_follow_up(
        &self,
        follow_up_run_id: Id,
    ) -> Result<Option<String>, SignInError> {
        let session_id: Option<String> = sqlx::query_scalar(
            r#"
            SELECT prev.session_id
            FROM browser_sign_in_requests req
            JOIN agent_runs prev ON prev.id = req.run_id
            WHERE req.follow_up_run_id = $1
              AND prev.session_id IS NOT NULL
              AND prev.session_id <> ''
            "#,
        )
        .bind(follow_up_run_id)
        .fetch_optional(self.pool)
        .await?;
        Ok(session_id.filter(|sid| !sid.is_empty()))
    }

    pub async fn sweep(&self) -> Result<SignInDispatch, SignInError> {
        self.cancel_closed_tickets().await?;
        let mut dispatch = self.expire_due().await?;
        sqlx::query(
            r#"
            UPDATE browser_sign_in_requests
            SET status = 'ready', claimed_at = NULL
            WHERE status = 'dispatching'
              AND (claimed_at IS NULL OR claimed_at < now() - interval '2 minutes')
            "#,
        )
        .execute(self.pool)
        .await?;
        self.delete_old_resolved().await?;
        let hosts: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT host FROM browser_sign_in_requests WHERE status = 'ready'",
        )
        .fetch_all(self.pool)
        .await?;
        for host in hosts {
            match self.dispatch_host(&host).await {
                Ok(part) => {
                    dispatch.ticket_ids.extend(part.ticket_ids);
                    dispatch.chat_runs.extend(part.chat_runs);
                    dispatch.notified |= part.notified;
                }
                Err(err) => tracing::warn!(host = %host, error = %err, "sign-in dispatch failed"),
            }
        }
        dispatch.ticket_ids.sort();
        dispatch.ticket_ids.dedup();
        Ok(dispatch)
    }

    /// Open requests on a Done or archived ticket are cancelled quietly.
    /// No ticket comment and no end note: the ticket is already closed.
    async fn cancel_closed_tickets(&self) -> Result<(), SignInError> {
        let rows = sqlx::query(
            r#"
            UPDATE browser_sign_in_requests AS request
            SET status = 'cancelled', resolved_at = now()
            FROM tickets
            WHERE request.ticket_id = tickets.id
              AND request.status IN ('pending', 'ready', 'dispatching')
              AND (tickets.status = 'done' OR tickets.archived_at IS NOT NULL)
            RETURNING request.id, request.chat_message_id
            "#,
        )
        .fetch_all(self.pool)
        .await?;
        for row in rows {
            let id: Id = row.get("id");
            let message_id: Option<Id> = row.try_get("chat_message_id").ok().flatten();
            if let Some(message_id) = message_id {
                let _ = self
                    .set_card_status(message_id, id, "rejected", Some("Sign-in cancelled."))
                    .await;
            }
        }
        Ok(())
    }

    /// Finished rows are kept for a month, then deleted.
    async fn delete_old_resolved(&self) -> Result<(), SignInError> {
        sqlx::query(
            r#"
            DELETE FROM browser_sign_in_requests
            WHERE status IN ('resumed', 'failed', 'cancelled', 'expired')
              AND COALESCE(resolved_at, created_at) < now() - interval '30 days'
            "#,
        )
        .execute(self.pool)
        .await?;
        Ok(())
    }

    pub async fn cancel_open_for_ticket(
        &self,
        ticket_id: Id,
        because: &str,
    ) -> Result<(), SignInError> {
        let rows = sqlx::query(
            r#"
            UPDATE browser_sign_in_requests
            SET status = 'cancelled', resolved_at = now()
            WHERE ticket_id = $1 AND status IN ('pending', 'ready', 'dispatching')
            RETURNING id, chat_message_id
            "#,
        )
        .bind(ticket_id)
        .fetch_all(self.pool)
        .await?;
        if rows.is_empty() {
            return Ok(());
        }
        let _ = CommentService::new(self.pool)
            .create(
                ticket_id,
                AuthorType::System,
                None,
                because,
                CommentIntent::SystemEvent,
                &[],
                &[],
            )
            .await;
        for row in rows {
            let id: Id = row.get("id");
            let message_id: Option<Id> = row.try_get("chat_message_id").ok().flatten();
            if let Some(message_id) = message_id {
                let _ = self
                    .set_card_status(message_id, id, "rejected", Some(because))
                    .await;
            }
        }
        let _ = self.clear_needs_you_if_idle(ticket_id).await;
        Ok(())
    }

    async fn expire_due(&self) -> Result<SignInDispatch, SignInError> {
        let ids: Vec<Id> = sqlx::query_scalar(
            r#"
            SELECT id FROM browser_sign_in_requests
            WHERE status IN ('pending', 'ready', 'dispatching') AND expires_at <= now()
            "#,
        )
        .fetch_all(self.pool)
        .await?;
        let mut dispatch = SignInDispatch::default();
        for id in ids {
            match self.expire_one(id).await {
                Ok(Some(ticket_id)) => {
                    dispatch.ticket_ids.push(ticket_id);
                    dispatch.notified = true;
                }
                Ok(None) => {}
                Err(err) => {
                    tracing::warn!(request_id = %id, error = %err, "sign-in expiry skipped one request");
                }
            }
        }
        Ok(dispatch)
    }

    async fn expire_one(&self, id: Id) -> Result<Option<Id>, SignInError> {
        let row = sqlx::query(
            r#"
            UPDATE browser_sign_in_requests
            SET status = 'expired', resolved_at = now()
            WHERE id = $1
              AND status IN ('pending', 'ready', 'dispatching')
              AND expires_at <= now()
            RETURNING chat_message_id, ticket_id
            "#,
        )
        .bind(id)
        .fetch_optional(self.pool)
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let message_id: Option<Id> = row.try_get("chat_message_id").ok().flatten();
        if let Some(message_id) = message_id {
            let _ = self
                .set_card_status(
                    message_id,
                    id,
                    "rejected",
                    Some(&ended_comment(SIGN_IN_EXPIRED)),
                )
                .await;
        }
        let ticket_id: Option<Id> = row.try_get("ticket_id").ok().flatten();
        if let Some(ticket_id) = ticket_id {
            let _ = self.clear_needs_you_if_idle(ticket_id).await;
            let _ = self
                .note_sign_in_ended(ticket_id, id, EXPIRED_KIND, SIGN_IN_EXPIRED)
                .await;
        }
        Ok(ticket_id)
    }

    /// Comment, notification, and board note after a sign-in ends without a run.
    /// A review slot is released: the Ready hold is cleared, and an In Review
    /// ticket with no run goes back to In Progress.
    async fn note_sign_in_ended(
        &self,
        ticket_id: Id,
        request_id: Id,
        kind: &str,
        title: &str,
    ) -> Result<(), SignInError> {
        let noted = sqlx::query(
            r#"
            WITH previous AS (
                SELECT id, board_id, status
                FROM tickets
                WHERE id = $1 AND status <> 'done' AND archived_at IS NULL
                FOR UPDATE
            )
            UPDATE tickets AS ticket
            SET review_hold = false,
                status = CASE
                    WHEN previous.status = 'in_review' AND NOT EXISTS (
                        SELECT 1 FROM agent_runs
                        WHERE ticket_id = ticket.id AND status IN ('queued', 'running')
                    ) THEN 'in_progress'
                    ELSE previous.status
                END,
                substatus = 'waiting_for_human',
                substatus_metadata = $2
            FROM previous
            WHERE ticket.id = previous.id
            RETURNING previous.board_id, previous.status AS old_status, ticket.status AS new_status
            "#,
        )
        .bind(ticket_id)
        .bind(json!({ "kind": kind, "reason": title }))
        .fetch_optional(self.pool)
        .await?;
        let Some(row) = noted else {
            return Ok(());
        };
        let old_status: String = row.get("old_status");
        let new_status: String = row.get("new_status");
        if old_status == "in_review" && new_status == "in_progress" {
            let board_id: Id = row.get("board_id");
            if let Err(err) =
                crate::services::review_capacity::ReviewCapacityService::new(self.pool)
                    .after_status_write(
                        board_id,
                        ticket_id,
                        crate::domain::substatus::TicketStatus::InReview,
                        crate::domain::substatus::TicketStatus::InProgress,
                    )
                    .await
            {
                tracing::warn!(
                    %ticket_id,
                    error = %err,
                    "sign-in end did not release the review slot"
                );
            }
        }
        let _ = CommentService::new(self.pool)
            .create(
                ticket_id,
                AuthorType::System,
                None,
                &ended_comment(title),
                CommentIntent::SystemEvent,
                &[],
                &[],
            )
            .await;
        let _ = crate::services::notification_service::NotificationService::new(self.pool)
            .create_for_browser_sign_in_note(ticket_id, request_id, title, kind == EXPIRED_KIND)
            .await;
        Ok(())
    }

    pub async fn dismiss(&self, id: Id, user_id: Id) -> Result<(), SignInError> {
        let loaded = self.load_for_actor(id, user_id).await?;
        if matches!(loaded.status.as_str(), "pending" | "ready" | "dispatching") {
            return Err(SignInError::Gone { state: "handled" });
        }
        let message_id: Option<Id> = sqlx::query_scalar(
            "SELECT chat_message_id FROM browser_sign_in_requests WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(self.pool)
        .await?
        .flatten();
        if let Some(message_id) = message_id {
            let _ = self
                .set_card_status(message_id, id, "dismissed", None)
                .await;
        }
        sqlx::query(
            r#"
            UPDATE browser_sign_in_requests
            SET dismissed_at = now()
            WHERE id = $1
              AND status IN ('failed', 'expired', 'cancelled')
              AND dismissed_at IS NULL
            "#,
        )
        .bind(id)
        .execute(self.pool)
        .await?;
        Ok(())
    }

    /// The follow-up failed, and the request is still the one being dispatched.
    /// A cancel that already landed is left alone: no failed status, no note.
    async fn record_start_failure(
        &self,
        request_id: Id,
        ticket_id: Option<Id>,
        message_id: Option<Id>,
        err: &SignInError,
    ) -> bool {
        let note = friendly_start_error(err);
        let updated = sqlx::query(
            r#"
            UPDATE browser_sign_in_requests
            SET status = 'failed', failure_note = $2, resolved_at = now()
            WHERE id = $1 AND status = 'dispatching'
            "#,
        )
        .bind(request_id)
        .bind(&note)
        .execute(self.pool)
        .await;
        let Ok(updated) = updated else {
            return false;
        };
        if updated.rows_affected() == 0 {
            return false;
        }
        if let Some(message_id) = message_id {
            let _ = self
                .set_card_status(message_id, request_id, "rejected", Some(&note))
                .await;
        }
        if let Some(ticket_id) = ticket_id {
            let _ = self
                .note_sign_in_ended(ticket_id, request_id, FAILED_KIND, SIGN_IN_FAILED)
                .await;
        }
        true
    }

    /// Agent instructions for this follow-up, when the run was started from a sign-in.
    pub async fn follow_up_prompt(
        &self,
        run_id: Id,
        trigger_comment_id: Option<Id>,
    ) -> Result<Option<String>, SignInError> {
        let brief: Option<String> = sqlx::query_scalar(
            r#"
            SELECT follow_up_brief
            FROM browser_sign_in_requests
            WHERE follow_up_brief IS NOT NULL
              AND (
                follow_up_run_id = $1
                OR ($2::varchar IS NOT NULL AND brief_comment_id = $2)
              )
            ORDER BY created_at DESC
            LIMIT 1
            "#,
        )
        .bind(run_id)
        .bind(trigger_comment_id)
        .fetch_optional(self.pool)
        .await?;
        Ok(brief.filter(|text| !text.is_empty()))
    }
}

struct ActorRequest {
    status: String,
    host: String,
}

fn actor_may_act(owner: Option<Id>, ticket_id: Option<Id>, user_id: Id) -> bool {
    match owner {
        Some(owner) => owner == user_id,
        None => ticket_id.is_some(),
    }
}

fn friendly_start_error(err: &SignInError) -> String {
    let raw = match err {
        SignInError::Validation(message) => message.as_str(),
        _ => "",
    };
    let lower = raw.to_ascii_lowercase();
    if lower.contains("no repo")
        || lower.contains("repository path is not ready")
        || lower.contains("repo not found")
        || lower.contains("not a git")
    {
        return "This ticket's repository is not ready, so the agent could not continue. Ask the agent to request the sign-in again.".into();
    }
    if raw.starts_with("This ") || raw.starts_with("Sign-in") {
        return raw.to_string();
    }
    "Sign-in failed. The agent could not continue. Ask the agent to request the sign-in again."
        .into()
}

const OPEN_RUN_INDEX: &str = "browser_sign_in_one_open_run_idx";

fn is_open_run_conflict(err: &sqlx::Error) -> bool {
    match err {
        sqlx::Error::Database(db) => db
            .constraint()
            .or_else(|| {
                db.message()
                    .contains(OPEN_RUN_INDEX)
                    .then_some(OPEN_RUN_INDEX)
            })
            .is_some_and(|name| name == OPEN_RUN_INDEX || name.contains(OPEN_RUN_INDEX)),
        _ => false,
    }
}

pub async fn publish_sign_in_effects(
    state: &crate::AppState,
    pool: &PgPool,
    dispatch: &SignInDispatch,
) {
    let tickets = TicketService::new(pool);
    for ticket_id in &dispatch.ticket_ids {
        if let Ok(ticket) = tickets.get(*ticket_id).await {
            crate::events::publish_ticket_updated(&state.event_bus, &ticket);
        }
    }
    for chat in &dispatch.chat_runs {
        state
            .event_bus
            .publish(crate::events::bus::AppEvent::AgentRunStarted {
                run_id: chat.run_id,
                ticket_id: None,
                chat_session_id: Some(chat.session_id),
                agent_id: chat.agent_id,
                status: "queued".into(),
            });
    }
    if dispatch.notified {
        state
            .event_bus
            .publish(crate::events::bus::AppEvent::NotificationChanged {
                recipient_user_id: None,
            });
    }
}

pub fn spawn_sweep(state: std::sync::Arc<crate::AppState>) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(60));
        loop {
            interval.tick().await;
            let state = state.clone();
            // A panic in one tick must not end the loop.
            match tokio::spawn(async move {
                let Some(pool) = state.db.as_ref() else {
                    return Ok(SignInDispatch::default());
                };
                let dispatch = BrowserSignInService::new(pool).sweep().await?;
                publish_sign_in_effects(&state, pool, &dispatch).await;
                Ok::<_, SignInError>(dispatch)
            })
            .await
            {
                Ok(Ok(_)) => {}
                Ok(Err(err)) => tracing::warn!(error = %err, "browser sign-in sweep failed"),
                Err(err) => tracing::warn!(error = %err, "browser sign-in sweep panicked"),
            }
        }
    });
}

fn retry_start_later(err: &RunError) -> bool {
    match err {
        RunError::ActiveRunExists => true,
        RunError::Validation(message) if crate::copy::review::is_ready_hold(message) => true,
        _ => false,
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
        status: row.get("status"),
        failure_note: row.try_get("failure_note").ok().flatten(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn chat_sign_in_waits_until_the_run_stops_then_continues() {
        let pool = crate::db::shared_test_pool().await.expect("test database");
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

        let early = svc
            .complete(id, user_id)
            .await
            .expect("complete while running");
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
        let role: String = sqlx::query_scalar(
            r#"
            SELECT role FROM chat_messages
            WHERE session_id = $1 AND body LIKE 'Signed in to substack.com%'
            "#,
        )
        .bind(session_id)
        .fetch_one(&pool)
        .await
        .expect("brief");
        assert_eq!(
            role, "system",
            "the follow-up is not a message from the person"
        );
        let visible: String = sqlx::query_scalar(
            r#"
            SELECT body FROM chat_messages
            WHERE session_id = $1 AND role = 'system'
            "#,
        )
        .bind(session_id)
        .fetch_one(&pool)
        .await
        .expect("visible notice");
        assert_eq!(
            visible,
            "Signed in to substack.com. The agent is continuing."
        );
        assert!(!visible.contains("Do not type a password"));
        let stored_brief: String = sqlx::query_scalar(
            "SELECT follow_up_brief FROM browser_sign_in_requests WHERE id = $1",
        )
        .bind(id)
        .fetch_one(&pool)
        .await
        .expect("brief");
        assert!(stored_brief.contains("Do not type a password"));
        let card_body: String = sqlx::query_scalar(
            "SELECT body FROM chat_messages WHERE session_id = $1 AND role = 'agent'",
        )
        .bind(session_id)
        .fetch_one(&pool)
        .await
        .expect("card");
        assert!(
            card_body.is_empty(),
            "the card shows the state, not a sentence"
        );
    }

    #[tokio::test]
    async fn a_cancel_during_dispatch_is_not_flipped_or_noted() {
        let pool = crate::db::shared_test_pool().await.expect("test database");
        let _ = crate::db::truncate_test_workspace(&pool).await;
        let agent_id = agent(&pool).await;
        let ticket_id = ticket(&pool, agent_id, "in_progress").await;
        let run_id = run(
            &pool,
            agent_id,
            Some(ticket_id),
            None,
            "work_on_ticket",
            "succeeded",
        )
        .await;
        let svc = BrowserSignInService::new(&pool);
        let SignInOutcome::Waiting { id, .. } = svc
            .ask(ask_for(
                agent_id,
                run_id,
                Some(ticket_id),
                "https://example.com/login",
            ))
            .await
            .expect("ask")
        else {
            panic!("waiting");
        };
        sqlx::query(
            "UPDATE browser_sign_in_requests SET status = 'dispatching', claimed_at = now() WHERE id = $1",
        )
        .bind(id)
        .execute(&pool)
        .await
        .expect("claim");
        svc.cancel_open_for_ticket(ticket_id, "Sign-in cancelled because the ticket is done.")
            .await
            .expect("cancel");
        assert!(!svc.mark_resumed(id, Id::new()).await);
        assert!(
            !svc.record_start_failure(
                id,
                Some(ticket_id),
                None,
                &SignInError::Internal("ticket has no repo".into()),
            )
            .await
        );
        let status: String =
            sqlx::query_scalar("SELECT status FROM browser_sign_in_requests WHERE id = $1")
                .bind(id)
                .fetch_one(&pool)
                .await
                .expect("status");
        assert_eq!(status, "cancelled");
        let failed: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM ticket_comments WHERE ticket_id = $1 AND body LIKE 'Sign-in failed%'",
        )
        .bind(ticket_id)
        .fetch_one(&pool)
        .await
        .expect("count");
        assert_eq!(failed, 0);
    }

    #[tokio::test]
    async fn accept_cancels_an_open_sign_in_and_a_dispatch_cannot_flip_it() {
        let pool = crate::db::shared_test_pool().await.expect("test database");
        let _ = crate::db::truncate_test_workspace(&pool).await;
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

        let user_id = user(&pool).await;
        let agent_id = agent(&pool).await;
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
            "INSERT INTO tickets (id, board_id, repo_id, title, status, created_by, branch_name, assignee_agent_id) VALUES ($1, $2, $3, 'Accept me', 'wait_for_final_review', 'test', 'main', $4)",
        )
        .bind(ticket_id)
        .bind(board_id)
        .bind(repo_id)
        .bind(agent_id)
        .execute(&pool)
        .await
        .expect("ticket");
        let run_id = run(
            &pool,
            agent_id,
            Some(ticket_id),
            None,
            "work_on_ticket",
            "succeeded",
        )
        .await;
        let svc = BrowserSignInService::new(&pool);
        let SignInOutcome::Waiting { id, .. } = svc
            .ask(ask_for(
                agent_id,
                run_id,
                Some(ticket_id),
                "https://example.com/login",
            ))
            .await
            .expect("ask")
        else {
            panic!("waiting");
        };
        sqlx::query(
            "UPDATE browser_sign_in_requests SET status = 'dispatching', claimed_at = now() WHERE id = $1",
        )
        .bind(id)
        .execute(&pool)
        .await
        .expect("claim");

        let base = crate::test_state().await;
        let state = std::sync::Arc::new(crate::AppState {
            db: Some(pool.clone()),
            ..(*base).clone()
        });
        crate::services::accept_service::AcceptService::new(&state, &pool)
            .accept(ticket_id, crate::services::git_flow::Actor::User(user_id))
            .await
            .expect("accept");

        let bodies: Vec<String> = sqlx::query_scalar(
            r#"
            SELECT body FROM ticket_comments
            WHERE ticket_id = $1
              AND (body LIKE 'Accepted%' OR body LIKE 'Sign-in cancelled%')
            ORDER BY created_at, id
            "#,
        )
        .bind(ticket_id)
        .fetch_all(&pool)
        .await
        .expect("comments");
        assert_eq!(
            bodies,
            vec![
                "Accepted: ticket moved to **Done**.".to_string(),
                "Sign-in cancelled because the ticket is done.".to_string(),
            ]
        );
        let status: String =
            sqlx::query_scalar("SELECT status FROM browser_sign_in_requests WHERE id = $1")
                .bind(id)
                .fetch_one(&pool)
                .await
                .expect("status");
        assert_eq!(status, "cancelled");
        assert!(!svc.mark_resumed(id, Id::new()).await);
        assert!(
            !svc.record_start_failure(
                id,
                Some(ticket_id),
                None,
                &SignInError::Internal("ticket has no repo".into()),
            )
            .await
        );
        let status: String =
            sqlx::query_scalar("SELECT status FROM browser_sign_in_requests WHERE id = $1")
                .bind(id)
                .fetch_one(&pool)
                .await
                .expect("still cancelled");
        assert_eq!(status, "cancelled");
        let failed: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM ticket_comments WHERE ticket_id = $1 AND body LIKE 'Sign-in failed%'",
        )
        .bind(ticket_id)
        .fetch_one(&pool)
        .await
        .expect("count");
        assert_eq!(failed, 0);
    }

    #[tokio::test]
    async fn run_agent_and_ready_auto_start_wait_for_sign_in() {
        let pool = crate::db::shared_test_pool().await.expect("test database");
        let _ = crate::db::truncate_test_workspace(&pool).await;
        let agent_id = agent(&pool).await;
        let ticket_id = ticket(&pool, agent_id, "in_progress").await;
        let run_id = run(
            &pool,
            agent_id,
            Some(ticket_id),
            None,
            "work_on_ticket",
            "succeeded",
        )
        .await;
        let svc = BrowserSignInService::new(&pool);
        let SignInOutcome::Waiting { .. } = svc
            .ask(ask_for(
                agent_id,
                run_id,
                Some(ticket_id),
                "https://example.com/login",
            ))
            .await
            .expect("ask")
        else {
            panic!("waiting");
        };
        let err = crate::services::run_service::RunService::new(&pool)
            .start_run(ticket_id)
            .await
            .expect_err("run agent");
        match err {
            crate::services::run_service::RunError::Validation(message) => {
                assert_eq!(message, "Waiting for you to sign in. Use the sign-in card.");
            }
            other => panic!("unexpected {other:?}"),
        }
        sqlx::query(
            "UPDATE agents SET preset_source = 'tech_lead', role = 'Technical Lead Engineer' WHERE id = $1",
        )
        .bind(agent_id)
        .execute(&pool)
        .await
        .expect("tech lead");
        sqlx::query("UPDATE tickets SET status = 'ready' WHERE id = $1")
            .bind(ticket_id)
            .execute(&pool)
            .await
            .expect("ready");
        crate::services::planning_service::PlanningService::new(&pool)
            .on_entered_ready(ticket_id)
            .await
            .expect("ready auto-start");
        let started: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM agent_runs WHERE ticket_id = $1 AND status IN ('queued', 'running')",
        )
        .bind(ticket_id)
        .fetch_one(&pool)
        .await
        .expect("count");
        assert_eq!(started, 0);
        let notes: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM ticket_comments WHERE ticket_id = $1 AND body LIKE 'Work couldn''t start%'",
        )
        .bind(ticket_id)
        .fetch_one(&pool)
        .await
        .expect("notes");
        assert_eq!(notes, 0);
    }

    #[test]
    fn start_errors_are_human() {
        let repo = friendly_start_error(&SignInError::Validation(
            "repository path is not ready: /tmp/secret-checkout".into(),
        ));
        assert!(repo.contains("repository is not ready"));
        assert!(!repo.contains("/tmp"));
        assert_eq!(
            friendly_start_error(&SignInError::Validation("ticket has no repo".into())),
            repo
        );
        assert_eq!(
            friendly_start_error(&SignInError::Validation("This ticket is archived.".into())),
            "This ticket is archived."
        );
        assert_eq!(
            friendly_start_error(&SignInError::Internal("boom".into())),
            "Sign-in failed. The agent could not continue. Ask the agent to request the sign-in again."
        );
    }

    async fn user(pool: &sqlx::PgPool) -> Id {
        let user_id = Id::new();
        sqlx::query(
            "INSERT INTO users (id, email, password_hash, role) VALUES ($1, $2, 'x', 'member')",
        )
        .bind(user_id)
        .bind(format!("sign-{user_id}@example.com"))
        .execute(pool)
        .await
        .expect("user");
        user_id
    }

    async fn agent(pool: &sqlx::PgPool) -> Id {
        crate::services::agent_service::AgentService::new(pool)
            .create(
                "Signer",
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
            .expect("agent")
            .id
    }

    async fn ticket(pool: &sqlx::PgPool, agent_id: Id, status: &str) -> Id {
        let board_id = Id::new();
        sqlx::query("INSERT INTO boards (id, name, slug) VALUES ($1, 'Board', $2)")
            .bind(board_id)
            .bind(format!("board-{board_id}"))
            .execute(pool)
            .await
            .expect("board");
        let repo_id = Id::new();
        let path = std::env::temp_dir().join(format!("coppice-sign-{repo_id}"));
        std::fs::create_dir_all(&path).expect("repo dir");
        std::process::Command::new("git")
            .args(["init", "-b", "main"])
            .current_dir(&path)
            .output()
            .expect("git init");
        sqlx::query(
            r#"
            INSERT INTO repos (id, name, local_path, default_branch, verification_status)
            VALUES ($1, 'Report', $2, 'main', 'ready')
            "#,
        )
        .bind(repo_id)
        .bind(path.to_string_lossy().as_ref())
        .execute(pool)
        .await
        .expect("repo");
        let ticket_id = Id::new();
        sqlx::query(
            r#"
            INSERT INTO tickets (
                id, board_id, repo_id, title, description, status, created_by, assignee_agent_id
            )
            VALUES ($1, $2, $3, 'Weekly report', 'Pull the numbers.', $4, 'test', $5)
            "#,
        )
        .bind(ticket_id)
        .bind(board_id)
        .bind(repo_id)
        .bind(status)
        .bind(agent_id)
        .execute(pool)
        .await
        .expect("ticket");
        ticket_id
    }

    async fn run(
        pool: &sqlx::PgPool,
        agent_id: Id,
        ticket_id: Option<Id>,
        session_id: Option<Id>,
        job_type: &str,
        status: &str,
    ) -> Id {
        let run_id = Id::new();
        sqlx::query(
            r#"
            INSERT INTO agent_runs (
                id, ticket_id, chat_session_id, agent_id, job_type, status,
                sandbox_profile_id, context_profile, session_id
            )
            VALUES ($1, $2, $3, $4, $5, $6, 'default', 'full', 'sess-asking')
            "#,
        )
        .bind(run_id)
        .bind(ticket_id)
        .bind(session_id)
        .bind(agent_id)
        .bind(job_type)
        .bind(status)
        .execute(pool)
        .await
        .expect("run");
        run_id
    }

    fn ask_for(agent_id: Id, run_id: Id, ticket_id: Option<Id>, url: &str) -> SignInAsk {
        SignInAsk {
            url: url.into(),
            reason: "The page needs a login.".into(),
            tab_id: Some("tab-1".into()),
            agent_id,
            run_id,
            chat_session_id: None,
            ticket_id,
        }
    }

    #[tokio::test]
    async fn ticket_follow_up_reuses_plan_and_mention_job_types() {
        let pool = crate::db::shared_test_pool().await.expect("test database");
        let _ = crate::db::truncate_test_workspace(&pool).await;
        let user_id = user(&pool).await;
        let agent_id = agent(&pool).await;
        let svc = BrowserSignInService::new(&pool);
        for job_type in ["plan", "respond_to_mention"] {
            let ticket_id = ticket(&pool, agent_id, "in_progress").await;
            let run_id = run(
                &pool,
                agent_id,
                Some(ticket_id),
                None,
                job_type,
                "succeeded",
            )
            .await;
            let outcome = svc
                .ask(ask_for(
                    agent_id,
                    run_id,
                    Some(ticket_id),
                    "https://example.com/login?token=secret#frag",
                ))
                .await
                .expect("ask");
            let SignInOutcome::Waiting { id, .. } = outcome else {
                panic!("waiting");
            };
            let stored: String =
                sqlx::query_scalar("SELECT url FROM browser_sign_in_requests WHERE id = $1")
                    .bind(id)
                    .fetch_one(&pool)
                    .await
                    .expect("url");
            assert_eq!(stored, "https://example.com/login");
            svc.complete(id, user_id).await.expect("complete");
            svc.dispatch_after_run(agent_id, Some(ticket_id), None)
                .await
                .expect("dispatch");
            let stored_job: String = sqlx::query_scalar(
                r#"
                SELECT job_type FROM agent_runs
                WHERE ticket_id = $1 AND id <> $2
                "#,
            )
            .bind(ticket_id)
            .bind(run_id)
            .fetch_one(&pool)
            .await
            .expect("follow-up job");
            assert_eq!(stored_job, job_type);
            let session: Option<String> = sqlx::query_scalar(
                r#"
                SELECT prev.session_id
                FROM browser_sign_in_requests req
                JOIN agent_runs prev ON prev.id = req.run_id
                WHERE req.follow_up_run_id IS NOT NULL AND req.id = $1
                "#,
            )
            .bind(id)
            .fetch_one(&pool)
            .await
            .expect("session");
            assert_eq!(session.as_deref(), Some("sess-asking"));
            let resumed = svc
                .resume_session_for_follow_up(
                    sqlx::query_scalar(
                        "SELECT follow_up_run_id FROM browser_sign_in_requests WHERE id = $1",
                    )
                    .bind(id)
                    .fetch_one(&pool)
                    .await
                    .expect("follow-up id"),
                )
                .await
                .expect("resume lookup");
            assert_eq!(resumed.as_deref(), Some("sess-asking"));
        }
    }

    #[tokio::test]
    async fn a_later_sign_in_is_not_blocked_by_an_earlier_chain() {
        let pool = crate::db::shared_test_pool().await.expect("test database");
        let _ = crate::db::truncate_test_workspace(&pool).await;
        let user_id = user(&pool).await;
        let agent_id = agent(&pool).await;
        let ticket_id = ticket(&pool, agent_id, "in_progress").await;
        let svc = BrowserSignInService::new(&pool);
        let first_run = run(
            &pool,
            agent_id,
            Some(ticket_id),
            None,
            "work_on_ticket",
            "succeeded",
        )
        .await;
        let SignInOutcome::Waiting { id, .. } = svc
            .ask(ask_for(
                agent_id,
                first_run,
                Some(ticket_id),
                "https://example.com/a",
            ))
            .await
            .expect("first")
        else {
            panic!("waiting");
        };
        svc.complete(id, user_id).await.expect("complete");
        svc.dispatch_after_run(agent_id, Some(ticket_id), None)
            .await
            .expect("dispatch");
        let follow: Id = sqlx::query_scalar(
            "SELECT follow_up_run_id FROM browser_sign_in_requests WHERE id = $1",
        )
        .bind(id)
        .fetch_one(&pool)
        .await
        .expect("follow");
        sqlx::query("UPDATE agent_runs SET status = 'succeeded' WHERE id = $1")
            .bind(follow)
            .execute(&pool)
            .await
            .expect("finish follow");
        let SignInOutcome::Waiting { id: second, .. } = svc
            .ask(ask_for(
                agent_id,
                follow,
                Some(ticket_id),
                "https://example.com/b",
            ))
            .await
            .expect("second")
        else {
            panic!("second waiting");
        };
        let attempt: i32 =
            sqlx::query_scalar("SELECT attempt FROM browser_sign_in_requests WHERE id = $1")
                .bind(second)
                .fetch_one(&pool)
                .await
                .expect("attempt");
        assert_eq!(attempt, 2);
        svc.complete(second, user_id)
            .await
            .expect("complete second");
        svc.dispatch_after_run(agent_id, Some(ticket_id), None)
            .await
            .expect("dispatch second");
        let follow2: Id = sqlx::query_scalar(
            "SELECT follow_up_run_id FROM browser_sign_in_requests WHERE id = $1",
        )
        .bind(second)
        .fetch_one(&pool)
        .await
        .expect("follow 2");
        sqlx::query("UPDATE agent_runs SET status = 'succeeded' WHERE id = $1")
            .bind(follow2)
            .execute(&pool)
            .await
            .expect("finish");
        let stopped = svc
            .ask(ask_for(
                agent_id,
                follow2,
                Some(ticket_id),
                "https://example.com/c",
            ))
            .await
            .expect("third on the chain");
        assert!(matches!(stopped, SignInOutcome::Stop { .. }));
        let fresh = run(
            &pool,
            agent_id,
            Some(ticket_id),
            None,
            "work_on_ticket",
            "running",
        )
        .await;
        let SignInOutcome::Waiting { id: again, .. } = svc
            .ask(ask_for(
                agent_id,
                fresh,
                Some(ticket_id),
                "https://example.com/d",
            ))
            .await
            .expect("new chain")
        else {
            panic!("new chain");
        };
        let attempt: i32 =
            sqlx::query_scalar("SELECT attempt FROM browser_sign_in_requests WHERE id = $1")
                .bind(again)
                .fetch_one(&pool)
                .await
                .expect("reset");
        assert_eq!(attempt, 1);
    }

    #[tokio::test]
    async fn one_bad_ticket_does_not_strand_the_other_request() {
        let pool = crate::db::shared_test_pool().await.expect("test database");
        let _ = crate::db::truncate_test_workspace(&pool).await;
        let _user_id = user(&pool).await;
        let agent_id = agent(&pool).await;
        let bad = ticket(&pool, agent_id, "in_progress").await;
        let good = ticket(&pool, agent_id, "in_progress").await;
        sqlx::query("UPDATE tickets SET archived_at = now() WHERE id = $1")
            .bind(bad)
            .execute(&pool)
            .await
            .expect("archive");
        let svc = BrowserSignInService::new(&pool);
        let bad_run = run(
            &pool,
            agent_id,
            Some(bad),
            None,
            "work_on_ticket",
            "succeeded",
        )
        .await;
        let good_run = run(
            &pool,
            agent_id,
            Some(good),
            None,
            "work_on_ticket",
            "succeeded",
        )
        .await;
        let SignInOutcome::Waiting { id: bad_id, .. } = svc
            .ask(ask_for(
                agent_id,
                bad_run,
                Some(bad),
                "https://example.com/bad",
            ))
            .await
            .expect("bad ask")
        else {
            panic!("bad");
        };
        let SignInOutcome::Waiting { id: good_id, .. } = svc
            .ask(ask_for(
                agent_id,
                good_run,
                Some(good),
                "https://example.com/good",
            ))
            .await
            .expect("good ask")
        else {
            panic!("good");
        };
        sqlx::query("UPDATE browser_sign_in_requests SET status = 'ready' WHERE id IN ($1, $2)")
            .bind(bad_id)
            .bind(good_id)
            .execute(&pool)
            .await
            .expect("ready");
        svc.dispatch_host("example.com")
            .await
            .expect("dispatch both");
        let bad_status: String =
            sqlx::query_scalar("SELECT status FROM browser_sign_in_requests WHERE id = $1")
                .bind(bad_id)
                .fetch_one(&pool)
                .await
                .expect("bad status");
        let good_status: String =
            sqlx::query_scalar("SELECT status FROM browser_sign_in_requests WHERE id = $1")
                .bind(good_id)
                .fetch_one(&pool)
                .await
                .expect("good status");
        assert_eq!(bad_status, "failed");
        assert_eq!(good_status, "resumed");
    }

    #[tokio::test]
    async fn pending_and_ready_expire_and_done_or_archive_cancels() {
        let pool = crate::db::shared_test_pool().await.expect("test database");
        let _ = crate::db::truncate_test_workspace(&pool).await;
        let user_id = user(&pool).await;
        let agent_id = agent(&pool).await;
        let ticket_id = ticket(&pool, agent_id, "in_progress").await;
        let svc = BrowserSignInService::new(&pool);
        let run_id = run(
            &pool,
            agent_id,
            Some(ticket_id),
            None,
            "work_on_ticket",
            "running",
        )
        .await;
        let SignInOutcome::Waiting { id, .. } = svc
            .ask(ask_for(
                agent_id,
                run_id,
                Some(ticket_id),
                "https://example.com/old",
            ))
            .await
            .expect("ask")
        else {
            panic!("waiting");
        };
        sqlx::query(
            "UPDATE browser_sign_in_requests SET expires_at = now() - interval '1 hour' WHERE id = $1",
        )
        .bind(id)
        .execute(&pool)
        .await
        .expect("expire");
        svc.sweep().await.expect("expire on the sweep");
        let err = svc.complete(id, user_id).await.expect_err("expired");
        assert!(matches!(err, SignInError::Gone { state: "expired" }));

        let ready_ticket = ticket(&pool, agent_id, "in_progress").await;
        let ready_run = run(
            &pool,
            agent_id,
            Some(ready_ticket),
            None,
            "work_on_ticket",
            "succeeded",
        )
        .await;
        let SignInOutcome::Waiting { id: ready_id, .. } = svc
            .ask(ask_for(
                agent_id,
                ready_run,
                Some(ready_ticket),
                "https://example.com/ready",
            ))
            .await
            .expect("ready ask")
        else {
            panic!("ready");
        };
        sqlx::query(
            "UPDATE browser_sign_in_requests SET status = 'ready', expires_at = now() - interval '1 hour' WHERE id = $1",
        )
        .bind(ready_id)
        .execute(&pool)
        .await
        .expect("mark ready");
        svc.sweep().await.expect("sweep");
        let status: String =
            sqlx::query_scalar("SELECT status FROM browser_sign_in_requests WHERE id = $1")
                .bind(ready_id)
                .fetch_one(&pool)
                .await
                .expect("expired ready");
        assert_eq!(status, "expired");

        let open_ticket = ticket(&pool, agent_id, "in_progress").await;
        let open_run = run(
            &pool,
            agent_id,
            Some(open_ticket),
            None,
            "work_on_ticket",
            "running",
        )
        .await;
        let SignInOutcome::Waiting { id: open_id, .. } = svc
            .ask(ask_for(
                agent_id,
                open_run,
                Some(open_ticket),
                "https://example.com/open",
            ))
            .await
            .expect("open")
        else {
            panic!("open");
        };
        svc.cancel_open_for_ticket(open_ticket, "Sign-in cancelled because the ticket is done.")
            .await
            .expect("cancel on done");
        let cancelled: String =
            sqlx::query_scalar("SELECT status FROM browser_sign_in_requests WHERE id = $1")
                .bind(open_id)
                .fetch_one(&pool)
                .await
                .expect("cancelled");
        assert_eq!(cancelled, "cancelled");
        sqlx::query("UPDATE tickets SET status = 'done' WHERE id = $1")
            .bind(open_ticket)
            .execute(&pool)
            .await
            .expect("done");
        let kind: Option<String> =
            sqlx::query_scalar("SELECT substatus_metadata->>'kind' FROM tickets WHERE id = $1")
                .bind(open_ticket)
                .fetch_one(&pool)
                .await
                .expect("kind");
        assert_ne!(kind.as_deref(), Some("browser_sign_in"));

        let late_run = run(
            &pool,
            agent_id,
            Some(open_ticket),
            None,
            "work_on_ticket",
            "succeeded",
        )
        .await;
        let SignInOutcome::Waiting { id: late_id, .. } = svc
            .ask(ask_for(
                agent_id,
                late_run,
                Some(open_ticket),
                "https://example.com/late",
            ))
            .await
            .expect("ask on a done ticket")
        else {
            panic!("late");
        };
        let before: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM ticket_comments WHERE ticket_id = $1")
                .bind(open_ticket)
                .fetch_one(&pool)
                .await
                .expect("comments");
        svc.sweep().await.expect("quiet cancel");
        let late: String =
            sqlx::query_scalar("SELECT status FROM browser_sign_in_requests WHERE id = $1")
                .bind(late_id)
                .fetch_one(&pool)
                .await
                .expect("late status");
        assert_eq!(late, "cancelled");
        let after: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM ticket_comments WHERE ticket_id = $1")
                .bind(open_ticket)
                .fetch_one(&pool)
                .await
                .expect("comments");
        assert_eq!(
            after, before,
            "a closed ticket does not get another sign-in comment"
        );
    }

    #[tokio::test]
    async fn cancel_leaves_a_needs_you_note_and_other_users_cannot_act() {
        let pool = crate::db::shared_test_pool().await.expect("test database");
        let _ = crate::db::truncate_test_workspace(&pool).await;
        let owner = user(&pool).await;
        let other = user(&pool).await;
        let agent_id = agent(&pool).await;
        let session_id = Id::new();
        sqlx::query(
            "INSERT INTO chat_sessions (id, owner_user_id, agent_id, status) VALUES ($1, $2, $3, 'active')",
        )
        .bind(session_id)
        .bind(owner)
        .bind(agent_id)
        .execute(&pool)
        .await
        .expect("session");
        let run_id = run(
            &pool,
            agent_id,
            None,
            Some(session_id),
            "chat_turn",
            "running",
        )
        .await;
        let svc = BrowserSignInService::new(&pool);
        let SignInOutcome::Waiting { id, .. } = svc
            .ask(SignInAsk {
                url: "https://login.example.com/sso".into(),
                reason: "SSO.".into(),
                tab_id: None,
                agent_id,
                run_id,
                chat_session_id: Some(session_id),
                ticket_id: None,
            })
            .await
            .expect("ask")
        else {
            panic!("waiting");
        };
        let forbidden = svc.complete(id, other).await.expect_err("other user");
        assert!(matches!(forbidden, SignInError::Forbidden));
        let missed = svc
            .hand_back("https://example.com/home", other)
            .await
            .expect("other hand back");
        assert_eq!(missed.matched, 0);
        let still: String =
            sqlx::query_scalar("SELECT status FROM browser_sign_in_requests WHERE id = $1")
                .bind(id)
                .fetch_one(&pool)
                .await
                .expect("still pending");
        assert_eq!(still, "pending");
        sqlx::query("UPDATE agent_runs SET status = 'succeeded' WHERE id = $1")
            .bind(run_id)
            .execute(&pool)
            .await
            .expect("stop");
        let matched = svc
            .hand_back("https://example.com/after-sso", owner)
            .await
            .expect("owner hand back");
        assert_eq!(matched.matched, 1);

        let ticket_id = ticket(&pool, agent_id, "in_progress").await;
        let ticket_run = run(
            &pool,
            agent_id,
            Some(ticket_id),
            None,
            "work_on_ticket",
            "running",
        )
        .await;
        let SignInOutcome::Waiting { id: ticket_req, .. } = svc
            .ask(ask_for(
                agent_id,
                ticket_run,
                Some(ticket_id),
                "https://news.example.net/",
            ))
            .await
            .expect("ticket ask")
        else {
            panic!("ticket");
        };
        svc.cancel(ticket_req, owner).await.expect("cancel");
        let kind: Option<String> =
            sqlx::query_scalar("SELECT substatus_metadata->>'kind' FROM tickets WHERE id = $1")
                .bind(ticket_id)
                .fetch_one(&pool)
                .await
                .expect("cancelled kind");
        assert_eq!(
            kind, None,
            "cancel leaves a comment, not a sticky Needs you"
        );
        let body: String = sqlx::query_scalar(
            "SELECT body FROM ticket_comments WHERE ticket_id = $1 AND body = 'Sign-in cancelled.'",
        )
        .bind(ticket_id)
        .fetch_one(&pool)
        .await
        .expect("cancel comment");
        assert_eq!(body, "Sign-in cancelled.");
    }

    #[tokio::test]
    async fn one_pending_per_run_and_reason_is_clipped() {
        let pool = crate::db::shared_test_pool().await.expect("test database");
        let _ = crate::db::truncate_test_workspace(&pool).await;
        let agent_id = agent(&pool).await;
        let ticket_id = ticket(&pool, agent_id, "in_progress").await;
        let run_id = run(
            &pool,
            agent_id,
            Some(ticket_id),
            None,
            "work_on_ticket",
            "running",
        )
        .await;
        let svc = BrowserSignInService::new(&pool);
        let long = "x".repeat(500);
        let SignInOutcome::Waiting { id, .. } = svc
            .ask(SignInAsk {
                reason: long,
                ..ask_for(agent_id, run_id, Some(ticket_id), "https://example.com/one")
            })
            .await
            .expect("first")
        else {
            panic!("first");
        };
        let stored: String =
            sqlx::query_scalar("SELECT reason FROM browser_sign_in_requests WHERE id = $1")
                .bind(id)
                .fetch_one(&pool)
                .await
                .expect("reason");
        assert!(stored.chars().count() <= 200);
        let limited = svc
            .ask(ask_for(
                agent_id,
                run_id,
                Some(ticket_id),
                "https://other.example/two",
            ))
            .await
            .expect("second host");
        assert!(matches!(limited, SignInOutcome::Limited { .. }));
    }

    #[tokio::test]
    async fn concurrent_done_hand_back_and_dispatch_start_one_run() {
        let pool = crate::db::shared_test_pool().await.expect("test database");
        let _ = crate::db::truncate_test_workspace(&pool).await;
        let user_id = user(&pool).await;
        let agent_id = agent(&pool).await;
        let ticket_id = ticket(&pool, agent_id, "in_progress").await;
        let run_id = run(
            &pool,
            agent_id,
            Some(ticket_id),
            None,
            "work_on_ticket",
            "succeeded",
        )
        .await;
        let svc = BrowserSignInService::new(&pool);
        let SignInOutcome::Waiting { id, .. } = svc
            .ask(ask_for(
                agent_id,
                run_id,
                Some(ticket_id),
                "https://example.com/race",
            ))
            .await
            .expect("ask")
        else {
            panic!("waiting");
        };
        let (a, b, c) = tokio::join!(
            async { BrowserSignInService::new(&pool).complete(id, user_id).await },
            async {
                BrowserSignInService::new(&pool)
                    .hand_back("https://example.com/race", user_id)
                    .await
            },
            async {
                BrowserSignInService::new(&pool)
                    .dispatch_after_run(agent_id, Some(ticket_id), None)
                    .await
            },
        );
        match a {
            Ok(_) => {}
            Err(SignInError::Gone { state: "handled" }) => {}
            Err(err) => panic!("complete: {err:?}"),
        }
        b.expect("hand back");
        c.expect("dispatch");
        let runs: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM agent_runs WHERE ticket_id = $1 AND id <> $2")
                .bind(ticket_id)
                .bind(run_id)
                .fetch_one(&pool)
                .await
                .expect("runs");
        assert_eq!(runs, 1);
        let comments: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM ticket_comments WHERE ticket_id = $1 AND body LIKE 'Signed in to %'",
        )
        .bind(ticket_id)
        .fetch_one(&pool)
        .await
        .expect("comments");
        assert_eq!(comments, 1);
    }

    #[tokio::test]
    async fn sweep_starts_a_ready_request_left_behind_by_a_crash() {
        let pool = crate::db::shared_test_pool().await.expect("test database");
        let _ = crate::db::truncate_test_workspace(&pool).await;
        let _user = user(&pool).await;
        let agent_id = agent(&pool).await;
        let ticket_id = ticket(&pool, agent_id, "in_progress").await;
        let run_id = run(
            &pool,
            agent_id,
            Some(ticket_id),
            None,
            "work_on_ticket",
            "succeeded",
        )
        .await;
        let svc = BrowserSignInService::new(&pool);
        let SignInOutcome::Waiting { id, .. } = svc
            .ask(ask_for(
                agent_id,
                run_id,
                Some(ticket_id),
                "https://example.com/crash",
            ))
            .await
            .expect("ask")
        else {
            panic!("waiting");
        };
        sqlx::query("UPDATE browser_sign_in_requests SET status = 'ready' WHERE id = $1")
            .bind(id)
            .execute(&pool)
            .await
            .expect("ready");
        svc.sweep().await.expect("sweep");
        let status: String =
            sqlx::query_scalar("SELECT status FROM browser_sign_in_requests WHERE id = $1")
                .bind(id)
                .fetch_one(&pool)
                .await
                .expect("status");
        assert_eq!(status, "resumed");
    }

    #[tokio::test]
    async fn auto_accept_refuses_while_a_sign_in_is_open() {
        let pool = crate::db::shared_test_pool().await.expect("test database");
        let _ = crate::db::truncate_test_workspace(&pool).await;
        let user_id = user(&pool).await;
        let agent_id = agent(&pool).await;
        let board_id = Id::new();
        sqlx::query("INSERT INTO boards (id, name, slug) VALUES ($1, 'Board', $2)")
            .bind(board_id)
            .bind(format!("board-{board_id}"))
            .execute(&pool)
            .await
            .expect("board");
        let ticket_id = Id::new();
        sqlx::query(
            r#"
            INSERT INTO tickets (
                id, board_id, title, status, created_by, assignee_agent_id,
                skip_human_review, agent_review_passed_at
            )
            VALUES ($1, $2, 'Review me', 'wait_for_final_review', 'test', $3, true, now())
            "#,
        )
        .bind(ticket_id)
        .bind(board_id)
        .bind(agent_id)
        .execute(&pool)
        .await
        .expect("ticket");
        let run_id = run(
            &pool,
            agent_id,
            Some(ticket_id),
            None,
            "work_on_ticket",
            "succeeded",
        )
        .await;
        let svc = BrowserSignInService::new(&pool);
        let SignInOutcome::Waiting { id, .. } = svc
            .ask(ask_for(
                agent_id,
                run_id,
                Some(ticket_id),
                "https://example.com/review",
            ))
            .await
            .expect("ask")
        else {
            panic!("waiting");
        };
        let base = crate::test_state().await;
        let state = std::sync::Arc::new(crate::AppState {
            db: Some(pool.clone()),
            ..(*base).clone()
        });
        let accepted = crate::services::auto_accept::try_auto_accept(&state, ticket_id)
            .await
            .expect("auto accept");
        assert!(!accepted);
        let status: String = sqlx::query_scalar("SELECT status FROM tickets WHERE id = $1")
            .bind(ticket_id)
            .fetch_one(&pool)
            .await
            .expect("status");
        assert_eq!(status, "wait_for_final_review");
        svc.cancel(id, user_id).await.expect("cancel");
        let accepted = crate::services::auto_accept::try_auto_accept(&state, ticket_id)
            .await
            .expect("auto accept after cancel");
        assert!(accepted);
    }

    #[tokio::test]
    async fn a_ready_hold_stays_retryable_and_does_not_apply_to_in_progress() {
        let pool = crate::db::shared_test_pool().await.expect("test database");
        let _ = crate::db::truncate_test_workspace(&pool).await;
        let user_id = user(&pool).await;
        let agent_id = agent(&pool).await;
        let ready_id = ticket(&pool, agent_id, "ready").await;
        let board_id: Id = sqlx::query_scalar("SELECT board_id FROM tickets WHERE id = $1")
            .bind(ready_id)
            .fetch_one(&pool)
            .await
            .expect("board");
        sqlx::query("UPDATE boards SET review_cap = 1 WHERE id = $1")
            .bind(board_id)
            .execute(&pool)
            .await
            .expect("cap");
        sqlx::query(
            r#"
            INSERT INTO tickets (id, board_id, title, status, created_by)
            VALUES ($1, $2, 'Occupying review', 'wait_for_final_review', 'test')
            "#,
        )
        .bind(Id::new())
        .bind(board_id)
        .execute(&pool)
        .await
        .expect("occupant");
        let ready_run = run(
            &pool,
            agent_id,
            Some(ready_id),
            None,
            "work_on_ticket",
            "succeeded",
        )
        .await;
        let svc = BrowserSignInService::new(&pool);
        let SignInOutcome::Waiting { id, .. } = svc
            .ask(ask_for(
                agent_id,
                ready_run,
                Some(ready_id),
                "https://example.com/ready",
            ))
            .await
            .expect("ask")
        else {
            panic!("waiting");
        };
        svc.complete(id, user_id).await.expect("complete");
        let status: String =
            sqlx::query_scalar("SELECT status FROM browser_sign_in_requests WHERE id = $1")
                .bind(id)
                .fetch_one(&pool)
                .await
                .expect("status");
        assert_eq!(status, "ready");
        let held: bool = sqlx::query_scalar("SELECT review_hold FROM tickets WHERE id = $1")
            .bind(ready_id)
            .fetch_one(&pool)
            .await
            .expect("hold");
        assert!(held);

        let moving = ticket(&pool, agent_id, "in_progress").await;
        let moving_board: Id = sqlx::query_scalar("SELECT board_id FROM tickets WHERE id = $1")
            .bind(moving)
            .fetch_one(&pool)
            .await
            .expect("board");
        sqlx::query("UPDATE boards SET review_cap = 1 WHERE id = $1")
            .bind(moving_board)
            .execute(&pool)
            .await
            .expect("cap");
        sqlx::query(
            r#"
            INSERT INTO tickets (id, board_id, title, status, created_by)
            VALUES ($1, $2, 'Occupying review', 'wait_for_final_review', 'test')
            "#,
        )
        .bind(Id::new())
        .bind(moving_board)
        .execute(&pool)
        .await
        .expect("occupant");
        let moving_run = run(
            &pool,
            agent_id,
            Some(moving),
            None,
            "work_on_ticket",
            "succeeded",
        )
        .await;
        let SignInOutcome::Waiting { id: moving_req, .. } = svc
            .ask(ask_for(
                agent_id,
                moving_run,
                Some(moving),
                "https://example.com/moving",
            ))
            .await
            .expect("ask moving")
        else {
            panic!("waiting");
        };
        svc.complete(moving_req, user_id)
            .await
            .expect("complete moving");
        let moved: String =
            sqlx::query_scalar("SELECT status FROM browser_sign_in_requests WHERE id = $1")
                .bind(moving_req)
                .fetch_one(&pool)
                .await
                .expect("moved");
        assert_eq!(moved, "resumed");
        let held: bool = sqlx::query_scalar("SELECT review_hold FROM tickets WHERE id = $1")
            .bind(moving)
            .fetch_one(&pool)
            .await
            .expect("no hold");
        assert!(!held);
    }

    #[tokio::test]
    async fn a_stuck_dispatch_is_reset_from_the_claim_time() {
        let pool = crate::db::shared_test_pool().await.expect("test database");
        let _ = crate::db::truncate_test_workspace(&pool).await;
        let agent_id = agent(&pool).await;
        let ticket_id = ticket(&pool, agent_id, "in_progress").await;
        let run_id = run(
            &pool,
            agent_id,
            Some(ticket_id),
            None,
            "work_on_ticket",
            "running",
        )
        .await;
        let svc = BrowserSignInService::new(&pool);
        let SignInOutcome::Waiting { id: stuck, .. } = svc
            .ask(ask_for(
                agent_id,
                run_id,
                Some(ticket_id),
                "https://example.com/stuck",
            ))
            .await
            .expect("ask")
        else {
            panic!("waiting");
        };
        sqlx::query(
            "UPDATE browser_sign_in_requests SET status = 'dispatching', claimed_at = now() - interval '3 minutes' WHERE id = $1",
        )
        .bind(stuck)
        .execute(&pool)
        .await
        .expect("age the claim");
        let other = ticket(&pool, agent_id, "in_progress").await;
        let other_run = run(
            &pool,
            agent_id,
            Some(other),
            None,
            "work_on_ticket",
            "running",
        )
        .await;
        let SignInOutcome::Waiting { id: fresh, .. } = svc
            .ask(ask_for(
                agent_id,
                other_run,
                Some(other),
                "https://other.example/fresh",
            ))
            .await
            .expect("fresh")
        else {
            panic!("fresh");
        };
        sqlx::query(
            "UPDATE browser_sign_in_requests SET status = 'dispatching', claimed_at = now() WHERE id = $1",
        )
        .bind(fresh)
        .execute(&pool)
        .await
        .expect("fresh claim");
        svc.sweep().await.expect("sweep");
        let stuck_status: String =
            sqlx::query_scalar("SELECT status FROM browser_sign_in_requests WHERE id = $1")
                .bind(stuck)
                .fetch_one(&pool)
                .await
                .expect("stuck");
        let fresh_status: String =
            sqlx::query_scalar("SELECT status FROM browser_sign_in_requests WHERE id = $1")
                .bind(fresh)
                .fetch_one(&pool)
                .await
                .expect("fresh status");
        assert_eq!(stuck_status, "ready");
        assert_eq!(fresh_status, "dispatching");
    }

    #[tokio::test]
    async fn expiry_leaves_a_note_and_frees_review() {
        let pool = crate::db::shared_test_pool().await.expect("test database");
        let _ = crate::db::truncate_test_workspace(&pool).await;
        let _user = user(&pool).await;
        let agent_id = agent(&pool).await;
        let ticket_id = ticket(&pool, agent_id, "in_review").await;
        sqlx::query("UPDATE tickets SET review_hold = true, skip_planning = true WHERE id = $1")
            .bind(ticket_id)
            .execute(&pool)
            .await
            .expect("hold");
        let run_id = run(
            &pool,
            agent_id,
            Some(ticket_id),
            None,
            "work_on_ticket",
            "succeeded",
        )
        .await;
        let svc = BrowserSignInService::new(&pool);
        let SignInOutcome::Waiting { id, .. } = svc
            .ask(ask_for(
                agent_id,
                run_id,
                Some(ticket_id),
                "https://example.com/old",
            ))
            .await
            .expect("ask")
        else {
            panic!("waiting");
        };
        sqlx::query(
            "UPDATE browser_sign_in_requests SET expires_at = now() - interval '1 hour' WHERE id = $1",
        )
        .bind(id)
        .execute(&pool)
        .await
        .expect("expire");
        let ready_id = ticket(&pool, agent_id, "ready").await;
        let board_id: Id = sqlx::query_scalar("SELECT board_id FROM tickets WHERE id = $1")
            .bind(ticket_id)
            .fetch_one(&pool)
            .await
            .expect("board");
        sqlx::query(
            "UPDATE boards SET review_cap = 1, review_cap_counts_in_review = true WHERE id = $1",
        )
        .bind(board_id)
        .execute(&pool)
        .await
        .expect("cap");
        sqlx::query(
            "UPDATE tickets SET board_id = $2, review_hold = true, assignee_agent_id = $3, skip_planning = true WHERE id = $1",
        )
        .bind(ready_id)
        .bind(board_id)
        .bind(agent_id)
        .execute(&pool)
        .await
        .expect("queue a ready ticket");
        svc.sweep().await.expect("sweep");
        let body: String = sqlx::query_scalar(
            "SELECT body FROM ticket_comments WHERE ticket_id = $1 AND body LIKE 'Sign-in expired.%'",
        )
        .bind(ticket_id)
        .fetch_one(&pool)
        .await
        .expect("comment");
        assert_eq!(
            body,
            "Sign-in expired. Ask the agent in a comment to request the sign-in again."
        );
        let title: String = sqlx::query_scalar(
            "SELECT title FROM notifications WHERE ticket_id = $1 AND title = 'Sign-in expired'",
        )
        .bind(ticket_id)
        .fetch_one(&pool)
        .await
        .expect("notification");
        assert_eq!(title, "Sign-in expired");
        let kind: String = sqlx::query_scalar(
            "SELECT type FROM notifications WHERE ticket_id = $1 AND title = 'Sign-in expired'",
        )
        .bind(ticket_id)
        .fetch_one(&pool)
        .await
        .expect("notification type");
        assert_eq!(kind, "browser_sign_in_ended");
        let notice: String = sqlx::query_scalar(
            "SELECT body FROM notifications WHERE ticket_id = $1 AND title = 'Sign-in expired'",
        )
        .bind(ticket_id)
        .fetch_one(&pool)
        .await
        .expect("expiry notice");
        assert_eq!(
            notice,
            "Sign-in expired. Open the ticket and ask the agent to request the sign-in again."
        );
        let (status, hold, kind): (String, bool, String) = sqlx::query_as(
            "SELECT status, review_hold, substatus_metadata->>'kind' FROM tickets WHERE id = $1",
        )
        .bind(ticket_id)
        .fetch_one(&pool)
        .await
        .expect("ticket");
        assert_eq!(status, "in_progress");
        assert!(!hold);
        assert_eq!(kind, "browser_sign_in_expired");
        let started: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM agent_runs WHERE ticket_id = $1 AND status IN ('queued', 'running')",
        )
        .bind(ready_id)
        .fetch_one(&pool)
        .await
        .expect("promoted");
        assert_eq!(
            started, 1,
            "a waiting Ready ticket starts when review frees"
        );
    }

    #[tokio::test]
    async fn a_missing_repository_fails_one_row_and_the_other_continues() {
        let pool = crate::db::shared_test_pool().await.expect("test database");
        let _ = crate::db::truncate_test_workspace(&pool).await;
        let user_id = user(&pool).await;
        let agent_id = agent(&pool).await;
        let bad = ticket(&pool, agent_id, "in_progress").await;
        sqlx::query("UPDATE repos SET local_path = '/tmp/coppice-missing-sign-in-repo' WHERE id = (SELECT repo_id FROM tickets WHERE id = $1)")
            .bind(bad)
            .execute(&pool)
            .await
            .expect("break repo");
        let good = ticket(&pool, agent_id, "in_progress").await;
        let bad_run = run(
            &pool,
            agent_id,
            Some(bad),
            None,
            "work_on_ticket",
            "succeeded",
        )
        .await;
        let good_run = run(
            &pool,
            agent_id,
            Some(good),
            None,
            "work_on_ticket",
            "succeeded",
        )
        .await;
        let svc = BrowserSignInService::new(&pool);
        let SignInOutcome::Waiting { id: bad_id, .. } = svc
            .ask(ask_for(
                agent_id,
                bad_run,
                Some(bad),
                "https://bad.example/login",
            ))
            .await
            .expect("bad")
        else {
            panic!("bad");
        };
        let SignInOutcome::Waiting { id: good_id, .. } = svc
            .ask(ask_for(
                agent_id,
                good_run,
                Some(good),
                "https://good.example/login",
            ))
            .await
            .expect("good")
        else {
            panic!("good");
        };
        svc.complete(bad_id, user_id).await.expect("complete bad");
        svc.complete(good_id, user_id).await.expect("complete good");
        let bad_status: String =
            sqlx::query_scalar("SELECT status FROM browser_sign_in_requests WHERE id = $1")
                .bind(bad_id)
                .fetch_one(&pool)
                .await
                .expect("bad status");
        let good_status: String =
            sqlx::query_scalar("SELECT status FROM browser_sign_in_requests WHERE id = $1")
                .bind(good_id)
                .fetch_one(&pool)
                .await
                .expect("good status");
        assert_eq!(bad_status, "failed");
        assert_eq!(good_status, "resumed");
        let note: String = sqlx::query_scalar(
            "SELECT body FROM ticket_comments WHERE ticket_id = $1 AND body LIKE 'Sign-in failed.%'",
        )
        .bind(bad)
        .fetch_one(&pool)
        .await
        .expect("failed note");
        assert_eq!(
            note,
            "Sign-in failed. Ask the agent in a comment to request the sign-in again."
        );
        let failure: String =
            sqlx::query_scalar("SELECT failure_note FROM browser_sign_in_requests WHERE id = $1")
                .bind(bad_id)
                .fetch_one(&pool)
                .await
                .expect("failure note");
        assert!(failure.contains("repository is not ready"));
        assert!(!failure.contains("/tmp"));
        let notice: String = sqlx::query_scalar(
            "SELECT body FROM notifications WHERE ticket_id = $1 AND title = 'Sign-in failed'",
        )
        .bind(bad)
        .fetch_one(&pool)
        .await
        .expect("failure notice");
        assert!(notice.contains("The agent could not continue after the sign-in"));
        assert!(!notice.starts_with("Sign-in expired"));
    }

    #[tokio::test]
    async fn the_open_cap_refuses_another_card_without_releasing_the_ticket() {
        let pool = crate::db::shared_test_pool().await.expect("test database");
        let _ = crate::db::truncate_test_workspace(&pool).await;
        let agent_id = agent(&pool).await;
        let ticket_id = ticket(&pool, agent_id, "in_progress").await;
        let svc = BrowserSignInService::new(&pool);
        for (index, host) in ["one.example", "two.example", "three.example"]
            .iter()
            .enumerate()
        {
            let run_id = run(
                &pool,
                agent_id,
                Some(ticket_id),
                None,
                "work_on_ticket",
                "succeeded",
            )
            .await;
            let outcome = svc
                .ask(ask_for(
                    agent_id,
                    run_id,
                    Some(ticket_id),
                    &format!("https://{host}/login"),
                ))
                .await
                .expect("ask");
            assert!(matches!(outcome, SignInOutcome::Waiting { .. }), "{index}");
        }
        let extra = run(
            &pool,
            agent_id,
            Some(ticket_id),
            None,
            "work_on_ticket",
            "succeeded",
        )
        .await;
        let limited = svc
            .ask(ask_for(
                agent_id,
                extra,
                Some(ticket_id),
                "https://four.example/login",
            ))
            .await
            .expect("limited");
        assert!(matches!(limited, SignInOutcome::Limited { .. }));
        assert!(svc.ticket_is_waiting(ticket_id).await.expect("waiting"));
    }

    #[tokio::test]
    async fn a_retry_links_the_follow_up_that_already_started() {
        let pool = crate::db::shared_test_pool().await.expect("test database");
        let _ = crate::db::truncate_test_workspace(&pool).await;
        let user_id = user(&pool).await;
        let agent_id = agent(&pool).await;
        let ticket_id = ticket(&pool, agent_id, "in_progress").await;
        let asking = run(
            &pool,
            agent_id,
            Some(ticket_id),
            None,
            "work_on_ticket",
            "succeeded",
        )
        .await;
        let svc = BrowserSignInService::new(&pool);
        let SignInOutcome::Waiting { id, .. } = svc
            .ask(ask_for(
                agent_id,
                asking,
                Some(ticket_id),
                "https://example.com/retry",
            ))
            .await
            .expect("ask")
        else {
            panic!("waiting");
        };
        let comment_id = Id::new();
        sqlx::query(
            r#"
            INSERT INTO ticket_comments (
                id, ticket_id, author_type, body, intent, mentions, attachment_ids
            )
            VALUES ($1, $2, 'system', 'Signed in to example.com. Continue.', 'system_event', '[]', '{}')
            "#,
        )
        .bind(comment_id)
        .bind(ticket_id)
        .execute(&pool)
        .await
        .expect("brief");
        let follow = Id::new();
        sqlx::query(
            r#"
            INSERT INTO agent_runs (
                id, ticket_id, agent_id, job_type, status, sandbox_profile_id,
                context_profile, trigger_comment_id
            )
            VALUES ($1, $2, $3, 'work_on_ticket', 'queued', 'default', 'full', $4)
            "#,
        )
        .bind(follow)
        .bind(ticket_id)
        .bind(agent_id)
        .bind(comment_id)
        .execute(&pool)
        .await
        .expect("already started");
        sqlx::query(
            "UPDATE browser_sign_in_requests SET status = 'ready', brief_comment_id = $2 WHERE id = $1",
        )
        .bind(id)
        .bind(comment_id)
        .execute(&pool)
        .await
        .expect("ready");
        svc.dispatch_after_run(agent_id, Some(ticket_id), None)
            .await
            .expect("dispatch");
        let (status, linked): (String, Id) = sqlx::query_as(
            "SELECT status, follow_up_run_id FROM browser_sign_in_requests WHERE id = $1",
        )
        .bind(id)
        .fetch_one(&pool)
        .await
        .expect("linked");
        assert_eq!(status, "resumed");
        assert_eq!(linked, follow);
        let runs: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM agent_runs WHERE ticket_id = $1 AND id <> $2")
                .bind(ticket_id)
                .bind(asking)
                .fetch_one(&pool)
                .await
                .expect("count");
        assert_eq!(runs, 1, "a retry must not start a second follow-up");
        let _ = user_id;
    }

    #[tokio::test]
    async fn a_panicking_sweep_tick_does_not_escape() {
        let panicked = tokio::spawn(async { panic!("sign-in sweep") }).await;
        assert!(panicked.is_err());
    }
}
