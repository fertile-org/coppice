use crate::domain::Id;
use crate::config::{KnowledgeConfig, KnowledgeRetrievalConfig};
use crate::domain::knowledge::{
    confidence_from_str, confidence_to_str, scope_from_str, scope_to_str, source_type_from_str,
    source_type_to_str, status_from_str, status_to_str, type_from_str, type_to_str,
    validate_revision, KnowledgeConfidence, KnowledgeItemView, KnowledgeRevisionInput,
    KnowledgeScope, KnowledgeSourceType, KnowledgeStatus, KnowledgeType, KnowledgeWebCitation,
};
use crate::knowledge::citations::{
    copy_citations, copy_web_citations, insert_citations, insert_web_citations, list_web_citations,
    ResolvedCitation, WebCitation,
};
use crate::knowledge::freshness::{freshness_for, Freshness};
use crate::knowledge::fts::build_tsquery;
use crate::knowledge::retrieval::{
    find_similar_inbox, near_duplicate_score, SimilarKnowledgeNeighbor,
    INBOX_SIMILAR_DEFAULT_LIMIT, INBOX_SIMILAR_MAX_LIMIT,
};
use sqlx::{PgPool, Postgres, Row, Transaction};
use thiserror::Error;
use time::OffsetDateTime;
/// Lowest [`near_duplicate_score`] at which a proposal counts as already known.
/// `policy_reason` of every item a working agent proposes. Compaction uses it
/// to tell unreviewed agent text from its own candidates.
pub const PROPOSED_BY_AGENT_REASON: &str = "proposed by a working agent";

pub const PROPOSE_DUPLICATE_SCORE: f64 = 0.6;

const ONE_LIVE_REPLACEMENT_INDEX: &str = "knowledge_items_one_live_replacement_idx";

const VIEW_SELECT: &str = r#"
SELECT
    i.id, i.version, i.status, i.current_revision_id, i.active_revision_id,
    i.approved_by, i.approved_at, i.approval_mode, i.policy_decision,
    i.policy_reason, i.rejection_reason, i.expires_at, i.supersedes_item_id,
    i.superseded_by, i.stale_at, i.created_at, i.updated_at,
    r.revision_number, r.scope, r.board_id, p.name AS board_name,
    r.agent_id, a.name AS agent_name, r.knowledge_type, r.title, r.content,
    r.source_type, r.source_id, provenance.run_id AS source_run_id, r.confidence,
    i.compaction_batch_id, cb.agent_id AS compaction_agent_id,
    ca.name AS compaction_agent_name,
    ARRAY(
        SELECT s.ticket_id FROM knowledge_item_sources s
        WHERE s.item_id = i.id ORDER BY s.ticket_id
    ) AS source_ticket_ids,
    (SELECT count(*) FROM knowledge_usage_logs u WHERE u.item_id = i.id) AS usage_count,
    (SELECT max(u.included_at) FROM knowledge_usage_logs u WHERE u.item_id = i.id) AS last_used_at,
    (SELECT count(*) FROM knowledge_open_flags f
     WHERE f.revision_id = i.active_revision_id) AS open_flag_count,
    (SELECT max(f.created_at) FROM knowledge_open_flags f
     WHERE f.revision_id = i.active_revision_id) AS last_flagged_at
FROM knowledge_items i
JOIN knowledge_revisions r ON r.id = i.current_revision_id
LEFT JOIN knowledge_provenance provenance ON provenance.id = r.provenance_id
LEFT JOIN boards p ON p.id = r.board_id
LEFT JOIN agents a ON a.id = r.agent_id
LEFT JOIN knowledge_compaction_batches cb ON cb.id = i.compaction_batch_id
LEFT JOIN agents ca ON ca.id = cb.agent_id
"#;

#[derive(Debug, Clone)]
pub struct KnowledgeCitationView {
    pub path: String,
    pub repo_name: Option<String>,
    pub commit_sha: Option<String>,
}

#[derive(Debug, Clone)]
pub struct KnowledgeFreshness {
    pub state: Freshness,
    pub citations: Vec<KnowledgeCitationView>,
}

/// An open `outdated` or `wrong` verdict. `reason` is agent-written text.
#[derive(Debug, Clone)]
pub struct KnowledgeFlagView {
    pub verdict: String,
    pub reason: String,
    pub agent_name: Option<String>,
    pub created_at: OffsetDateTime,
}

#[derive(Debug, Error)]
pub enum KnowledgeError {
    #[error("knowledge item not found")]
    NotFound,
    #[error("knowledge item version conflict; current version is {current_version}")]
    VersionConflict { current_version: i32 },
    #[error("invalid knowledge: {0}")]
    Validation(String),
    #[error("knowledge capacity reached: {0}")]
    Capacity(String),
    #[error("knowledge item already has a live replacement")]
    LiveReplacementConflict,
    #[error("knowledge item has already been superseded")]
    AlreadySupersededConflict,
    #[error("knowledge activation was blocked by a concurrent lifecycle change")]
    ActivationConflict,
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

/// Provenance for an item proposed by a compaction batch.
#[derive(Debug, Clone)]
pub struct CompactionProvenance<'a> {
    pub batch_id: Id,
    pub candidate_index: i32,
    pub source_ticket_ids: &'a [Id],
    pub supersedes_item_id: Option<Id>,
}

/// The run that proposes an item, and where its work happens.
#[derive(Debug, Clone, Copy)]
pub struct RunProposal {
    pub run_id: Id,
    pub ticket_id: Id,
    pub board_id: Id,
    pub repo_id: Option<Id>,
}

