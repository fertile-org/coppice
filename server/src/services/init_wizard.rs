//! Init wizard. Confirm creates one repository and one board, then assigns a
//! CLI/model to the live roster. It never inserts agents.
//!
//! Connector choice reads the cached free sign-in check. This module does not
//! spawn a CLI, send a prompt, or call a model.
use crate::domain::Id;

use std::collections::{HashMap, HashSet};
use std::path::Path;

use coppice_connectors::sign_in::Readiness;
use coppice_connectors::MOCK;
use sqlx::{PgPool, Row};
use crate::domain::repo::verification_status_to_str;
use crate::domain::repo::VerificationStatus;
use crate::services::board_service::slugify;
use crate::services::repo_verifier::{verify_local_path, VerifyResult};
use time::OffsetDateTime;

/// Preset id the wizard sends back on confirm. One team, no picker.
pub const STARTER_PRESET_ID: &str = "starter";

/// Role presets in the starter team — the fixed roster, in board order.
pub use crate::domain::agent::ROSTER_PRESET_KEYS as STARTER_PRESET_KEYS;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DetectedConnector {
    pub id: &'static str,
    pub display_name: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Detection {
    /// A connector's free check is not in the cache yet.
    Checking,
    /// Every connector has been checked, and none is Ready.
    NoneReady,
    /// Ready connectors, descriptor order. The first is the default.
    Ready(Vec<DetectedConnector>),
}

/// Ready connectors in descriptor order, after every free check is cached.
///
/// `readiness` returns the cached free check: `None` means that check has not
/// finished. Any missing result stays on Checking so the wizard does not offer
/// a partial list. `mock` is skipped. `Found` is not Ready.
pub fn detect_connector(readiness: impl Fn(&str) -> Option<Readiness>) -> Detection {
    let mut ready = Vec::new();
    for descriptor in coppice_connectors::all() {
        if descriptor.id == MOCK {
            continue;
        }
        match readiness(descriptor.id) {
            None => return Detection::Checking,
            Some(Readiness::Ready) => ready.push(DetectedConnector {
                id: descriptor.id,
                display_name: descriptor.display_name,
            }),
            Some(Readiness::NotOnPath | Readiness::FoundNotSignedIn | Readiness::Found) => {}
        }
    }
    if ready.is_empty() {
        Detection::NoneReady
    } else {
        Detection::Ready(ready)
    }
}

#[derive(Debug, Clone)]
pub struct MemberOverrideInput {
    pub preset_key: String,
    pub connector_id: Option<String>,
    pub model_provider: Option<String>,
    pub model: Option<String>,
}

#[derive(Debug)]
pub struct InitInput {
    pub preset_id: String,
    pub board_name: String,
    pub repo_name: String,
    pub local_path: String,
    pub remote_url: Option<String>,
    pub default_branch: String,
    /// Team CLI. Required when detection is Ready; omit for Create without a CLI.
    pub connector_id: Option<String>,
    pub model_provider: Option<String>,
    pub model: Option<String>,
    pub member_overrides: Vec<MemberOverrideInput>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamMemberView {
    pub preset_key: String,
    pub name: String,
    pub role: String,
}

#[derive(Debug)]
pub struct CreatedAgent {
    pub id: Id,
    pub name: String,
    pub preset_key: String,
}

#[derive(Debug)]
pub struct CreatedInit {
    pub board_id: Id,
    pub repository_id: Id,
    pub agents: Vec<CreatedAgent>,
    /// Connectors that should be turned on after create (team + overrides).
    pub connectors_to_enable: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum InitError {
    #[error("connector check still running")]
    Checking,
    #[error("no connector is ready")]
    NoneReady,
    #[error("unknown team preset")]
    UnknownPreset,
    #[error("path is not a git checkout")]
    NotGit,
    #[error("duplicate local path")]
    DuplicatePath,
    #[error("duplicate board name")]
    DuplicateBoard,
    #[error("validation error: {0}")]
    Validation(&'static str),
    #[error("starter preset is not available")]
    PresetUnavailable,
    #[error("live roster row is missing")]
    MissingRoster,
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

struct NewWorkspace<'a> {
    board_name: &'a str,
    repo_name: &'a str,
    local_path: &'a str,
    remote_url: Option<&'a str>,
    default_branch: &'a str,
    verified: &'a VerifyResult,
}

#[derive(Clone)]
pub struct TeamAssignment {
    pub connector_id: String,
    pub model_provider: Option<String>,
    pub model: Option<String>,
}

pub struct InitWizardService<'a> {
    pool: &'a PgPool,
    /// Kept so callers that already hold templates can construct the service
    /// the same way; create no longer rewrites prompts from them.
    _templates: &'a HashMap<String, String>,
}

impl<'a> InitWizardService<'a> {
    pub fn new(pool: &'a PgPool, templates: &'a HashMap<String, String>) -> Self {
        Self {
            pool,
            _templates: templates,
        }
    }

    /// Live roster names/roles when present; otherwise preset role for structure.
    pub async fn team_members(&self) -> Result<Vec<TeamMemberView>, InitError> {
        let mut loaded = Vec::with_capacity(STARTER_PRESET_KEYS.len());
        for key in STARTER_PRESET_KEYS {
            let live = sqlx::query(
                r#"
                SELECT name, role
                FROM agents
                WHERE preset_source = $1 AND archived_at IS NULL
                "#,
            )
            .bind(key)
            .fetch_optional(self.pool)
            .await?;
            if let Some(row) = live {
                loaded.push(TeamMemberView {
                    preset_key: (*key).to_string(),
                    name: row.get("name"),
                    role: row.get("role"),
                });
                continue;
            }
            let preset = sqlx::query(
                r#"
                SELECT role
                FROM agent_presets
                WHERE key = $1
                "#,
            )
            .bind(key)
            .fetch_optional(self.pool)
            .await?;
            let Some(preset) = preset else {
                return Err(InitError::PresetUnavailable);
            };
            let role: String = preset.get("role");
            loaded.push(TeamMemberView {
                preset_key: (*key).to_string(),
                name: role.clone(),
                role,
            });
        }
        Ok(loaded)
    }

    /// Create the board (and register the folder). When `assignment` is set,
    /// update the live roster's connector/model/enabled only — never insert
    /// agents or rewrite names/prompts. Caller has already validated detection
    /// and Ready connectors.
    pub async fn create(
        &self,
        input: InitInput,
        assignment: Option<&TeamAssignment>,
    ) -> Result<CreatedInit, InitError> {
        if input.preset_id != STARTER_PRESET_ID {
            return Err(InitError::UnknownPreset);
        }
        let board_name = require_text(&input.board_name, "board_name")?;
        let repo_name = require_text(&input.repo_name, "repo_name")?;
        let local_path = require_text(&input.local_path, "local_path")?;
        let default_branch = require_text(&input.default_branch, "default_branch")?;
        let remote_url = input
            .remote_url
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);

        let verified = verify_local_path(Path::new(&local_path));
        if verified.status != VerificationStatus::Ready {
            return Err(InitError::NotGit);
        }

        let overrides = validate_overrides(&input.member_overrides)?;
        let workspace = NewWorkspace {
            board_name: &board_name,
            repo_name: &repo_name,
            local_path: &local_path,
            remote_url: remote_url.as_deref(),
            default_branch: &default_branch,
            verified: &verified,
        };
        match self
            .insert_board_and_assign(&workspace, assignment, &overrides)
            .await
        {
            // A concurrent confirm registered the folder first. Retry once
            // and reuse the row that won.
            Err(InitError::DuplicatePath) => {
                self.insert_board_and_assign(&workspace, assignment, &overrides)
                    .await
            }
            other => other,
        }
    }

    async fn insert_board_and_assign(
        &self,
        workspace: &NewWorkspace<'_>,
        assignment: Option<&TeamAssignment>,
        overrides: &HashMap<String, &MemberOverrideInput>,
    ) -> Result<CreatedInit, InitError> {
        let mut tx = self.pool.begin().await?;

        let repository_id =
            match sqlx::query_scalar::<_, Id>("SELECT id FROM repos WHERE local_path = $1")
                .bind(workspace.local_path)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_db)?
            {
                Some(id) => id,
                None => {
                    let repository_id = Id::new();
                    let now = OffsetDateTime::now_utc();
                    sqlx::query(
                        r#"
                    INSERT INTO repos (
                        id, name, local_path, remote_url, default_branch,
                        verification_status, verification_error, last_verified_at
                    )
                    VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
                    "#,
                    )
                    .bind(repository_id)
                    .bind(workspace.repo_name)
                    .bind(workspace.local_path)
                    .bind(workspace.remote_url)
                    .bind(workspace.default_branch)
                    .bind(verification_status_to_str(workspace.verified.status))
                    .bind(&workspace.verified.error)
                    .bind(now)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_db)?;
                    repository_id
                }
            };

        let board_id = Id::new();
        let slug = slugify(workspace.board_name);
        sqlx::query(
            r#"
            INSERT INTO boards (id, name, slug)
            VALUES ($1, $2, $3)
            "#,
        )
        .bind(board_id)
        .bind(workspace.board_name)
        .bind(&slug)
        .execute(&mut *tx)
        .await
        .map_err(map_db)?;

        let mut agents = Vec::with_capacity(STARTER_PRESET_KEYS.len());
        let mut connectors_to_enable = Vec::new();

        if let Some(team) = assignment {
            connectors_to_enable.push(team.connector_id.clone());
            for key in STARTER_PRESET_KEYS {
                let member_override = overrides.get(*key).copied();
                let resolved = resolve_assignment(team, member_override);
                if let Some(connector) = member_override.and_then(|item| item.connector_id.as_deref())
                {
                    if !connectors_to_enable.iter().any(|id| id == connector) {
                        connectors_to_enable.push(connector.to_string());
                    }
                }

                let existing = sqlx::query(
                    r#"
                    SELECT id, name FROM agents
                    WHERE preset_source = $1 AND archived_at IS NULL
                    "#,
                )
                .bind(key)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_db)?;

                let Some(row) = existing else {
                    return Err(InitError::MissingRoster);
                };
                let agent_id: Id = row.get("id");
                let name: String = row.get("name");

                sqlx::query(
                    r#"
                    UPDATE agents
                    SET
                        connector = $2,
                        model_provider = $3,
                        model = $4,
                        enabled = true,
                        updated_at = now()
                    WHERE id = $1
                    "#,
                )
                .bind(agent_id)
                .bind(&resolved.connector_id)
                .bind(&resolved.model_provider)
                .bind(&resolved.model)
                .execute(&mut *tx)
                .await
                .map_err(map_db)?;

                agents.push(CreatedAgent {
                    id: agent_id,
                    name,
                    preset_key: (*key).to_string(),
                });
            }
        } else {
            // Create without a CLI: leave roster connector/model/enabled alone.
            for key in STARTER_PRESET_KEYS {
                let existing = sqlx::query(
                    r#"
                    SELECT id, name FROM agents
                    WHERE preset_source = $1 AND archived_at IS NULL
                    "#,
                )
                .bind(key)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_db)?;

                let Some(row) = existing else {
                    return Err(InitError::MissingRoster);
                };
                agents.push(CreatedAgent {
                    id: row.get("id"),
                    name: row.get("name"),
                    preset_key: (*key).to_string(),
                });
            }
        }

        tx.commit().await.map_err(map_db)?;
        Ok(CreatedInit {
            board_id,
            repository_id,
            agents,
            connectors_to_enable,
        })
    }
}

