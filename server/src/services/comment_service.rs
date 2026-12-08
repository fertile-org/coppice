use crate::domain::Id;
use crate::domain::attachment::Attachment;
use crate::domain::comment::{
    author_type_from_str, author_type_to_str, intent_from_str, intent_to_str, AuthorType, Comment,
    CommentIntent,
};
use sqlx::PgPool;
use sqlx::Row;
pub struct CommentService<'a> {
    pool: &'a PgPool,
}

#[derive(Debug, thiserror::Error)]
pub enum CommentError {
    #[error("ticket not found")]
    TicketNotFound,
    #[error("comment not found")]
    CommentNotFound,
    #[error("attachment not found")]
    AttachmentNotFound,
    #[error("invalid intent")]
    InvalidIntent,
    #[error("validation error: {0}")]
    Validation(String),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

impl<'a> CommentService<'a> {
    pub fn new(pool: &'a PgPool) -> Self {
        Self { pool }
    }

    pub async fn get(&self, comment_id: Id) -> Result<Comment, CommentError> {
        let row = sqlx::query(
            r#"
            SELECT
                id, ticket_id, author_type, author_id, body, intent,
                mentions, attachment_ids, created_at, plan_content_version
            FROM ticket_comments
            WHERE id = $1
            "#,
        )
        .bind(comment_id)
        .fetch_optional(self.pool)
        .await?
        .ok_or(CommentError::CommentNotFound)?;

        Ok(row_to_comment(&row))
    }

    pub async fn list_by_ticket(&self, ticket_id: Id) -> Result<Vec<Comment>, CommentError> {
        self.ensure_ticket_exists(ticket_id).await?;

        let rows = sqlx::query(
            r#"
            SELECT
                id, ticket_id, author_type, author_id, body, intent,
                mentions, attachment_ids, created_at, plan_content_version
            FROM ticket_comments
            WHERE ticket_id = $1
            ORDER BY created_at DESC
            "#,
        )
        .bind(ticket_id)
        .fetch_all(self.pool)
        .await?;

        Ok(rows.iter().map(row_to_comment).collect())
    }

    /// One page of a ticket's comments, newest first, older than the comment
    /// `before` when given. The second value says whether older ones remain.
    pub async fn list_page(
        &self,
        ticket_id: Id,
        before: Option<Id>,
        limit: i64,
    ) -> Result<(Vec<Comment>, bool), CommentError> {
        self.ensure_ticket_exists(ticket_id).await?;
        if let Some(before) = before {
            let known: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM ticket_comments WHERE id = $1 AND ticket_id = $2)",
            )
            .bind(before)
            .bind(ticket_id)
            .fetch_one(self.pool)
            .await?;
            if !known {
                return Err(CommentError::Validation(
                    "before is not a comment on this ticket".into(),
                ));
            }
        }
        let limit = limit.max(1);
        let rows = sqlx::query(
            r#"
            SELECT
                id, ticket_id, author_type, author_id, body, intent,
                mentions, attachment_ids, created_at, plan_content_version
            FROM ticket_comments
            WHERE ticket_id = $1
              AND (
                  $2::UUID IS NULL
                  OR (created_at, id) < (SELECT created_at, id FROM ticket_comments WHERE id = $2)
              )
            ORDER BY created_at DESC, id DESC
            LIMIT $3
            "#,
        )
        .bind(ticket_id)
        .bind(before)
        .bind(limit + 1)
        .fetch_all(self.pool)
        .await?;
        let has_more = rows.len() as i64 > limit;
        Ok((
            rows.iter()
                .take(limit as usize)
                .map(row_to_comment)
                .collect(),
            has_more,
        ))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn create(
        &self,
        ticket_id: Id,
        author_type: AuthorType,
        author_id: Option<Id>,
        body: &str,
        intent: CommentIntent,
        attachment_ids: &[Id],
        mentions: &[String],
    ) -> Result<Comment, CommentError> {
        self.ensure_ticket_exists(ticket_id).await?;

        if body.trim().is_empty() {
            return Err(CommentError::Validation("body is required".into()));
        }

        if !attachment_ids.is_empty() {
            self.ensure_attachments_exist(attachment_ids).await?;
        }

        insert_comment(
            self.pool,
            ticket_id,
            author_type,
            author_id,
            body,
            intent,
            attachment_ids,
            mentions,
        )
        .await
    }

    /// Remove a system comment that was posted for an action that then failed.
    pub async fn delete(&self, comment_id: Id) -> Result<(), CommentError> {
        sqlx::query("DELETE FROM ticket_comments WHERE id = $1")
            .bind(comment_id)
            .execute(self.pool)
            .await?;
        Ok(())
    }

    pub async fn list_attachments_by_ids(
        &self,
        attachment_ids: &[Id],
    ) -> Result<Vec<Attachment>, CommentError> {
        if attachment_ids.is_empty() {
            return Ok(Vec::new());
        }

        let rows = sqlx::query(
            r#"
            SELECT
                id, filename, content_type, size_bytes, storage_path,
                uploaded_by, created_at
            FROM attachments
            WHERE id = ANY($1)
            "#,
        )
        .bind(attachment_ids)
        .fetch_all(self.pool)
        .await?;

        Ok(rows.iter().map(row_to_attachment).collect())
    }

    pub async fn get_attachment(&self, attachment_id: Id) -> Result<Attachment, CommentError> {
        let row = sqlx::query(
            r#"
            SELECT
                id, filename, content_type, size_bytes, storage_path,
                uploaded_by, created_at
            FROM attachments
            WHERE id = $1
            "#,
        )
        .bind(attachment_id)
        .fetch_optional(self.pool)
        .await?
        .ok_or(CommentError::AttachmentNotFound)?;

        Ok(row_to_attachment(&row))
    }