#[derive(Debug, Clone, Default)]
pub struct KnowledgeListFilter {
    pub status: Option<KnowledgeStatus>,
    pub board_id: Option<Id>,
    pub knowledge_type: Option<KnowledgeType>,
    /// Only live approved items with open flags, most recently flagged first.
    pub flagged: bool,
    pub cursor: Option<String>,
    pub limit: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct KnowledgePage {
    pub items: Vec<KnowledgeItemView>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct KnowledgeRevisionPatch {
    pub scope: Option<KnowledgeScope>,
    pub board_id: Option<Option<Id>>,
    pub agent_id: Option<Option<Id>>,
    pub knowledge_type: Option<KnowledgeType>,
    pub title: Option<String>,
    pub content: Option<String>,
    pub confidence: Option<KnowledgeConfidence>,
}

#[derive(Clone, Copy)]
struct LockedItem {
    version: i32,
    status: KnowledgeStatus,
    current_revision_id: Id,
    supersedes_item_id: Option<Id>,
    superseded_by: Option<Id>,
}

pub struct KnowledgeService<'a> {
    pool: &'a PgPool,
    config: &'a KnowledgeConfig,
}

impl<'a> KnowledgeService<'a> {
    pub fn new(pool: &'a PgPool, config: &'a KnowledgeConfig) -> Self {
        Self { pool, config }
    }

    pub async fn create_manual(
        &self,
        user_id: Id,
        mut input: KnowledgeRevisionInput,
    ) -> Result<KnowledgeItemView, KnowledgeError> {
        validate_revision(&mut input).map_err(KnowledgeError::Validation)?;
        let mut tx = self.pool.begin().await?;
        self.enforce_capacity(&mut tx, &input, None).await?;
        let item_id = self
            .insert_item_revision(
                &mut tx,
                user_id,
                &input,
                None,
                None,
                KnowledgeStatus::Pending,
                None,
                None,
            )
            .await?;
        tx.commit().await?;
        self.get(item_id).await
    }

    /// Insert one validated compaction candidate. Idempotent per
    /// `(batch_id, candidate_index)`; policy-approved items activate immediately.
    pub async fn create_from_compaction_in_tx(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        provenance: CompactionProvenance<'_>,
        mut input: KnowledgeRevisionInput,
        status: KnowledgeStatus,
        policy_decision: &str,
        policy_reason: &str,
    ) -> Result<Id, KnowledgeError> {
        validate_revision(&mut input).map_err(KnowledgeError::Validation)?;
        if let Some(existing) = sqlx::query_scalar::<_, Id>(
            "SELECT id FROM knowledge_items WHERE compaction_batch_id = $1 AND compaction_candidate_index = $2",
        )
        .bind(provenance.batch_id)
        .bind(provenance.candidate_index)
        .fetch_optional(&mut **tx)
        .await?
        {
            return Ok(existing);
        }
        self.enforce_capacity(tx, &input, None).await?;
        let approval_mode = (status == KnowledgeStatus::Approved).then_some("policy");
        let item_id = self
            .insert_item_revision(
                tx,
                Id::nil(),
                &input,
                provenance.supersedes_item_id,
                Some((provenance.batch_id, provenance.candidate_index)),
                status,
                approval_mode,
                Some((policy_decision, policy_reason)),
            )
            .await?;
        for ticket_id in provenance.source_ticket_ids {
            sqlx::query(
                "INSERT INTO knowledge_item_sources (item_id, ticket_id) VALUES ($1, $2) ON CONFLICT DO NOTHING",
            )
            .bind(item_id)
            .bind(ticket_id)
            .execute(&mut **tx)
            .await?;
        }
        if status == KnowledgeStatus::Approved {
            let revision_id: Id =
                sqlx::query_scalar("SELECT current_revision_id FROM knowledge_items WHERE id = $1")
                    .bind(item_id)
                    .fetch_one(&mut **tx)
                    .await?;
            activate_revision(tx, item_id, revision_id, self.config).await?;
        }
        Ok(item_id)
    }

    /// Insert an item proposed by a working agent. It is always Pending, scoped
    /// to the run's board and sourced from the run's ticket; the auto-save
    /// policy never applies. The run is recorded as its provenance.
    pub async fn create_from_run_in_tx(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        run: RunProposal,
        mut input: KnowledgeRevisionInput,
        citations: &[ResolvedCitation],
        web_citations: &[WebCitation],
    ) -> Result<Id, KnowledgeError> {
        input.scope = KnowledgeScope::Board;
        input.board_id = Some(run.board_id);
        input.agent_id = None;
        input.source_type = KnowledgeSourceType::Ticket;
        input.source_id = Some(run.ticket_id);
        input.source_run_id = Some(run.run_id);
        validate_revision(&mut input).map_err(KnowledgeError::Validation)?;
        self.enforce_capacity(tx, &input, None).await?;
        let item_id = self
            .insert_item_revision(
                tx,
                Id::nil(),
                &input,
                None,
                None,
                KnowledgeStatus::Pending,
                None,
                Some(("human_review", PROPOSED_BY_AGENT_REASON)),
            )
            .await?;
        let revision_id: Id =
            sqlx::query_scalar("SELECT current_revision_id FROM knowledge_items WHERE id = $1")
                .bind(item_id)
                .fetch_one(&mut **tx)
                .await?;
        insert_citations(tx, revision_id, run.repo_id, citations).await?;
        insert_web_citations(tx, revision_id, web_citations).await?;
        Ok(item_id)
    }

    pub async fn get(&self, item_id: Id) -> Result<KnowledgeItemView, KnowledgeError> {
        let sql = format!("{VIEW_SELECT} WHERE i.id = $1");
        let row = sqlx::query(&sql)
            .bind(item_id)
            .fetch_optional(self.pool)
            .await?
            .ok_or(KnowledgeError::NotFound)?;
        let mut item = row_to_view(&row)?;
        attach_web_citations(self.pool, std::slice::from_mut(&mut item)).await?;
        Ok(item)
    }

