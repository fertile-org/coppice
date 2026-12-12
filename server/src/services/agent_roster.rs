//! Startup reconcile: keep one live agent per roster role, archive the rest.

use crate::domain::agent::ROSTER_PRESET_KEYS;
use crate::domain::Id;
use crate::services::plugin_service::PluginService;
use sqlx::{PgPool, Row};
use std::collections::HashMap;
use time::OffsetDateTime;

#[derive(Debug, Clone)]
pub struct RosterPrimary {
    pub connector: String,
    pub model_provider: Option<String>,
    pub model: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum RosterError {
    #[error("roster preset `{0}` is missing")]
    PresetMissing(String),
    #[error("roster template `{0}` is missing")]
    TemplateMissing(String),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

/// Map an existing agent onto a roster key, or `None` if it should be archived
/// as a non-roster leftover (after live refs are remapped).
pub fn map_agent_to_roster_role(preset_source: Option<&str>, role: &str) -> Option<&'static str> {
    if let Some(key) = preset_source {
        if let Some(roster) = ROSTER_PRESET_KEYS.iter().copied().find(|k| *k == key) {
            return Some(roster);
        }
        if key == "reviewer" {
            return Some("tech_lead");
        }
    }
    let role_l = role.to_lowercase();
    if role_l.contains("reviewer")
        || role_l.contains("tech lead")
        || role_l.contains("technical lead")
    {
        return Some("tech_lead");
    }
    None
}

/// Reconcile `agents` to the fixed roster in one transaction.
///
/// Keep the most recently active agent per mapped roster role, remap live
/// references from losers, cancel their queued/running runs, archive extras,
/// then create any missing roles.
pub async fn reconcile_agent_roster(
    pool: &PgPool,
    templates: &HashMap<String, String>,
    primary: &RosterPrimary,
) -> Result<(), RosterError> {
    let mut tx = pool.begin().await?;

    let rows = sqlx::query(
        r#"
        SELECT
            a.id, a.name, a.role, a.responsibilities, a.system_prompt,
            a.connector, a.model_provider, a.model, a.thinking_level,
            a.browser_actions_enabled, a.browser_site_allowlist,
            a.enabled, a.preset_source, a.archived_at,
            a.created_at, a.updated_at,
            COALESCE(
                (SELECT max(r.created_at) FROM agent_runs r WHERE r.agent_id = a.id),
                a.updated_at,
                a.created_at
            ) AS activity_at
        FROM agents a
        WHERE a.archived_at IS NULL
        ORDER BY a.id ASC
        "#,
    )
    .fetch_all(&mut *tx)
    .await?;

    let mut by_role: HashMap<&'static str, Vec<(Id, OffsetDateTime)>> = HashMap::new();
    let mut unmapped: Vec<Id> = Vec::new();

    for row in &rows {
        let id: Id = row.get("id");
        let preset: Option<String> = row.get("preset_source");
        let role: String = row.get("role");
        let activity_at: OffsetDateTime = row.get("activity_at");
        match map_agent_to_roster_role(preset.as_deref(), &role) {
            Some(roster_key) => {
                by_role.entry(roster_key).or_default().push((id, activity_at));
            }
            None => unmapped.push(id),
        }
    }

    let mut keepers: HashMap<&'static str, Id> = HashMap::new();
    let mut losers: Vec<(Id, Option<&'static str>)> = Vec::new();

    for key in ROSTER_PRESET_KEYS {
        let Some(candidates) = by_role.get_mut(key) else {
            continue;
        };
        candidates.sort_by(|a, b| {
            b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0))
        });
        let keeper = candidates[0].0;
        keepers.insert(*key, keeper);
        for (id, _) in candidates.iter().skip(1) {
            losers.push((*id, Some(*key)));
        }
    }

    for id in &unmapped {
        losers.push((*id, None));
    }

    let fallback_keeper = keepers
        .get("tech_lead")
        .or_else(|| keepers.get("pm"))
        .copied()
        .or_else(|| keepers.values().next().copied());

    // Archive losers first so rewriting keeper preset_source cannot collide
    // with a still-live duplicate (e.g. reviewer kept over an existing tech_lead).
    for (loser_id, role_key) in &losers {
        let dest = role_key
            .and_then(|k| keepers.get(k).copied())
            .or(fallback_keeper);
        if let Some(keeper_id) = dest {
            remap_live_refs(&mut tx, *loser_id, keeper_id).await?;
        } else {
            clear_live_refs(&mut tx, *loser_id).await?;
        }
        cancel_open_runs(&mut tx, *loser_id).await?;
        sqlx::query(
            r#"
            UPDATE agents
            SET archived_at = now(), enabled = false, updated_at = now()
            WHERE id = $1 AND archived_at IS NULL
            "#,
        )
        .bind(*loser_id)
        .execute(&mut *tx)
        .await?;
    }