/// Build a team assignment after the API has confirmed the connector is Ready.
pub fn team_assignment(
    connector_id: &str,
    model_provider: Option<String>,
    model: Option<String>,
) -> Result<TeamAssignment, InitError> {
    let (model_provider, model) = normalize_model(model_provider, model)?;
    Ok(TeamAssignment {
        connector_id: connector_id.to_string(),
        model_provider,
        model,
    })
}

fn validate_overrides(
    overrides: &[MemberOverrideInput],
) -> Result<HashMap<String, &MemberOverrideInput>, InitError> {
    let mut map = HashMap::new();
    let mut seen = HashSet::new();
    for item in overrides {
        let key = item.preset_key.trim();
        if key.is_empty() {
            return Err(InitError::Validation("preset_key"));
        }
        if !STARTER_PRESET_KEYS.contains(&key) {
            return Err(InitError::Validation("preset_key"));
        }
        if !seen.insert(key.to_string()) {
            return Err(InitError::Validation("preset_key"));
        }
        normalize_model(item.model_provider.clone(), item.model.clone())?;
        map.insert(key.to_string(), item);
    }
    Ok(map)
}

fn resolve_assignment(
    team: &TeamAssignment,
    member_override: Option<&MemberOverrideInput>,
) -> TeamAssignment {
    let Some(item) = member_override else {
        return team.clone();
    };
    let connector_id = item
        .connector_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(team.connector_id.as_str())
        .to_string();

    // Omitted model fields inherit the team. Explicit empty clears to CLI default.
    let (model_provider, model) = match (&item.model_provider, &item.model) {
        (None, None) => (team.model_provider.clone(), team.model.clone()),
        (provider, model) => {
            let provider = provider
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string);
            let model = model
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string);
            match (provider, model) {
                (None, None) => (None, None),
                (Some(p), Some(m)) => (Some(p), Some(m)),
                // Partial pairs were rejected in validate_overrides; treat as CLI default.
                _ => (None, None),
            }
        }
    };

    TeamAssignment {
        connector_id,
        model_provider,
        model,
    }
}