    pub async fn create_attachment(
        &self,
        id: Id,
        filename: &str,
        content_type: &str,
        size_bytes: i64,
        storage_path: &str,
        uploaded_by: Id,
    ) -> Result<Attachment, CommentError> {
        let row = sqlx::query(
            r#"
            INSERT INTO attachments (
                id, filename, content_type, size_bytes, storage_path, uploaded_by
            )
            VALUES ($1, $2, $3, $4, $5, $6)
            RETURNING
                id, filename, content_type, size_bytes, storage_path,
                uploaded_by, created_at
            "#,
        )
        .bind(id)
        .bind(filename)
        .bind(content_type)
        .bind(size_bytes)
        .bind(storage_path)
        .bind(uploaded_by)
        .fetch_one(self.pool)
        .await?;

        Ok(row_to_attachment(&row))
    }

    /// Whether `user_id` may download the attachment.
    ///
    /// Allowed when the caller uploaded it, owns a chat session that links it,
    /// or it is linked from a ticket comment or the ticket description.
    pub async fn user_can_access_attachment(
        &self,
        attachment_id: Id,
        user_id: Id,
    ) -> Result<bool, CommentError> {
        let attachment = self.get_attachment(attachment_id).await?;
        if attachment.uploaded_by == user_id {
            return Ok(true);
        }

        let linked_to_owned_chat: bool = sqlx::query_scalar(
            r#"
            SELECT EXISTS(
                SELECT 1
                FROM chat_messages m
                JOIN chat_sessions s ON s.id = m.session_id
                WHERE s.owner_user_id = $1
                  AND $2 = ANY(m.attachment_ids)
            )
            "#,
        )
        .bind(user_id)
        .bind(attachment_id)
        .fetch_one(self.pool)
        .await?;
        if linked_to_owned_chat {
            return Ok(true);
        }

        let linked_to_comment: bool = sqlx::query_scalar(
            r#"
            SELECT EXISTS(
                SELECT 1
                FROM ticket_comments
                WHERE $1 = ANY(attachment_ids)
            )
            "#,
        )
        .bind(attachment_id)
        .fetch_one(self.pool)
        .await?;
        if linked_to_comment {
            return Ok(true);
        }

        let linked_to_ticket: bool = sqlx::query_scalar(
            r#"
            SELECT EXISTS(
                SELECT 1
                FROM tickets
                WHERE $1 = ANY(attachment_ids)
            )
            "#,
        )
        .bind(attachment_id)
        .fetch_one(self.pool)
        .await?;
        Ok(linked_to_ticket)
    }

    async fn ensure_ticket_exists(&self, ticket_id: Id) -> Result<(), CommentError> {
        let exists =
            sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM tickets WHERE id = $1)")
                .bind(ticket_id)
                .fetch_one(self.pool)
                .await?;

        if !exists {
            return Err(CommentError::TicketNotFound);
        }
        Ok(())
    }

    async fn ensure_attachments_exist(&self, attachment_ids: &[Id]) -> Result<(), CommentError> {
        let count =
            sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM attachments WHERE id = ANY($1)")
                .bind(attachment_ids)
                .fetch_one(self.pool)
                .await?;

        if count as usize != attachment_ids.len() {
            return Err(CommentError::AttachmentNotFound);
        }
        Ok(())
    }
}

/// Insert one comment on an existing executor so a caller can share its transaction.
#[allow(clippy::too_many_arguments)]
pub async fn insert_comment<'e, E>(
    executor: E,
    ticket_id: Id,
    author_type: AuthorType,
    author_id: Option<Id>,
    body: &str,
    intent: CommentIntent,
    attachment_ids: &[Id],
    mentions: &[String],
) -> Result<Comment, CommentError>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    if body.trim().is_empty() {
        return Err(CommentError::Validation("body is required".into()));
    }
    let id = Id::new();
    let mentions = serde_json::json!(mentions);
    let row = sqlx::query(
        r#"
        INSERT INTO ticket_comments (
            id, ticket_id, author_type, author_id, body, intent,
            mentions, attachment_ids
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
        RETURNING
            id, ticket_id, author_type, author_id, body, intent,
            mentions, attachment_ids, created_at, plan_content_version
        "#,
    )
    .bind(id)
    .bind(ticket_id)
    .bind(author_type_to_str(author_type))
    .bind(author_id)
    .bind(body)
    .bind(intent_to_str(intent))
    .bind(&mentions)
    .bind(attachment_ids)
    .fetch_one(executor)
    .await?;
    Ok(row_to_comment(&row))
}

fn row_to_comment(row: &sqlx::postgres::PgRow) -> Comment {
    let author_type_str: String = row.get("author_type");
    let intent_str: String = row.get("intent");

    Comment {
        id: row.get("id"),
        ticket_id: row.get("ticket_id"),
        author_type: author_type_from_str(&author_type_str).unwrap_or(AuthorType::Human),
        author_id: row.get("author_id"),
        body: row.get("body"),
        intent: intent_from_str(&intent_str).unwrap_or(CommentIntent::ProgressUpdate),
        mentions: row.get("mentions"),
        attachment_ids: row.get("attachment_ids"),
        created_at: row.get("created_at"),
        plan_content_version: row.get("plan_content_version"),
    }
}

fn row_to_attachment(row: &sqlx::postgres::PgRow) -> Attachment {
    Attachment {
        id: row.get("id"),
        filename: row.get("filename"),
        content_type: row.get("content_type"),
        size_bytes: row.get("size_bytes"),
        storage_path: row.get("storage_path"),
        uploaded_by: row.get("uploaded_by"),
        created_at: row.get("created_at"),
    }
}
