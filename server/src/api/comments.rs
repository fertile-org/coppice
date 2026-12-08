use crate::domain::Id;
use crate::api::auth::{pool_from_state, AuthUser};
use crate::domain::comment::{intent_from_str, AuthorType, Comment, CommentIntent};
use crate::domain::context_profile::ContextProfile;
use crate::events::bus::AppEvent;
use crate::services::agent_service::{AgentError, AgentService};
use crate::services::comment_service::{CommentError, CommentService};
use crate::services::mention_service::{MentionError, MentionService};
use crate::services::run_service::{RunError, RunService, StartRunOptions};
use crate::services::ticket_service::{TicketError, TicketService};
use crate::AppState;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::get,
    Json, Router,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use time::format_description::well_known::Rfc3339;
pub fn routes() -> Router<Arc<AppState>> {
    Router::new().route(
        "/api/tickets/{ticket_id}/comments",
        get(list_comments).post(create_comment),
    )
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
struct CommentResponse {
    id: Id,
    ticket_id: Id,
    author_type: String,
    author_id: Option<Id>,
    body: String,
    intent: String,
    mentions: serde_json::Value,
    attachment_ids: Vec<Id>,
    attachments: Vec<AttachmentSummary>,
    created_at: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateCommentBody {
    body: String,
    intent: Option<String>,
    attachment_ids: Option<Vec<Id>>,
    mentions: Option<Vec<String>>,
    mention_mode: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StartedRunSummary {
    run_id: Id,
    agent_id: Id,
    agent_key: String,
    job_type: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CreateCommentResponse {
    #[serde(flatten)]
    comment: CommentResponse,
    started_runs: Vec<StartedRunSummary>,
}

enum MentionMode {
    Agent,
    Chat,
}

fn parse_mention_mode(raw: Option<&str>) -> Result<MentionMode, CommentError> {
    match raw.unwrap_or("agent") {
        "agent" => Ok(MentionMode::Agent),
        "chat" => Ok(MentionMode::Chat),
        other => Err(CommentError::Validation(format!(
            "invalid mentionMode: {other}"
        ))),
    }
}

fn attachment_to_summary(attachment: &crate::domain::attachment::Attachment) -> AttachmentSummary {
    AttachmentSummary {
        id: attachment.id,
        filename: attachment.filename.clone(),
        content_type: attachment.content_type.clone(),
        size_bytes: attachment.size_bytes,
    }
}

fn comment_to_response(
    comment: Comment,
    attachments_by_id: &HashMap<Id, crate::domain::attachment::Attachment>,
) -> CommentResponse {
    let attachments = comment
        .attachment_ids
        .iter()
        .filter_map(|id| attachments_by_id.get(id))
        .map(attachment_to_summary)
        .collect();

    CommentResponse {
        id: comment.id,
        ticket_id: comment.ticket_id,
        author_type: serde_json::to_value(comment.author_type)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_else(|| "human".to_string()),
        author_id: comment.author_id,
        body: comment.body,
        intent: serde_json::to_value(comment.intent)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_else(|| "progress_update".to_string()),
        mentions: comment.mentions,
        attachment_ids: comment.attachment_ids,
        attachments,
        created_at: comment.created_at.format(&Rfc3339).unwrap_or_default(),
    }
}

async fn attachments_for_comments(
    service: &CommentService<'_>,
    comments: &[Comment],
) -> Result<HashMap<Id, crate::domain::attachment::Attachment>, CommentError> {
    let mut ids: Vec<Id> = comments
        .iter()
        .flat_map(|comment| comment.attachment_ids.clone())
        .collect();
    ids.sort_unstable();
    ids.dedup();

    let attachments = service.list_attachments_by_ids(&ids).await?;
    Ok(attachments
        .into_iter()
        .map(|attachment| (attachment.id, attachment))
        .collect())
}

fn map_error(err: CommentError) -> StatusCode {
    match err {
        CommentError::TicketNotFound | CommentError::CommentNotFound => StatusCode::NOT_FOUND,
        CommentError::AttachmentNotFound
        | CommentError::InvalidIntent
        | CommentError::Validation(_) => StatusCode::BAD_REQUEST,
        CommentError::Database(_) => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

fn map_ticket_error(err: TicketError) -> StatusCode {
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

fn map_mention_error(err: MentionError) -> StatusCode {
    match err {
        MentionError::MentionNotFound => StatusCode::NOT_FOUND,
        MentionError::Agent(_) | MentionError::Database(_) => StatusCode::INTERNAL_SERVER_ERROR,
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

fn parse_intent(intent: &str) -> Result<CommentIntent, CommentError> {
    intent_from_str(intent).ok_or(CommentError::InvalidIntent)
}

/// Newest comments returned when the client does not ask for a page size.
const COMMENTS_PAGE_DEFAULT: i64 = 200;
const COMMENTS_PAGE_MAX: i64 = 500;
/// Response header with the id to pass as `before` for the next older page.
pub const NEXT_BEFORE_HEADER: &str = "x-next-before";

#[derive(Debug, Deserialize, Default)]
struct ListCommentsQuery {
    #[serde(default)]
    limit: Option<i64>,
    #[serde(default)]
    before: Option<Id>,
}

/// Newest first, one page at a time.
async fn list_comments(
    State(state): State<Arc<AppState>>,
    AuthUser { .. }: AuthUser,
    Path(ticket_id): Path<Id>,
    axum::extract::Query(query): axum::extract::Query<ListCommentsQuery>,
) -> Result<impl axum::response::IntoResponse, StatusCode> {
    let pool = pool_from_state(&state)?;
    let service = CommentService::new(pool);
    let limit = query
        .limit
        .unwrap_or(COMMENTS_PAGE_DEFAULT)
        .clamp(1, COMMENTS_PAGE_MAX);
    let (comments, has_more) = service
        .list_page(ticket_id, query.before, limit)
        .await
        .map_err(map_error)?;
    let next_before = has_more
        .then(|| comments.last().map(|comment| comment.id))
        .flatten();
    let attachments_by_id = attachments_for_comments(&service, &comments)
        .await
        .map_err(map_error)?;
    let mut headers = axum::http::HeaderMap::new();
    if let Some(id) = next_before {
        if let Ok(value) = axum::http::HeaderValue::from_str(id.as_ref()) {
            headers.insert(NEXT_BEFORE_HEADER, value);
        }
    }
    Ok((
        headers,
        Json(
            comments
                .into_iter()
                .map(|comment| comment_to_response(comment, &attachments_by_id))
                .collect::<Vec<_>>(),
        ),
    ))
}

async fn create_comment(
    State(state): State<Arc<AppState>>,
    AuthUser { user, .. }: AuthUser,
    Path(ticket_id): Path<Id>,
    Json(body): Json<CreateCommentBody>,
) -> Result<(StatusCode, Json<CreateCommentResponse>), StatusCode> {
    let pool = pool_from_state(&state)?;
    let ticket = TicketService::new(pool)
        .get(ticket_id)
        .await
        .map_err(map_ticket_error)?;

    let mention_mode = parse_mention_mode(body.mention_mode.as_deref()).map_err(map_error)?;

    let agents =
        AgentService::new(pool)
            .list_agents()
            .await
            .map_err(|err: AgentError| match err {
                AgentError::Database(_) => StatusCode::INTERNAL_SERVER_ERROR,
                _ => StatusCode::INTERNAL_SERVER_ERROR,
            })?;
    let agent_keys = build_agent_keys(&agents);
    let key_refs: Vec<&str> = agent_keys.iter().map(String::as_str).collect();
    let mut parsed_mentions = MentionService::parse_mention_keys(&body.body, &key_refs);
    if parsed_mentions.is_empty() {
        parsed_mentions = body.mentions.unwrap_or_default();
    }

    if !parsed_mentions.is_empty() {
        if parsed_mentions.len() > 1 {
            return Err(map_error(CommentError::Validation(
                "only one @mention per comment is supported".into(),
            )));
        }
        if matches!(mention_mode, MentionMode::Agent) && ticket.ticket.repo_id.is_none() {
            return Err(map_error(CommentError::Validation(
                "repository required to run agent in worktree".into(),
            )));
        }
    }

    let service = CommentService::new(pool);
    let intent = match body.intent.as_deref() {
        Some(value) => parse_intent(value).map_err(map_error)?,
        None => CommentIntent::ProgressUpdate,
    };
    let attachment_ids = body.attachment_ids.unwrap_or_default();
    let comment = service
        .create(
            ticket_id,
            AuthorType::Human,
            Some(user.id),
            &body.body,
            intent,
            &attachment_ids,
            &parsed_mentions,
        )
        .await
        .map_err(map_error)?;

    let mut started_runs = Vec::new();

    if !parsed_mentions.is_empty() {
        let mention_svc = MentionService::new(pool);
        let mentions = mention_svc
            .create_mentions(
                ticket_id,
                comment.id,
                &parsed_mentions,
                None,
                ticket.ticket.board_id,
            )
            .await
            .map_err(map_mention_error)?;

        let should_start = ticket.ticket.repo_id.is_some();

        if should_start {
            let (job_type, profile) = match mention_mode {
                MentionMode::Agent => ("work_on_ticket", ContextProfile::HumanAgent),
                MentionMode::Chat => ("respond_to_mention", ContextProfile::HumanChat),
            };
            let run_svc = RunService::new(pool);
            for mention in &mentions {
                let run = run_svc
                    .start_run_for_agent(
                        ticket_id,
                        mention.mentioned_agent_id,
                        job_type,
                        StartRunOptions {
                            context_profile: profile,
                            trigger_comment_id: Some(comment.id),
                            ..StartRunOptions::default()
                        },
                    )
                    .await
                    .map_err(map_run_error)?;
                crate::events::publish_run_active(&state.event_bus, &run);
                started_runs.push(StartedRunSummary {
                    run_id: run.id,
                    agent_id: run.agent_id,
                    agent_key: agent_key_for_agent(run.agent_id, &agents),
                    job_type: job_type.to_string(),
                });
            }
        }

        for mention in &mentions {
            state.event_bus.publish(AppEvent::AgentMentioned {
                mention_id: mention.id,
                ticket_id,
                comment_id: comment.id,
                mentioned_agent_id: mention.mentioned_agent_id,
            });

            // Persist a durable notification for the mention. Idempotent per
            // mention_id: re-processing the same comment will not duplicate.
            if let Err(err) = crate::services::notification_service::NotificationService::new(pool)
                .create_for_agent_mentioned(
                    mention.id,
                    ticket_id,
                    comment.id,
                    mention.mentioned_agent_id,
                )
                .await
            {
                tracing::warn!(error = %err, mention_id = %mention.id, "failed to create mention notification");
            } else {
                state.event_bus.publish(AppEvent::NotificationChanged {
                    recipient_user_id: None,
                });
            }
        }
    }

    let attachments_by_id = attachments_for_comments(&service, std::slice::from_ref(&comment))
        .await
        .map_err(map_error)?;

    state.event_bus.publish(AppEvent::CommentCreated {
        comment_id: comment.id,
        ticket_id,
        author_type: "human".into(),
    });

    Ok((
        StatusCode::CREATED,
        Json(CreateCommentResponse {
            comment: comment_to_response(comment, &attachments_by_id),
            started_runs,
        }),
    ))
}

fn agent_key_for_agent(agent_id: Id, agents: &[crate::domain::agent::Agent]) -> String {
    use crate::domain::slug::slugify;

    agents
        .iter()
        .find(|agent| agent.id == agent_id)
        .map(|agent| slugify(&agent.name))
        .unwrap_or_else(|| "unknown".to_string())
}

fn build_agent_keys(agents: &[crate::domain::agent::Agent]) -> Vec<String> {
    use crate::domain::slug::slugify;

    let mut keys = Vec::new();
    for agent in agents {
        if !agent.enabled {
            continue;
        }
        if let Some(ref preset) = agent.preset_source {
            if !keys.iter().any(|k| k == preset) {
                keys.push(preset.clone());
            }
        }
        let slug = slugify(&agent.name);
        if !keys.iter().any(|k| k == &slug) {
            keys.push(slug);
        }
    }
    keys
}