    for (key, keeper) in &keepers {
        sqlx::query(
            r#"
            UPDATE agents
            SET preset_source = $2, updated_at = now()
            WHERE id = $1 AND (preset_source IS DISTINCT FROM $2)
            "#,
        )
        .bind(*keeper)
        .bind(*key)
        .execute(&mut *tx)
        .await?;
    }

    // Modal connector among keepers for creating missing roles.
    let create_primary = modal_primary_among_keepers(&mut tx, &keepers, primary).await?;

    for key in ROSTER_PRESET_KEYS {
        if keepers.contains_key(key) {
            continue;
        }
        let created = create_missing_role(&mut tx, templates, key, &create_primary).await?;
        keepers.insert(*key, created);
    }

    // After dedupe + create: enforce one live agent per roster preset_source.
    // Not in the migration — existing DBs may still have duplicate live rows
    // until this reconcile finishes.
    sqlx::query(
        r#"
        CREATE UNIQUE INDEX IF NOT EXISTS agents_live_preset_source_uidx
          ON agents (preset_source)
          WHERE archived_at IS NULL AND preset_source IS NOT NULL
        "#,
    )
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    // Preset default plugins after commit (needs plugins table, best-effort).
    for key in ROSTER_PRESET_KEYS {
        let Some(agent_id) = keepers.get(key).copied() else {
            continue;
        };
        let defaults: Option<Vec<String>> = sqlx::query_scalar(
            "SELECT default_plugins FROM agent_presets WHERE key = $1",
        )
        .bind(*key)
        .fetch_optional(pool)
        .await?;
        if let Some(plugins) = defaults {
            if plugins.is_empty() {
                continue;
            }
            // Only apply when the agent has no plugin rows yet (fresh create).
            let has_any: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM agent_plugins WHERE agent_id = $1)",
            )
            .bind(agent_id)
            .fetch_one(pool)
            .await?;
            if has_any {
                continue;
            }
            if let Err(err) = PluginService::new(pool)
                .apply_preset_defaults(agent_id, &plugins)
                .await
            {
                tracing::warn!(
                    agent_id = %agent_id,
                    preset = key,
                    error = %err,
                    "failed to apply roster preset default plugins"
                );
            }
        }
    }

    Ok(())
}

async fn modal_primary_among_keepers(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    keepers: &HashMap<&'static str, Id>,
    fallback: &RosterPrimary,
) -> Result<RosterPrimary, RosterError> {
    if keepers.is_empty() {
        return Ok(fallback.clone());
    }
    let ids: Vec<Id> = keepers.values().copied().collect();
    let rows = sqlx::query(
        r#"
        SELECT connector, model_provider, model
        FROM agents
        WHERE id = ANY($1)
        "#,
    )
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await?;

    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut sample: HashMap<String, (Option<String>, Option<String>)> = HashMap::new();
    for row in &rows {
        let connector: String = row.get("connector");
        *counts.entry(connector.clone()).or_default() += 1;
        sample.entry(connector).or_insert_with(|| {
            (row.get("model_provider"), row.get("model"))
        });
    }
    let Some((connector, _)) = counts.into_iter().max_by(|a, b| {
        a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0))
    }) else {
        return Ok(fallback.clone());
    };
    let (model_provider, model) = sample.get(&connector).cloned().unwrap_or((None, None));
    Ok(RosterPrimary {
        connector,
        model_provider,
        model,
    })
}

async fn create_missing_role(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    templates: &HashMap<String, String>,
    key: &str,
    primary: &RosterPrimary,
) -> Result<Id, RosterError> {
    let row = sqlx::query(
        r#"
        SELECT role, responsibilities, default_plugins
        FROM agent_presets
        WHERE key = $1
        "#,
    )
    .bind(key)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(|| RosterError::PresetMissing(key.to_string()))?;

    let system_prompt = templates
        .get(key)
        .cloned()
        .ok_or_else(|| RosterError::TemplateMissing(key.to_string()))?;
    if system_prompt.trim().is_empty() {
        return Err(RosterError::TemplateMissing(key.to_string()));
    }

    let id = Id::new();
    let role: String = row.get("role");
    let responsibilities: Vec<String> = row.get("responsibilities");
    sqlx::query(
        r#"
        INSERT INTO agents (
            id, name, role, responsibilities, system_prompt,
            connector, model_provider, model, enabled, preset_source
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, true, $9)
        "#,
    )
    .bind(id)
    .bind(&role)
    .bind(&role)
    .bind(&responsibilities)
    .bind(&system_prompt)
    .bind(&primary.connector)
    .bind(&primary.model_provider)
    .bind(&primary.model)
    .bind(key)
    .execute(&mut **tx)
    .await?;
    Ok(id)
}