    /// Freshness of the item's active revision (the current one when it has
    /// none), with the citations behind it.
    pub async fn freshness(&self, item_id: Id) -> Result<KnowledgeFreshness, KnowledgeError> {
        let revision_id: Id = sqlx::query_scalar(
            "SELECT COALESCE(active_revision_id, current_revision_id) FROM knowledge_items WHERE id = $1",
        )
        .bind(item_id)
        .fetch_optional(self.pool)
        .await?
        .ok_or(KnowledgeError::NotFound)?;
        let state = freshness_for(self.pool, &[revision_id])
            .await
            .get(&revision_id)
            .map_or(Freshness::Unknown, |report| report.state);
        let rows: Vec<(String, Option<String>, Option<String>)> = sqlx::query_as(
            r#"
            SELECT c.path, repo.name, c.commit_sha
            FROM knowledge_citations c
            LEFT JOIN repos repo ON repo.id = c.repo_id
            WHERE c.revision_id = $1
            ORDER BY c.created_at, c.path
            "#,
        )
        .bind(revision_id)
        .fetch_all(self.pool)
        .await?;
        let citations = rows
            .into_iter()
            .map(|(path, repo_name, commit_sha)| KnowledgeCitationView {
                path,
                repo_name,
                commit_sha,
            })
            .collect();
        Ok(KnowledgeFreshness { state, citations })
    }

    /// Open flags on the item's active revision, newest first.
    pub async fn open_flags(
        &self,
        item_id: Id,
    ) -> Result<Vec<KnowledgeFlagView>, KnowledgeError> {
        let active_revision_id: Option<Id> =
            sqlx::query_scalar("SELECT active_revision_id FROM knowledge_items WHERE id = $1")
                .bind(item_id)
                .fetch_optional(self.pool)
                .await?
                .ok_or(KnowledgeError::NotFound)?;
        let rows: Vec<(String, String, Option<String>, OffsetDateTime)> = sqlx::query_as(
            r#"
            SELECT f.verdict, f.reason, a.name, f.created_at
            FROM knowledge_open_flags f
            LEFT JOIN agents a ON a.id = f.agent_id
            WHERE f.revision_id = $1
            ORDER BY f.created_at DESC, f.id
            "#,
        )
        .bind(active_revision_id)
        .fetch_all(self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(
                |(verdict, reason, agent_name, created_at)| KnowledgeFlagView {
                    verdict,
                    reason,
                    agent_name,
                    created_at,
                },
            )
            .collect())
    }

