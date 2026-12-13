//! Final acceptance: Human Review → Done, by a person or by Coppice.
use crate::domain::Id;

use std::sync::Arc;

use crate::domain::git_state::TicketGitState;
use crate::services::comment_service::CommentError;
use crate::events::bus::AppEvent;
use crate::services::git_flow::Actor;
use crate::services::human_review_service::{HumanReviewError, HumanReviewService};
use crate::services::notification_service::NotificationService;
use crate::services::repo_service::RepoService;
use crate::services::ticket_git_service::{TicketGitError, TicketGitService};
use crate::services::ticket_service::{TicketError, TicketService, TicketWithDisplay};
use crate::services::workflow_service::WorkflowService;
use crate::AppState;
use sqlx::PgPool;

#[derive(Debug, thiserror::Error)]
pub enum AcceptError {
    #[error(transparent)]
    Ticket(#[from] TicketError),
    /// The ticket is not waiting for final review, or another accept won.
    #[error("already accepted")]
    Conflict,
    #[error(transparent)]
    Git(#[from] TicketGitError),
    #[error(transparent)]
    Review(#[from] HumanReviewError),
    #[error(transparent)]
    Comment(#[from] CommentError),
}

pub struct AcceptService<'a> {
    state: &'a Arc<AppState>,
    pool: &'a PgPool,
}

impl<'a> AcceptService<'a> {
    pub fn new(state: &'a Arc<AppState>, pool: &'a PgPool) -> Self {
        Self { state, pool }
    }

    /// Bind the acceptance to the reviewed commit, move the ticket to Done,
    /// post the activity comment and publish the update.
    pub async fn accept(
        &self,
        ticket_id: Id,
        actor: Actor,
    ) -> Result<TicketWithDisplay, AcceptError> {
        let ticket_svc = TicketService::new(self.pool);
        let ticket = ticket_svc.get(ticket_id).await?;
        if WorkflowService::final_approve(ticket.ticket.status).is_err() {
            return Err(AcceptError::Conflict);
        }

        // A split parent has no branch of its own: its work merged with the
        // sub-tickets, so there is no commit to bind the acceptance to.
        // The SHA and evidence are read before the transaction. The row is
        // written only after Done is claimed, in that same transaction.
        let acceptance = if ticket.split_parent {
            None
        } else {
            match TicketGitService::from_state(self.state, self.pool)
                .reviewed_head_sha(ticket_id)
                .await?
            {
                Some(head_sha) => {
                    let (comment_ids, run_ids) = HumanReviewService::new(self.pool)
                        .acceptance_evidence(ticket_id)
                        .await?;
                    Some(crate::services::ticket_service::PendingAcceptance {
                        accepted_by: actor.accepted_by(),
                        head_sha,
                        comment_ids,
                        run_ids,
                    })
                }
                None => None,
            }
        };

        // Staged attachment copies stay until a successful merge or ticket
        // delete. A failed merge leaves the ticket in Done.
        let body = match actor {
            Actor::User(_) => "Accepted: ticket moved to **Done**.",
            Actor::Coppice => {
                "Accepted by Coppice (human review skipped): ticket moved to **Done**."
            }
        };
        let (author_type, author_id, author_label) = actor.author();
        // The comment and Done commit together. Events go out only after that
        // commit, so a crash cannot leave an "Accepted" comment on a ticket
        // that is not Done, and a listener cannot see one without the other.
        let (updated, comment_id) = ticket_svc
            .accept_to_done_with_comment(ticket_id, author_type, author_id, body, acceptance)
            .await
            .map_err(|err| match err {
                TicketError::AlreadyAccepted => AcceptError::Conflict,
                other => AcceptError::Ticket(other),
            })?;
        if let Err(err) =
            crate::services::browser_sign_in_service::BrowserSignInService::new(self.pool)
                .cancel_open_for_ticket(ticket_id, "Sign-in cancelled because the ticket is done.")
                .await
        {
            tracing::warn!(%ticket_id, error = %err, "could not cancel an open sign-in");
        }
        self.state.event_bus.publish(AppEvent::CommentCreated {
            comment_id,
            ticket_id,
            author_type: author_label.into(),
        });
        crate::events::publish_ticket_updated(&self.state.event_bus, &updated);
        if matches!(actor, Actor::Coppice) {
            self.notify_if_not_merging(&updated).await;
        }
        crate::services::git_chain::spawn_after_accept(self.state, ticket_id);
        Ok(updated)
    }

    /// After an auto-accept when neither the repo nor the ticket will merge,
    /// the accepted work waits for a person, so say so. A person who accepted
    /// already knows. When a merge will run, the chain notifies only if it stops.
    async fn notify_if_not_merging(&self, ticket: &TicketWithDisplay) {
        let Some(repo_id) = ticket.ticket.repo_id.filter(|_| !ticket.split_parent) else {
            return;
        };
        let ticket_id = ticket.ticket.id;
        match RepoService::new(self.pool).get(repo_id).await {
            Ok(repo)
                if !crate::services::git_chain::should_merge_after_accept(
                    repo.merge_after_accept,
                    ticket.ticket.auto_merge,
                ) =>
            {
                if let Err(err) = NotificationService::new(self.pool)
                    .create_for_git_needs_action(ticket_id, TicketGitState::NotMerged, None)
                    .await
                {
                    tracing::warn!(%ticket_id, error = %err, "could not create needs-action notification");
                }
            }
            Ok(_) => {}
            Err(err) => tracing::warn!(%ticket_id, error = %err, "could not load repo for accept"),
        }
    }
}