async fn remap_live_refs(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    from: Id,
    to: Id,
) -> Result<(), RosterError> {
    if from == to {
        return Ok(());
    }
    sqlx::query(
        r#"
        UPDATE tickets
        SET assignee_agent_id = $2, updated_at = now()
        WHERE assignee_agent_id = $1
          AND archived_at IS NULL
          AND status <> 'done'
        "#,
    )
    .bind(from)
    .bind(to)
    .execute(&mut **tx)
    .await?;

    sqlx::query(
        r#"
        UPDATE chat_sessions
        SET agent_id = $2
        WHERE agent_id = $1 AND status = 'active'
        "#,
    )
    .bind(from)
    .bind(to)
    .execute(&mut **tx)
    .await?;

    sqlx::query(
        r#"
        UPDATE ticket_mentions
        SET mentioned_agent_id = $2
        WHERE mentioned_agent_id = $1 AND status = 'pending'
        "#,
    )
    .bind(from)
    .bind(to)
    .execute(&mut **tx)
    .await?;

    sqlx::query(
        r#"
        UPDATE workspace_settings
        SET knowledge_compaction_agent_id = $2
        WHERE knowledge_compaction_agent_id = $1
        "#,
    )
    .bind(from)
    .bind(to)
    .execute(&mut **tx)
    .await?;

    Ok(())
}

async fn clear_live_refs(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    from: Id,
) -> Result<(), RosterError> {
    sqlx::query(
        r#"
        UPDATE tickets
        SET assignee_agent_id = NULL, updated_at = now()
        WHERE assignee_agent_id = $1
          AND archived_at IS NULL
          AND status <> 'done'
        "#,
    )
    .bind(from)
    .execute(&mut **tx)
    .await?;

    sqlx::query(
        r#"
        UPDATE workspace_settings
        SET knowledge_compaction_agent_id = NULL
        WHERE knowledge_compaction_agent_id = $1
        "#,
    )
    .bind(from)
    .execute(&mut **tx)
    .await?;

    // Active chats / pending mentions without a keeper stay pointing at the
    // archived agent so history remains valid (FK allows it).
    Ok(())
}

async fn cancel_open_runs(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    agent_id: Id,
) -> Result<(), RosterError> {
    // Cancel open runs and their pending jobs in one statement so workers
    // cannot claim a job whose run just became cancelled.
    sqlx::query(
        r#"
        WITH cancelled AS (
            UPDATE agent_runs
            SET status = 'cancelled', ended_at = now(),
                error_message = COALESCE(
                    error_message,
                    'cancelled: agent archived by roster reconcile'
                )
            WHERE agent_id = $1 AND status IN ('queued', 'running')
            RETURNING id
        )
        UPDATE agent_jobs
        SET status = 'cancelled'
        WHERE status = 'pending'
          AND run_id IN (SELECT id FROM cancelled)
        "#,
    )
    .bind(agent_id)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Default primary for tests / mock builds when no Ready connector is known.
pub fn mock_primary() -> RosterPrimary {
    RosterPrimary {
        connector: coppice_connectors::MOCK.to_string(),
        model_provider: None,
        model: None,
    }
}

/// Pick modal connector among live roster agents, else `fallback`.
pub async fn resolve_roster_primary(
    pool: &PgPool,
    fallback: RosterPrimary,
) -> Result<RosterPrimary, sqlx::Error> {
    let rows = sqlx::query(
        r#"
        SELECT connector, model_provider, model
        FROM agents
        WHERE archived_at IS NULL
          AND preset_source = ANY($1)
        "#,
    )
    .bind(ROSTER_PRESET_KEYS)
    .fetch_all(pool)
    .await?;
    if rows.is_empty() {
        return Ok(fallback);
    }
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut sample: HashMap<String, (Option<String>, Option<String>)> = HashMap::new();
    for row in &rows {
        let connector: String = row.get("connector");
        *counts.entry(connector.clone()).or_default() += 1;
        sample
            .entry(connector)
            .or_insert_with(|| (row.get("model_provider"), row.get("model")));
    }
    let Some((connector, _)) = counts.into_iter().max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)))
    else {
        return Ok(fallback);
    };
    let (model_provider, model) = sample.get(&connector).cloned().unwrap_or((None, None));
    Ok(RosterPrimary {
        connector,
        model_provider,
        model,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::agent::is_roster_preset;

    #[test]
    fn maps_roster_and_reviewer_keys() {
        assert_eq!(map_agent_to_roster_role(Some("pm"), "PM"), Some("pm"));
        assert_eq!(
            map_agent_to_roster_role(Some("reviewer"), "Reviewer"),
            Some("tech_lead")
        );
        assert_eq!(
            map_agent_to_roster_role(None, "Technical Lead"),
            Some("tech_lead")
        );
        assert_eq!(map_agent_to_roster_role(Some("security"), "Security"), None);
        assert_eq!(map_agent_to_roster_role(None, "Custom Ops"), None);
        assert!(is_roster_preset("content_writer"));
        assert!(!is_roster_preset("reviewer"));
    }
}
