use crate::domain::run::{run_status_to_str, AgentRun, RunStatus};
use crate::domain::ticket::{status_to_str, substatus_to_str};
use crate::domain::Id;
use crate::events::bus::{AppEvent, EventBus};
use crate::services::notification_service::NotificationService;
use crate::services::run_service::{RunError, RunService};
use crate::services::ticket_service::{TicketService, TicketWithDisplay};
use crate::AppState;
use sqlx::PgPool;
use time::format_description::well_known::Rfc3339;

pub fn publish_ticket_updated(bus: &EventBus, ticket: &TicketWithDisplay) {
    bus.publish(AppEvent::TicketUpdated {
        ticket_id: ticket.ticket.id,
        status: status_to_str(ticket.ticket.status).into(),
        substatus: ticket.ticket.substatus.map(|s| substatus_to_str(s).into()),
        updated_at: ticket
            .ticket
            .updated_at
            .format(&Rfc3339)
            .unwrap_or_default(),
    });
}

/// `ticket.updated` plus `agent_run.started` for each active run, so a run
/// queued by a service call shows up before a worker picks it up.
pub async fn publish_ticket_and_runs(bus: &EventBus, pool: &PgPool, ticket: &TicketWithDisplay) {
    publish_ticket_updated(bus, ticket);
    publish_ticket_active_runs(bus, pool, ticket.ticket.id).await;
}

/// Reload the ticket and publish it with its active runs. A ticket that can't
/// be loaded publishes nothing.
pub async fn publish_ticket_state(bus: &EventBus, pool: &PgPool, ticket_id: Id) {
    if let Ok(ticket) = TicketService::new(pool).get(ticket_id).await {
        publish_ticket_and_runs(bus, pool, &ticket).await;
    }
}

/// Announce that a ticket run's final usage snapshot is saved. Call it after
/// `usage_service::record_usage` returns true; `agent_run.finished` may have
/// been published earlier, before the final snapshot existed.
pub fn publish_usage_updated(bus: &EventBus, ticket_id: Id, run_id: Id) {
    bus.publish(AppEvent::UsageUpdated { ticket_id, run_id });
}

/// Announce an active ticket run as `agent_run.started` with its current
/// status: `queued` right after it is committed (it may wait behind busy
/// workers; the worker sends `running` on pickup), or `running` when
/// re-announced after a status change. Call this only after the run's
/// transaction commits: an early event makes the client refetch a runs list
/// that does not have the run yet.
pub fn publish_run_active(bus: &EventBus, run: &AgentRun) {
    let Some(ticket_id) = run.ticket_id else {
        return;
    };
    if !matches!(run.status, RunStatus::Queued | RunStatus::Running) {
        return;
    }
    bus.publish(AppEvent::AgentRunStarted {
        run_id: run.id,
        ticket_id: Some(ticket_id),
        chat_session_id: run.chat_session_id,
        agent_id: run.agent_id,
        status: run_status_to_str(run.status).into(),
    });
}

/// Announce a ticket's active runs after a service call that may have queued
/// one without handing it back (planning, Ready hand-offs, splits).
pub async fn publish_ticket_active_runs(bus: &EventBus, pool: &PgPool, ticket_id: Id) {
    match RunService::new(pool).active_for_ticket(ticket_id).await {
        Ok(runs) => {
            for run in &runs {
                publish_run_active(bus, run);
            }
        }
        Err(err) => {
            tracing::warn!(error = %err, %ticket_id, "failed to load active runs to publish");
        }
    }
}

pub async fn publish_run_finished(
    state: &AppState,
    pool: &PgPool,
    run_id: Id,
    ticket_id: Option<Id>,
    agent_id: Id,
    status: RunStatus,
    error_message: Option<String>,
) {
    if let Some(ticket_id) = ticket_id {
        let status_str = run_status_to_str(status);
        let (agent_name, ticket_title, ticket_status, outcome) =
            load_run_finished_enrichment(pool, ticket_id, agent_id, status_str).await;

        state.event_bus.publish(AppEvent::AgentRunFinished {
            run_id,
            ticket_id,
            agent_id,
            status: status_str.into(),
            error_message,
            agent_name,
            ticket_title,
            ticket_status,
            outcome,
        });

        // Persist durable in-app notifications for ticket runs. Chat clients
        // use the per-run live stream and durable transcript.
        if let Err(err) = NotificationService::new(pool)
            .create_for_run_finished(run_id, ticket_id, agent_id, status_str)
            .await
        {
            tracing::warn!(error = %err, %run_id, "failed to create run-finished notification");
        } else {
            state.event_bus.publish(AppEvent::NotificationChanged {
                recipient_user_id: None,
            });
        }
    }
}

/// Load toast/bell enrichment for a finished run. Lookup failures yield `None`
/// fields — the finished event is still published.
async fn load_run_finished_enrichment(
    pool: &PgPool,
    ticket_id: Id,
    agent_id: Id,
    status_str: &str,
) -> (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
) {
    let agent_name: Option<String> = match sqlx::query_scalar("SELECT name FROM agents WHERE id = $1")
        .bind(agent_id)
        .fetch_optional(pool)
        .await
    {
        Ok(name) => name,
        Err(err) => {
            tracing::warn!(error = %err, %agent_id, "failed to load agent name for run-finished event");
            None
        }
    };

    let ticket_row: Option<(String, String, Option<String>)> = match sqlx::query_as(
        "SELECT title, status, substatus FROM tickets WHERE id = $1",
    )
    .bind(ticket_id)
    .fetch_optional(pool)
    .await
    {
        Ok(row) => row,
        Err(err) => {
            tracing::warn!(error = %err, %ticket_id, "failed to load ticket for run-finished event");
            None
        }
    };

    let (ticket_title, ticket_status, ticket_substatus) = match ticket_row {
        Some((title, status, substatus)) => (Some(title), Some(status), substatus),
        None => (None, None, None),
    };

    let outcome = Some(
        crate::services::notification_service::run_finished_wording(
            status_str,
            ticket_substatus.as_deref(),
        )
        .to_string(),
    );

    (agent_name, ticket_title, ticket_status, outcome)
}

/// Mark an active run interrupted and publish its terminal events. The service
/// persists the notification itself so direct recovery transitions are durable;
/// `publish_run_finished` retries that idempotent write before invalidating
/// connected clients.
pub async fn mark_run_interrupted(
    state: &AppState,
    run_id: Id,
    reason: &str,
) -> Result<AgentRun, RunError> {
    let pool = state
        .db
        .as_ref()
        .ok_or_else(|| RunError::Validation("database unavailable".into()))?;
    let run = RunService::new(pool)
        .mark_interrupted(run_id, reason)
        .await?;

    publish_run_finished(
        state,
        pool,
        run.id,
        run.ticket_id,
        run.agent_id,
        run.status,
        run.error_message.clone(),
    )
    .await;

    Ok(run)
}