fn normalize_model(
    model_provider: Option<String>,
    model: Option<String>,
) -> Result<(Option<String>, Option<String>), InitError> {
    let provider = model_provider
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let model = model
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    match (&provider, &model) {
        (None, None) | (Some(_), Some(_)) => Ok((provider, model)),
        _ => Err(InitError::Validation("model")),
    }
}

fn require_text(value: &str, field: &'static str) -> Result<String, InitError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(InitError::Validation(field));
    }
    Ok(trimmed.to_string())
}

fn map_db(err: sqlx::Error) -> InitError {
    if let sqlx::Error::Database(db_err) = &err {
        match db_err.constraint() {
            Some("repos_local_path_idx") => return InitError::DuplicatePath,
            Some("boards_slug_key" | "projects_slug_key") => return InitError::DuplicateBoard,
            _ => {}
        }
    }
    InitError::Database(err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use coppice_connectors::{CLAUDE_CODE, CODEX, CURSOR, KILO_CODE, OPENCODE};

    fn readiness_of<'a>(
        pairs: &'a [(&'a str, Readiness)],
    ) -> impl Fn(&str) -> Option<Readiness> + 'a {
        move |id: &str| {
            pairs
                .iter()
                .find(|(key, _)| *key == id)
                .map(|(_, readiness)| *readiness)
        }
    }

    fn checked<'a>(pairs: &'a [(&'a str, Readiness)]) -> Vec<(&'a str, Readiness)> {
        let mut all = pairs.to_vec();
        for id in coppice_connectors::all()
            .iter()
            .map(|d| d.id)
            .filter(|id| *id != MOCK)
        {
            if !all.iter().any(|(key, _)| *key == id) {
                all.push((id, Readiness::NotOnPath));
            }
        }
        all
    }

    #[test]
    fn a_missing_check_stays_on_checking() {
        let detection = detect_connector(readiness_of(&[(CLAUDE_CODE, Readiness::Ready)]));
        assert_eq!(detection, Detection::Checking);
    }

    #[test]
    fn ready_connectors_follow_descriptor_order_and_skip_mock() {
        let pairs = checked(&[
            (MOCK, Readiness::Ready),
            (CURSOR, Readiness::NotOnPath),
            (CLAUDE_CODE, Readiness::Ready),
            (CODEX, Readiness::Ready),
            (KILO_CODE, Readiness::Found),
        ]);
        let detection = detect_connector(readiness_of(&pairs));
        assert_eq!(
            detection,
            Detection::Ready(vec![
                DetectedConnector {
                    id: CLAUDE_CODE,
                    display_name: "Claude Code",
                },
                DetectedConnector {
                    id: CODEX,
                    display_name: "Codex",
                },
            ])
        );
    }

    #[test]
    fn kilo_found_is_not_a_ready_connector() {
        let detection = detect_connector(readiness_of(&checked(&[
            (CURSOR, Readiness::NotOnPath),
            (CLAUDE_CODE, Readiness::FoundNotSignedIn),
            (CODEX, Readiness::NotOnPath),
            (KILO_CODE, Readiness::Found),
            (OPENCODE, Readiness::NotOnPath),
        ])));
        assert_eq!(detection, Detection::NoneReady);
    }

    #[test]
    fn cursor_is_listed_before_claude_when_both_are_ready() {
        let detection = detect_connector(readiness_of(&checked(&[
            (CURSOR, Readiness::Ready),
            (CLAUDE_CODE, Readiness::Ready),
        ])));
        assert_eq!(
            detection,
            Detection::Ready(vec![
                DetectedConnector {
                    id: CURSOR,
                    display_name: "Cursor",
                },
                DetectedConnector {
                    id: CLAUDE_CODE,
                    display_name: "Claude Code",
                },
            ])
        );
    }

    #[test]
    fn override_inherits_omitted_model_fields() {
        let team = TeamAssignment {
            connector_id: "claude-code".into(),
            model_provider: Some("anthropic".into()),
            model: Some("opus".into()),
        };
        let item = MemberOverrideInput {
            preset_key: "qc".into(),
            connector_id: Some("codex".into()),
            model_provider: None,
            model: None,
        };
        let resolved = resolve_assignment(&team, Some(&item));
        assert_eq!(resolved.connector_id, "codex");
        assert_eq!(resolved.model_provider.as_deref(), Some("anthropic"));
        assert_eq!(resolved.model.as_deref(), Some("opus"));
    }

    #[test]
    fn override_empty_model_clears_to_cli_default() {
        let team = TeamAssignment {
            connector_id: "claude-code".into(),
            model_provider: Some("anthropic".into()),
            model: Some("opus".into()),
        };
        let item = MemberOverrideInput {
            preset_key: "qc".into(),
            connector_id: None,
            model_provider: Some(String::new()),
            model: Some(String::new()),
        };
        let resolved = resolve_assignment(&team, Some(&item));
        assert_eq!(resolved.connector_id, "claude-code");
        assert!(resolved.model_provider.is_none());
        assert!(resolved.model.is_none());
    }
}