    /// Close every open flag on the item's active revision. The rows stay, and
    /// the item itself does not change.
    pub async fn dismiss_flags(&self, item_id: Id) -> Result<KnowledgeItemView, KnowledgeError> {
        let mut tx = self.pool.begin().await?;
        let active_revision_id: Option<Id> = sqlx::query_scalar(
            "SELECT active_revision_id FROM knowledge_items WHERE id = $1 FOR UPDATE",
        )
        .bind(item_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(KnowledgeError::NotFound)?;
        sqlx::query(
            r#"
            UPDATE knowledge_feedback SET dismissed_at = now()
            WHERE revision_id = $1
              AND verdict IN ('outdated', 'wrong')
              AND dismissed_at IS NULL
            "#,
        )
        .bind(active_revision_id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        self.get(item_id).await
    }

    /// Near-duplicate assist for pending inbox review via full-text match
    /// against approved, live knowledge.
    pub async fn find_similar(
        &self,
        item_id: Id,
        limit: Option<usize>,
    ) -> Result<Vec<SimilarKnowledgeNeighbor>, KnowledgeError> {
        let item = self.get(item_id).await?;
        if item.status != KnowledgeStatus::Pending {
            return Err(KnowledgeError::Validation(
                "similar neighbors are only available for pending knowledge items".into(),
            ));
        }
        let limit = limit
            .unwrap_or(INBOX_SIMILAR_DEFAULT_LIMIT)
            .clamp(1, INBOX_SIMILAR_MAX_LIMIT);
        let content: String = item.content.chars().take(32_000).collect();
        Ok(find_similar_inbox(
            self.pool,
            item_id,
            &item.title,
            &content,
            item.board_id,
            scope_to_str(item.scope),
            limit,
        )
        .await?)
    }

    pub async fn list(&self, filter: KnowledgeListFilter) -> Result<KnowledgePage, KnowledgeError> {
        let limit = filter
            .limit
            .unwrap_or(self.config.retrieval.default_page_size)
            .clamp(1, self.config.retrieval.max_page_size.min(100));
        let (cursor_at, cursor_id) = match filter.cursor.as_deref() {
            Some(cursor) => {
                let (timestamp, id) = parse_cursor(cursor)?;
                (Some(timestamp), Some(id))
            }
            None => (None, None),
        };
        let sql = if filter.flagged {
            format!(
                r#"{VIEW_SELECT}
CROSS JOIN LATERAL (
    SELECT max(o.created_at) AS flagged_at FROM knowledge_open_flags o
    WHERE o.revision_id = i.active_revision_id
) flags
WHERE flags.flagged_at IS NOT NULL
  AND i.status = 'approved'
  AND i.superseded_by IS NULL
  AND (i.expires_at IS NULL OR i.expires_at > now())
  AND ($1::text IS NULL OR i.status = $1)
  AND ($2::varchar IS NULL OR r.board_id = $2)
  AND ($3::text IS NULL OR r.knowledge_type = $3)
  AND ($4::timestamptz IS NULL OR (flags.flagged_at, i.id) < ($4, $5))
ORDER BY flags.flagged_at DESC, i.id DESC
LIMIT $6"#
            )
        } else {
            format!(
                r#"{VIEW_SELECT}
WHERE ($1::text IS NULL OR i.status = $1)
  AND ($2::varchar IS NULL OR r.board_id = $2)
  AND ($3::text IS NULL OR r.knowledge_type = $3)
  AND ($4::timestamptz IS NULL OR (i.updated_at, i.id) < ($4, $5))
ORDER BY i.updated_at DESC, i.id DESC
LIMIT $6"#
            )
        };
        let rows = sqlx::query(&sql)
            .bind(filter.status.map(status_to_str))
            .bind(filter.board_id)
            .bind(filter.knowledge_type.map(type_to_str))
            .bind(cursor_at)
            .bind(cursor_id)
            .bind((limit + 1) as i64)
            .fetch_all(self.pool)
            .await?;
        let has_more = rows.len() > limit;
        let mut items = rows
            .iter()
            .take(limit)
            .map(row_to_view)
            .collect::<Result<Vec<_>, _>>()?;
        attach_web_citations(self.pool, &mut items).await?;
        let next_cursor = match (has_more, items.last()) {
            (true, Some(item)) if filter.flagged => {
                let flagged_at: OffsetDateTime = rows[limit - 1].try_get("last_flagged_at")?;
                Some(format_cursor(flagged_at, item.id))
            }
            (true, Some(item)) => Some(format_cursor(item.updated_at, item.id)),
            _ => None,
        };
        items.shrink_to_fit();
        Ok(KnowledgePage { items, next_cursor })
    }

    pub async fn approve(
        &self,
        item_id: Id,
        expected_version: i32,
        user_id: Id,
    ) -> Result<KnowledgeItemView, KnowledgeError> {
        let mut tx = self.pool.begin().await?;
        let item = lock_item_for_activation(&mut tx, item_id).await?;
        check_version(item, expected_version)?;
        if item.superseded_by.is_none() {
            let revision =
                sqlx::query("SELECT scope, board_id FROM knowledge_revisions WHERE id = $1")
                    .bind(item.current_revision_id)
                    .fetch_one(&mut *tx)
                    .await?;
            let scope = parse_scope(revision.try_get("scope")?)?;
            let board_id = revision.try_get("board_id")?;
            self.enforce_capacity_for_scope(&mut tx, scope, board_id, Some(item_id))
                .await?;
        }
        sqlx::query(
            r#"
            UPDATE knowledge_items
            SET status = 'approved', version = version + 1,
                approved_by = $2, approved_at = now(), approval_mode = 'human',
                rejection_reason = NULL, stale_at = NULL, updated_at = now()
            WHERE id = $1
            "#,
        )
        .bind(item_id)
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(map_database_error)?;
        activate_revision(&mut tx, item_id, item.current_revision_id, self.config).await?;
        tx.commit().await?;
        self.get(item_id).await
    }

    pub async fn edit(
        &self,
        item_id: Id,
        expected_version: i32,
        user_id: Id,
        patch: KnowledgeRevisionPatch,
    ) -> Result<KnowledgeItemView, KnowledgeError> {
        let mut tx = self.pool.begin().await?;
        let item = lock_item(&mut tx, item_id).await?;
        check_version(item, expected_version)?;
        let row = sqlx::query(
            r#"
            SELECT r.revision_number, r.scope, r.board_id, r.agent_id, r.knowledge_type,
                   r.title, r.content, r.source_type, r.source_id,
                   provenance.run_id AS source_run_id, r.confidence
            FROM knowledge_revisions r
            LEFT JOIN knowledge_provenance provenance ON provenance.id = r.provenance_id
            WHERE r.id = $1
            "#,
        )
        .bind(item.current_revision_id)
        .fetch_one(&mut *tx)
        .await?;
        let mut input = KnowledgeRevisionInput {
            scope: patch.scope.unwrap_or(parse_scope(row.try_get("scope")?)?),
            board_id: patch.board_id.unwrap_or(row.try_get("board_id")?),
            agent_id: patch.agent_id.unwrap_or(row.try_get("agent_id")?),
            knowledge_type: patch
                .knowledge_type
                .unwrap_or(parse_type(row.try_get("knowledge_type")?)?),
            title: patch.title.unwrap_or(row.try_get("title")?),
            content: patch.content.unwrap_or(row.try_get("content")?),
            source_type: parse_source_type(row.try_get("source_type")?)?,
            source_id: row.try_get("source_id")?,
            source_run_id: row.try_get("source_run_id")?,
            confidence: patch
                .confidence
                .unwrap_or(parse_confidence(row.try_get("confidence")?)?),
        };
        validate_revision(&mut input).map_err(KnowledgeError::Validation)?;
        if item.superseded_by.is_none()
            && matches!(
                item.status,
                KnowledgeStatus::Pending | KnowledgeStatus::Approved
            )
        {
            self.enforce_capacity(&mut tx, &input, Some(item_id))
                .await?;
        }
        let revision_id = insert_revision(
            &mut tx,
            item_id,
            row.try_get::<i32, _>("revision_number")? + 1,
            user_id,
            &input,
        )
        .await?;
        copy_citations(&mut tx, item.current_revision_id, revision_id).await?;
        copy_web_citations(&mut tx, item.current_revision_id, revision_id).await?;
        sqlx::query(
            "UPDATE knowledge_items SET current_revision_id = $2, version = version + 1, updated_at = now() WHERE id = $1",
        )
        .bind(item_id)
        .bind(revision_id)
        .execute(&mut *tx)
        .await?;
        if item.status == KnowledgeStatus::Approved {
            activate_revision(&mut tx, item_id, revision_id, self.config).await?;
        }
        tx.commit().await?;
        self.get(item_id).await
    }

    pub async fn reject(
        &self,
        item_id: Id,
        expected_version: i32,
        reason: Option<&str>,
    ) -> Result<KnowledgeItemView, KnowledgeError> {
        self.simple_lifecycle(item_id, expected_version, "rejected", reason.map(str::trim))
            .await
    }

    pub async fn mark_stale(
        &self,
        item_id: Id,
        expected_version: i32,
    ) -> Result<KnowledgeItemView, KnowledgeError> {
        self.simple_lifecycle(item_id, expected_version, "stale", None)
            .await
    }

    pub async fn expire(
        &self,
        item_id: Id,
        expected_version: i32,
        expires_at: OffsetDateTime,
    ) -> Result<KnowledgeItemView, KnowledgeError> {
        let mut tx = self.pool.begin().await?;
        let item = lock_item(&mut tx, item_id).await?;
        check_version(item, expected_version)?;
        sqlx::query(
            "UPDATE knowledge_items SET expires_at = $2, version = version + 1, updated_at = now() WHERE id = $1",
        )
        .bind(item_id)
        .bind(expires_at)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        self.get(item_id).await
    }

    /// Create the Pending replacement for `item_id`. Its citations come from
    /// the item whose text it copies: `citations_from` when given, otherwise
    /// the superseded item.
    pub async fn supersede(
        &self,
        item_id: Id,
        expected_version: i32,
        user_id: Id,
        mut replacement: KnowledgeRevisionInput,
        citations_from: Option<Id>,
    ) -> Result<KnowledgeItemView, KnowledgeError> {
        validate_revision(&mut replacement).map_err(KnowledgeError::Validation)?;
        let mut tx = self.pool.begin().await?;
        let item = lock_item(&mut tx, item_id).await?;
        check_version(item, expected_version)?;
        if item.superseded_by.is_some() {
            return Err(KnowledgeError::AlreadySupersededConflict);
        }
        let has_live_replacement: bool = sqlx::query_scalar(
            r#"
            SELECT EXISTS (
                SELECT 1 FROM knowledge_items
                WHERE supersedes_item_id = $1
                  AND status IN ('pending', 'approved')
            )
            "#,
        )
        .bind(item_id)
        .fetch_one(&mut *tx)
        .await?;
        if has_live_replacement {
            return Err(KnowledgeError::LiveReplacementConflict);
        }
        let source_revision_id = match citations_from {
            None => item.current_revision_id,
            Some(source_id) => {
                sqlx::query_scalar("SELECT current_revision_id FROM knowledge_items WHERE id = $1")
                    .bind(source_id)
                    .fetch_optional(&mut *tx)
                    .await?
                    .ok_or(KnowledgeError::NotFound)?
            }
        };
        self.enforce_capacity(&mut tx, &replacement, None).await?;
        let replacement_id = self
            .insert_item_revision(
                &mut tx,
                user_id,
                &replacement,
                Some(item_id),
                None,
                KnowledgeStatus::Pending,
                None,
                None,
            )
            .await?;
        let replacement_revision_id: Id =
            sqlx::query_scalar("SELECT current_revision_id FROM knowledge_items WHERE id = $1")
                .bind(replacement_id)
                .fetch_one(&mut *tx)
                .await?;
        copy_citations(&mut tx, source_revision_id, replacement_revision_id).await?;
        copy_web_citations(&mut tx, source_revision_id, replacement_revision_id).await?;
        sqlx::query(
            "UPDATE knowledge_items SET version = version + 1, updated_at = now() WHERE id = $1",
        )
        .bind(item_id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        self.get(replacement_id).await
    }

    async fn simple_lifecycle(
        &self,
        item_id: Id,
        expected_version: i32,
        status: &str,
        reason: Option<&str>,
    ) -> Result<KnowledgeItemView, KnowledgeError> {
        let mut tx = self.pool.begin().await?;
        let item = lock_item(&mut tx, item_id).await?;
        check_version(item, expected_version)?;
        let stale_at = (status == "stale").then_some(OffsetDateTime::now_utc());
        sqlx::query(
            r#"
            UPDATE knowledge_items
            SET status = $2, version = version + 1, active_revision_id = NULL,
                rejection_reason = CASE WHEN $2 = 'rejected' THEN $3 ELSE rejection_reason END,
                stale_at = COALESCE($4, stale_at), updated_at = now()
            WHERE id = $1
            "#,
        )
        .bind(item_id)
        .bind(status)
        .bind(reason)
        .bind(stale_at)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        self.get(item_id).await
    }

    async fn enforce_capacity(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        input: &KnowledgeRevisionInput,
        exclude_item_id: Option<Id>,
    ) -> Result<(), KnowledgeError> {
        self.enforce_capacity_for_scope(tx, input.scope, input.board_id, exclude_item_id)
            .await
    }

    async fn enforce_capacity_for_scope(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        scope: KnowledgeScope,
        board_id: Option<Id>,
        exclude_item_id: Option<Id>,
    ) -> Result<(), KnowledgeError> {
        enforce_capacity_for_scope(tx, &self.config.retrieval, scope, board_id, exclude_item_id)
            .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn insert_item_revision(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        user_id: Id,
        input: &KnowledgeRevisionInput,
        supersedes_item_id: Option<Id>,
        compaction: Option<(Id, i32)>,
        status: KnowledgeStatus,
        approval_mode: Option<&str>,
        policy: Option<(&str, &str)>,
    ) -> Result<Id, KnowledgeError> {
        let item_id = Id::new();
        let revision_id = Id::new();
        let created_by = (user_id != Id::nil()).then_some(user_id);
        let (policy_decision, policy_reason) = policy.unzip();
        let (compaction_batch_id, compaction_candidate_index) = compaction.unzip();
        sqlx::query(
            r#"
            INSERT INTO knowledge_items (
                id, status, approved_at, approval_mode, policy_decision, policy_reason,
                supersedes_item_id, created_by, compaction_batch_id, compaction_candidate_index
            ) VALUES (
                $1, $2, CASE WHEN $2 = 'approved' THEN now() END, $3, $4, $5,
                $6, $7, $8, $9
            )
            "#,
        )
        .bind(item_id)
        .bind(status_to_str(status))
        .bind(approval_mode)
        .bind(policy_decision)
        .bind(policy_reason)
        .bind(supersedes_item_id)
        .bind(created_by)
        .bind(compaction_batch_id)
        .bind(compaction_candidate_index)
        .execute(&mut **tx)
        .await
        .map_err(map_database_error)?;
        insert_revision_with_id(tx, revision_id, item_id, 1, created_by, input).await?;
        sqlx::query("UPDATE knowledge_items SET current_revision_id = $2 WHERE id = $1")
            .bind(item_id)
            .bind(revision_id)
            .execute(&mut **tx)
            .await?;
        Ok(item_id)
    }
}

/// Make an approved item's current revision retrievable and complete any
/// pending supersession in the same transaction.
pub async fn activate_revision(
    tx: &mut Transaction<'_, Postgres>,
    item_id: Id,
    revision_id: Id,
    config: &KnowledgeConfig,
) -> Result<bool, KnowledgeError> {
    let candidate = lock_item_for_activation(tx, item_id).await?;
    if candidate.current_revision_id != revision_id || candidate.status != KnowledgeStatus::Approved
    {
        return Ok(false);
    }

    let revision = sqlx::query("SELECT scope, board_id FROM knowledge_revisions WHERE id = $1")
        .bind(revision_id)
        .fetch_one(&mut **tx)
        .await?;
    enforce_capacity_for_scope(
        tx,
        &config.retrieval,
        parse_scope(revision.try_get("scope")?)?,
        revision.try_get("board_id")?,
        Some(item_id),
    )
    .await?;

    if let Some(original_id) = candidate.supersedes_item_id {
        // lock_item_for_activation already holds this original row lock.
        let original = sqlx::query("SELECT superseded_by FROM knowledge_items WHERE id = $1")
            .bind(original_id)
            .fetch_optional(&mut **tx)
            .await?
            .ok_or(KnowledgeError::ActivationConflict)?;
        let superseded_by: Option<Id> = original.try_get("superseded_by")?;
        match superseded_by {
            None => {
                sqlx::query(
                    r#"
                    UPDATE knowledge_items
                    SET superseded_by = $2, version = version + 1, updated_at = now()
                    WHERE id = $1
                    "#,
                )
                .bind(original_id)
                .bind(item_id)
                .execute(&mut **tx)
                .await?;
            }
            Some(existing) if existing == item_id => {}
            Some(_) => return Err(KnowledgeError::LiveReplacementConflict),
        }
    }

    let activated = sqlx::query(
        r#"
        UPDATE knowledge_items
        SET active_revision_id = $2, updated_at = now()
        WHERE id = $1 AND current_revision_id = $2 AND status = 'approved'
        "#,
    )
    .bind(item_id)
    .bind(revision_id)
    .execute(&mut **tx)
    .await?;
    if activated.rows_affected() != 1 {
        return Err(KnowledgeError::ActivationConflict);
    }
    Ok(true)
}

async fn enforce_capacity_for_scope(
    tx: &mut Transaction<'_, Postgres>,
    config: &KnowledgeRetrievalConfig,
    scope: KnowledgeScope,
    board_id: Option<Id>,
    exclude_item_id: Option<Id>,
) -> Result<(), KnowledgeError> {
    sqlx::query("LOCK TABLE knowledge_items IN SHARE ROW EXCLUSIVE MODE")
        .execute(&mut **tx)
        .await?;
    match scope {
        KnowledgeScope::Workspace => {
            let count: i64 = sqlx::query_scalar(
                r#"
                SELECT count(*)
                FROM knowledge_items i
                JOIN knowledge_revisions current_r ON current_r.id = i.current_revision_id
                LEFT JOIN knowledge_revisions active_r ON active_r.id = i.active_revision_id
                WHERE i.superseded_by IS NULL
                  AND ($1::varchar IS NULL OR i.id <> $1)
                  AND (
                        (
                            (i.status = 'pending' OR (
                                i.status = 'approved'
                                AND (i.expires_at IS NULL OR i.expires_at > now())
                            ))
                            AND current_r.scope = 'workspace'
                        )
                        OR (
                            i.status = 'approved'
                            AND (i.expires_at IS NULL OR i.expires_at > now())
                            AND active_r.scope = 'workspace'
                        )
                      )
                "#,
            )
            .bind(exclude_item_id)
            .fetch_one(&mut **tx)
            .await?;
            if count >= config.max_active_workspace {
                return Err(KnowledgeError::Capacity(format!(
                    "workspace limit {} reached",
                    config.max_active_workspace
                )));
            }
        }
        KnowledgeScope::Board | KnowledgeScope::Agent => {
            let board_id =
                board_id.ok_or_else(|| KnowledgeError::Validation("boardId is required".into()))?;
            let count: i64 = sqlx::query_scalar(
                r#"
                SELECT count(*)
                FROM knowledge_items i
                JOIN knowledge_revisions current_r ON current_r.id = i.current_revision_id
                LEFT JOIN knowledge_revisions active_r ON active_r.id = i.active_revision_id
                WHERE i.superseded_by IS NULL
                  AND ($2::varchar IS NULL OR i.id <> $2)
                  AND (
                        (
                            (i.status = 'pending' OR (
                                i.status = 'approved'
                                AND (i.expires_at IS NULL OR i.expires_at > now())
                            ))
                            AND current_r.board_id = $1
                        )
                        OR (
                            i.status = 'approved'
                            AND (i.expires_at IS NULL OR i.expires_at > now())
                            AND active_r.board_id = $1
                        )
                      )
                "#,
            )
            .bind(board_id)
            .bind(exclude_item_id)
            .fetch_one(&mut **tx)
            .await?;
            if count >= config.max_active_per_board {
                return Err(KnowledgeError::Capacity(format!(
                    "board limit {} reached",
                    config.max_active_per_board
                )));
            }
        }
    }
    Ok(())
}

/// An existing item that says nearly the same thing as a proposal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CloseItem {
    pub item_id: Id,
    /// A reviewer already turned this text down.
    pub rejected: bool,
}

/// An approved, pending or rejected item on the board (or workspace-wide) that
/// says nearly the same thing, best match first. `None` when nothing scores at
/// least [`PROPOSE_DUPLICATE_SCORE`].
pub async fn find_close_item(
    conn: &mut sqlx::PgConnection,
    board_id: Id,
    title: &str,
    content: &str,
) -> Result<Option<CloseItem>, sqlx::Error> {
    let Some(tsquery) = build_tsquery(title, content) else {
        return Ok(None);
    };
    let rows = sqlx::query(
        r#"
        WITH query AS (
            SELECT to_tsquery('simple'::regconfig, coppice_unaccent($2::text)) AS q,
                   coppice_unaccent($3::text) AS proposed_title,
                   coppice_unaccent($4::text) AS proposed_content
        )
        SELECT i.id AS item_id, i.status,
               coppice_unaccent(r.title) AS folded_title,
               coppice_unaccent(r.content) AS folded_content,
               query.proposed_title, query.proposed_content
        FROM knowledge_items i
        JOIN knowledge_revisions r ON r.id = COALESCE(i.active_revision_id, i.current_revision_id)
        CROSS JOIN query
        WHERE i.status IN ('approved', 'pending', 'rejected')
          AND i.superseded_by IS NULL
          AND (i.status = 'rejected' OR i.expires_at IS NULL OR i.expires_at > now())
          AND (r.scope = 'workspace' OR (r.scope = 'board' AND r.board_id = $1))
          AND r.search_vector @@ query.q
        ORDER BY ts_rank_cd(r.search_vector, query.q) DESC, i.id ASC
        LIMIT 50
        "#,
    )
    .bind(board_id)
    .bind(tsquery)
    .bind(title)
    .bind(content)
    .fetch_all(conn)
    .await?;
    let mut best: Option<(f64, CloseItem)> = None;
    for row in rows {
        let score = near_duplicate_score(
            row.try_get("proposed_title")?,
            row.try_get("proposed_content")?,
            row.try_get("folded_title")?,
            row.try_get("folded_content")?,
        );
        if score >= PROPOSE_DUPLICATE_SCORE && best.is_none_or(|(top, _)| score > top) {
            let status: &str = row.try_get("status")?;
            best = Some((
                score,
                CloseItem {
                    item_id: row.try_get("item_id")?,
                    rejected: status == "rejected",
                },
            ));
        }
    }
    Ok(best.map(|(_, item)| item))
}

fn map_database_error(error: sqlx::Error) -> KnowledgeError {
    if error
        .as_database_error()
        .and_then(|database_error| database_error.constraint())
        == Some(ONE_LIVE_REPLACEMENT_INDEX)
    {
        KnowledgeError::LiveReplacementConflict
    } else {
        KnowledgeError::Database(error)
    }
}

async fn lock_item(
    tx: &mut Transaction<'_, Postgres>,
    item_id: Id,
) -> Result<LockedItem, KnowledgeError> {
    let row = sqlx::query(
        "SELECT version, status, current_revision_id, supersedes_item_id, superseded_by FROM knowledge_items WHERE id = $1 FOR UPDATE",
    )
    .bind(item_id)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(KnowledgeError::NotFound)?;
    Ok(LockedItem {
        version: row.try_get("version")?,
        status: parse_status(row.try_get("status")?)?,
        current_revision_id: row.try_get("current_revision_id")?,
        supersedes_item_id: row.try_get("supersedes_item_id")?,
        superseded_by: row.try_get("superseded_by")?,
    })
}

async fn lock_item_for_activation(
    tx: &mut Transaction<'_, Postgres>,
    item_id: Id,
) -> Result<LockedItem, KnowledgeError> {
    let discovered = sqlx::query("SELECT supersedes_item_id FROM knowledge_items WHERE id = $1")
        .bind(item_id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(KnowledgeError::NotFound)?;
    let supersedes_item_id: Option<Id> = discovered.try_get("supersedes_item_id")?;

    if let Some(original_id) = supersedes_item_id {
        sqlx::query("SELECT id FROM knowledge_items WHERE id = $1 FOR UPDATE")
            .bind(original_id)
            .fetch_optional(&mut **tx)
            .await?
            .ok_or(KnowledgeError::ActivationConflict)?;
    }

    let item = lock_item(tx, item_id).await?;
    if item.supersedes_item_id != supersedes_item_id {
        return Err(KnowledgeError::ActivationConflict);
    }
    Ok(item)
}

fn check_version(item: LockedItem, expected: i32) -> Result<(), KnowledgeError> {
    if item.version != expected {
        return Err(KnowledgeError::VersionConflict {
            current_version: item.version,
        });
    }
    Ok(())
}

async fn insert_revision(
    tx: &mut Transaction<'_, Postgres>,
    item_id: Id,
    revision_number: i32,
    user_id: Id,
    input: &KnowledgeRevisionInput,
) -> Result<Id, sqlx::Error> {
    let id = Id::new();
    insert_revision_with_id(tx, id, item_id, revision_number, Some(user_id), input).await?;
    Ok(id)
}

async fn insert_revision_with_id(
    tx: &mut Transaction<'_, Postgres>,
    id: Id,
    item_id: Id,
    revision_number: i32,
    user_id: Option<Id>,
    input: &KnowledgeRevisionInput,
) -> Result<(), sqlx::Error> {
    let provenance_id = match input.source_run_id {
        Some(run_id) => Some(provenance_for_run(tx, run_id).await?),
        None => None,
    };
    sqlx::query(
        r#"
        INSERT INTO knowledge_revisions (
            id, item_id, revision_number, scope, board_id, agent_id,
            knowledge_type, title, content, source_type, source_id,
            provenance_id, confidence, created_by
        ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14)
        "#,
    )
    .bind(id)
    .bind(item_id)
    .bind(revision_number)
    .bind(scope_to_str(input.scope))
    .bind(input.board_id)
    .bind(input.agent_id)
    .bind(type_to_str(input.knowledge_type))
    .bind(&input.title)
    .bind(&input.content)
    .bind(source_type_to_str(input.source_type))
    .bind(input.source_id)
    .bind(provenance_id)
    .bind(confidence_to_str(input.confidence))
    .bind(user_id)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// The provenance row for a run, created on first use. It copies the run's
/// ticket, agent and job type, so it outlives the run itself.
async fn provenance_for_run(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Id,
) -> Result<Id, sqlx::Error> {
    sqlx::query_scalar(
        r#"
        INSERT INTO knowledge_provenance (id, run_id, ticket_id, agent_id, job_type, run_created_at)
        SELECT $1, $2, run.ticket_id, run.agent_id, run.job_type, run.created_at
        FROM (SELECT 1) AS one
        LEFT JOIN agent_runs run ON run.id = $2
        ON CONFLICT (run_id) DO UPDATE SET run_id = EXCLUDED.run_id
        RETURNING id
        "#,
    )
    .bind(Id::new())
    .bind(run_id)
    .fetch_one(&mut **tx)
    .await
}

fn row_to_view(row: &sqlx::postgres::PgRow) -> Result<KnowledgeItemView, KnowledgeError> {
    Ok(KnowledgeItemView {
        id: row.try_get("id")?,
        version: row.try_get("version")?,
        status: parse_status(row.try_get("status")?)?,
        revision_id: row.try_get("current_revision_id")?,
        revision_number: row.try_get("revision_number")?,
        active_revision_id: row.try_get("active_revision_id")?,
        scope: parse_scope(row.try_get("scope")?)?,
        board_id: row.try_get("board_id")?,
        board_name: row.try_get("board_name")?,
        agent_id: row.try_get("agent_id")?,
        agent_name: row.try_get("agent_name")?,
        knowledge_type: parse_type(row.try_get("knowledge_type")?)?,
        title: row.try_get("title")?,
        content: row.try_get("content")?,
        source_type: parse_source_type(row.try_get("source_type")?)?,
        source_id: row.try_get("source_id")?,
        source_run_id: row.try_get("source_run_id")?,
        confidence: parse_confidence(row.try_get("confidence")?)?,
        approved_by: row.try_get("approved_by")?,
        approved_at: row.try_get("approved_at")?,
        approval_mode: row.try_get("approval_mode")?,
        policy_decision: row.try_get("policy_decision")?,
        policy_reason: row.try_get("policy_reason")?,
        rejection_reason: row.try_get("rejection_reason")?,
        expires_at: row.try_get("expires_at")?,
        supersedes_item_id: row.try_get("supersedes_item_id")?,
        superseded_by: row.try_get("superseded_by")?,
        stale_at: row.try_get("stale_at")?,
        compaction_batch_id: row.try_get("compaction_batch_id")?,
        compaction_agent_id: row.try_get("compaction_agent_id")?,
        compaction_agent_name: row.try_get("compaction_agent_name")?,
        source_ticket_ids: row.try_get("source_ticket_ids")?,
        usage_count: row.try_get("usage_count")?,
        open_flag_count: row.try_get("open_flag_count")?,
        last_used_at: row.try_get("last_used_at")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
        web_citations: Vec::new(),
    })
}

async fn attach_web_citations(
    pool: &PgPool,
    items: &mut [KnowledgeItemView],
) -> Result<(), KnowledgeError> {
    if items.is_empty() {
        return Ok(());
    }
    let revision_ids: Vec<Id> = items.iter().map(|item| item.revision_id).collect();
    let rows = list_web_citations(pool, &revision_ids).await?;
    for (revision_id, url, retrieved_at) in rows {
        if let Some(item) = items.iter_mut().find(|item| item.revision_id == revision_id) {
            item.web_citations.push(KnowledgeWebCitation {
                url,
                retrieved_at,
            });
        }
    }
    Ok(())
}

pub fn format_cursor(updated_at: OffsetDateTime, id: Id) -> String {
    format!("{}:{id}", updated_at.unix_timestamp_nanos())
}

pub fn parse_cursor(cursor: &str) -> Result<(OffsetDateTime, Id), KnowledgeError> {
    let (timestamp, id) = cursor
        .split_once(':')
        .ok_or_else(|| KnowledgeError::Validation("invalid cursor".into()))?;
    let nanos = timestamp
        .parse::<i128>()
        .map_err(|_| KnowledgeError::Validation("invalid cursor".into()))?;
    let timestamp = OffsetDateTime::from_unix_timestamp_nanos(nanos)
        .map_err(|_| KnowledgeError::Validation("invalid cursor".into()))?;
    let id =
        Id::parse_str(id).map_err(|_| KnowledgeError::Validation("invalid cursor".into()))?;
    Ok((timestamp, id))
}

fn parse_scope(value: &str) -> Result<KnowledgeScope, KnowledgeError> {
    scope_from_str(value).ok_or_else(|| KnowledgeError::Validation("invalid scope".into()))
}
fn parse_type(value: &str) -> Result<KnowledgeType, KnowledgeError> {
    type_from_str(value).ok_or_else(|| KnowledgeError::Validation("invalid type".into()))
}
fn parse_source_type(
    value: &str,
) -> Result<crate::domain::knowledge::KnowledgeSourceType, KnowledgeError> {
    source_type_from_str(value)
        .ok_or_else(|| KnowledgeError::Validation("invalid source type".into()))
}
fn parse_confidence(value: &str) -> Result<KnowledgeConfidence, KnowledgeError> {
    confidence_from_str(value)
        .ok_or_else(|| KnowledgeError::Validation("invalid confidence".into()))
}
fn parse_status(value: &str) -> Result<KnowledgeStatus, KnowledgeError> {
    status_from_str(value).ok_or_else(|| KnowledgeError::Validation("invalid status".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_round_trip_is_stable() {
        let at = OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap();
        let id = Id::new();
        let parsed = parse_cursor(&format_cursor(at, id)).unwrap();
        assert_eq!(parsed, (at, id));
    }

    #[test]
    fn malformed_cursor_is_validation_error() {
        assert!(matches!(
            parse_cursor("not-a-cursor"),
            Err(KnowledgeError::Validation(_))
        ));
    }
}
