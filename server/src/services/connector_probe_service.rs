//! Cached local connector probes and the admin System → Connectors status view.
use crate::domain::Id;

use crate::services::connector_check_service::{
    CheckError as ConnectorCheckError, CheckSummary, ConnectorCheckService,
};
use crate::AppConfig;
use coppice_connectors::probe::{probe, ProbeEnv, ProbeOutcome, ProbeReport};
use coppice_connectors::sign_in::{assess, Readiness};
use coppice_connectors::ConnectorDescriptor;
use serde::Serialize;
use sqlx::PgPool;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::Duration;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(3);

pub type EnvLookup = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

#[derive(Debug, Clone)]
pub struct CachedProbe {
    pub report: ProbeReport,
    pub readiness: Readiness,
    pub probed_at: OffsetDateTime,
}

/// In-memory probe results keyed by connector id. Probes use the shared host
/// environment (login-shell PATH and HOME), the same one real runs get.
pub struct ConnectorProbes {
    cache: RwLock<HashMap<String, CachedProbe>>,
    env_lookup: EnvLookup,
    /// Next `refresh` for an id returns this readiness instead of probing.
    refresh_stubs: RwLock<HashMap<String, Readiness>>,
}

impl Default for ConnectorProbes {
    fn default() -> Self {
        Self::new()
    }
}

impl ConnectorProbes {
    pub fn new() -> Self {
        Self::with_env_lookup(Arc::new(process_env_lookup))
    }

    pub fn with_env_lookup(env_lookup: EnvLookup) -> Self {
        Self {
            cache: RwLock::new(HashMap::new()),
            env_lookup,
            refresh_stubs: RwLock::new(HashMap::new()),
        }
    }

    /// Queue a readiness for the next `refresh` of `id` (tests / stub probes).
    pub fn stub_next_refresh(&self, id: &str, readiness: Readiness) {
        self.refresh_stubs
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id.to_string(), readiness);
    }

    pub fn get(&self, id: &str) -> Option<CachedProbe> {
        self.cache
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .cloned()
    }

    /// Cached free sign-in result. `None` means that connector has not been checked.
    pub fn readiness(&self, id: &str) -> Option<Readiness> {
        self.get(id).map(|cached| cached.readiness)
    }

    /// Record a readiness value without spawning a CLI. The init wizard reads
    /// this cache and does not probe on its own.
    pub fn store_readiness(&self, id: &str, readiness: Readiness) {
        let cached = CachedProbe {
            report: ProbeReport {
                binary: None,
                auth_env_set: Vec::new(),
                auth_paths_found: Vec::new(),
                probe: ProbeOutcome::NotRun,
                probe_proves_auth: false,
            },
            readiness,
            probed_at: OffsetDateTime::UNIX_EPOCH,
        };
        self.cache
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id.to_string(), cached);
    }

    /// Re-probes one diagnosable connector; `None` for `mock`, unknown ids,
    /// or a probe task that panicked. Drops the cached host environment first.
    pub async fn refresh(&self, config: &AppConfig, id: &str) -> Option<CachedProbe> {
        if let Some(readiness) = self
            .refresh_stubs
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id)
        {
            self.store_readiness(id, readiness);
            return self.get(id);
        }
        crate::host_env::invalidate();
        self.probe_one(config, id).await
    }

    pub async fn refresh_all(&self, config: &AppConfig) {
        crate::host_env::invalidate();
        let ids: Vec<&str> = diagnosable_descriptors().map(|d| d.id).collect();
        futures_util::future::join_all(ids.into_iter().map(|id| self.probe_one(config, id))).await;
    }

    async fn probe_one(&self, config: &AppConfig, id: &str) -> Option<CachedProbe> {
        let descriptor = diagnosable(id)?;
        let command = config.agent.connectors.command(id).map(str::to_string);
        let lookup = self.env_lookup.clone();
        let probed = tokio::task::spawn_blocking(move || {
            let host = crate::host_env::current();
            let home = host.home.clone();
            let path = host.path.clone();
            let env_lookup = |key: &str| -> Option<String> {
                if let Some(value) = lookup(key).filter(|value| !value.is_empty()) {
                    return Some(value);
                }
                host.var_string(key)
            };
            let env = ProbeEnv {
                home: &home,
                path: &path,
                command_override: command.as_deref(),
                env_lookup: &env_lookup,
            };
            let report = probe(descriptor, &env, PROBE_TIMEOUT);
            let readiness = readiness_after_probe(descriptor, &env, &report);
            (report, readiness)
        })
        .await;
        let (report, readiness) = match probed {
            Ok(probed) => probed,
            Err(err) => {
                tracing::warn!(connector = id, error = %err, "connector probe task failed");
                return None;
            }
        };
        let cached = CachedProbe {
            report,
            readiness,
            probed_at: OffsetDateTime::now_utc(),
        };
        self.cache
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id.to_string(), cached.clone());
        Some(cached)
    }
}

/// Cursor's probe is already `agent models`. Mapping that outcome avoids a
/// second models call. Other connectors still run their free sign-in command.
fn readiness_after_probe(
    descriptor: &ConnectorDescriptor,
    env: &ProbeEnv<'_>,
    report: &ProbeReport,
) -> Readiness {
    if descriptor.id == coppice_connectors::CURSOR {
        return cursor_readiness(report);
    }
    assess(descriptor, env, report.binary.as_deref(), SIGN_IN_TIMEOUT)
}

fn cursor_readiness(report: &ProbeReport) -> Readiness {
    if report.binary.is_none() {
        return Readiness::NotOnPath;
    }
    match &report.probe {
        ProbeOutcome::Ok { .. } => Readiness::Ready,
        ProbeOutcome::Failed { message } if unknown_command(message) => Readiness::Found,
        ProbeOutcome::Failed { .. } => Readiness::FoundNotSignedIn,
        ProbeOutcome::TimedOut | ProbeOutcome::NotRun => Readiness::Found,
    }
}

fn unknown_command(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    lower.contains("unknown command") || lower.contains("unrecognized")
}

/// Any set, non-empty value counts, including non-UTF-8 ones.
fn process_env_lookup(key: &str) -> Option<String> {
    std::env::var_os(key)
        .filter(|v| !v.is_empty())
        .map(|v| v.to_string_lossy().into_owned())
}

fn diagnosable_descriptors() -> impl Iterator<Item = &'static ConnectorDescriptor> {
    coppice_connectors::all()
        .iter()
        .filter(|d| d.id != coppice_connectors::MOCK)
}

/// Descriptor for an id shown on the Connectors page (every connector but `mock`).
pub fn diagnosable(id: &str) -> Option<&'static ConnectorDescriptor> {
    diagnosable_descriptors().find(|d| d.id == id)
}

#[derive(Debug, Clone)]
pub struct LastRun {
    pub run_id: Id,
    pub ticket_id: Option<Id>,
    pub status: String,
    pub finished_at: OffsetDateTime,
    pub ticket_get: bool,
    pub result_submit: bool,
}

/// Latest finished run per `agents.connector`, with whether it made at least
/// one `ok` `ticket_get` / `result_submit` gateway call.
pub async fn last_real_runs(pool: &PgPool) -> Result<HashMap<String, LastRun>, sqlx::Error> {
    #[allow(clippy::type_complexity)]
    let rows: Vec<(
        String,
        Id,
        Option<Id>,
        String,
        OffsetDateTime,
        bool,
        bool,
    )> = sqlx::query_as(
        "SELECT DISTINCT ON (a.connector) \
                 a.connector, r.id, r.ticket_id, r.status, \
                 COALESCE(r.ended_at, r.created_at) AS finished_at, \
                 EXISTS (SELECT 1 FROM run_tool_calls c \
                         WHERE c.run_id = r.id AND c.tool = 'ticket_get' AND c.status = 'ok'), \
                 EXISTS (SELECT 1 FROM run_tool_calls c \
                         WHERE c.run_id = r.id AND c.tool = 'result_submit' AND c.status = 'ok') \
             FROM agent_runs r JOIN agents a ON a.id = r.agent_id \
             WHERE r.status NOT IN ('queued', 'running') AND r.connector_check_id IS NULL \
             ORDER BY a.connector, COALESCE(r.ended_at, r.created_at) DESC, r.id",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(connector, run_id, ticket_id, status, finished_at, ticket_get, result_submit)| {
                (
                    connector,
                    LastRun {
                        run_id,
                        ticket_id,
                        status,
                        finished_at,
                        ticket_get,
                        result_submit,
                    },
                )
            },
        )
        .collect())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectorStatusResponse {
    pub id: &'static str,
    pub display_name: &'static str,
    pub enabled: bool,
    pub cli: CliStatus,
    pub auth: AuthStatus,
    pub auth_hint: &'static str,
    pub docs_url: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sign_in_command: Option<&'static str>,
    pub last_run: Option<LastRunResponse>,
    pub last_check: Option<CheckSummary>,
    pub probed_at: Option<String>,
    /// `null` until this connector has been probed.
    pub readiness: Option<Readiness>,
    /// Oldest CLI version Coppice runs, when the connector has a floor.
    pub min_version: Option<&'static str>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CliStatus {
    pub found: bool,
    pub path: Option<String>,
    pub probe: ProbeStatus,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeStatus {
    pub status: &'static str,
    pub detail: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthStatus {
    pub status: &'static str,
    pub env_set: Vec<&'static str>,
    pub paths_found: Vec<&'static str>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LastRunResponse {
    pub run_id: Id,
    pub ticket_id: Option<Id>,
    pub status: String,
    pub finished_at: String,
    pub ticket_get: bool,
    pub result_submit: bool,
}

impl From<&LastRun> for LastRunResponse {
    fn from(run: &LastRun) -> Self {
        Self {
            run_id: run.run_id,
            ticket_id: run.ticket_id,
            status: run.status.clone(),
            finished_at: run.finished_at.format(&Rfc3339).unwrap_or_default(),
            ticket_get: run.ticket_get,
            result_submit: run.result_submit,
        }
    }
}

/// A connector not yet probed (startup probe still running) reports
/// `probedAt: null`, `cli.found: false`, and probe status `not_run`.
/// Ids that are on unless the user turned them off: the free sign-in check
/// passed, or the CLI is installed and has no free check (Kilo Code and the
/// like). A CLI that is missing or reliably signed out stays off.
pub fn automatic_on_connector_ids(probes: &ConnectorProbes) -> Vec<String> {
    coppice_connectors::all()
        .iter()
        .filter(|descriptor| {
            probes.get(descriptor.id).is_some_and(|cached| {
                matches!(cached.readiness, Readiness::Ready | Readiness::Found)
            })
        })
        .map(|descriptor| descriptor.id.to_string())
        .collect()
}

pub fn connector_status(
    descriptor: &'static ConnectorDescriptor,
    enabled: bool,
    cached: Option<&CachedProbe>,
    last_run: Option<&LastRun>,
    last_check: Option<&CheckSummary>,
) -> ConnectorStatusResponse {
    let report = cached.map(|c| &c.report);
    ConnectorStatusResponse {
        id: descriptor.id,
        display_name: descriptor.display_name,
        enabled,
        cli: CliStatus {
            found: report.is_some_and(|r| r.binary.is_some()),
            path: report
                .and_then(|r| r.binary.as_ref())
                .map(|p| p.display().to_string()),
            probe: probe_status(report.map(|r| &r.probe)),
        },
        auth: auth_status(report),
        auth_hint: descriptor.install.auth_hint,
        docs_url: descriptor.install.docs_url,
        sign_in_command: descriptor.install.sign_in_command,
        last_run: last_run.map(LastRunResponse::from),
        last_check: last_check.cloned(),
        probed_at: cached.map(|c| c.probed_at.format(&Rfc3339).unwrap_or_default()),
        readiness: cached.map(|c| c.readiness),
        min_version: descriptor.min_version.map(|floor| floor.version),
    }
}

fn probe_status(outcome: Option<&ProbeOutcome>) -> ProbeStatus {
    let (status, detail) = match outcome {
        None | Some(ProbeOutcome::NotRun) => ("not_run", None),
        Some(ProbeOutcome::Ok { first_line }) => ("ok", Some(first_line.clone())),
        Some(ProbeOutcome::Failed { message }) => ("failed", Some(message.clone())),
        Some(ProbeOutcome::TimedOut) => ("timed_out", None),
    };
    ProbeStatus { status, detail }
}

fn auth_status(report: Option<&ProbeReport>) -> AuthStatus {
    let Some(report) = report else {
        return AuthStatus {
            status: "not_found",
            env_set: vec![],
            paths_found: vec![],
        };
    };
    let detected = !report.auth_env_set.is_empty() || !report.auth_paths_found.is_empty();
    let status = if detected {
        "detected"
    } else if report.probe_proves_auth && matches!(report.probe, ProbeOutcome::Ok { .. }) {
        "verified_by_probe"
    } else {
        "not_found"
    };
    AuthStatus {
        status,
        env_set: report.auth_env_set.clone(),
        paths_found: report.auth_paths_found.clone(),
    }
}

/// Status for every diagnosable connector from the cache (no probing).
pub async fn list_statuses(
    probes: &ConnectorProbes,
    pool: Option<&PgPool>,
    is_enabled: &(dyn Fn(&str) -> bool + Sync),
) -> Result<Vec<ConnectorStatusResponse>, sqlx::Error> {
    let (runs, checks) = run_history(pool).await?;
    Ok(diagnosable_descriptors()
        .map(|d| {
            connector_status(
                d,
                is_enabled(d.id),
                probes.get(d.id).as_ref(),
                runs.get(d.id),
                checks.get(d.id),
            )
        })
        .collect())
}

type RunHistory = (HashMap<String, LastRun>, HashMap<String, CheckSummary>);

/// Last real run and latest connector check per connector.
async fn run_history(pool: Option<&PgPool>) -> Result<RunHistory, sqlx::Error> {
    let Some(pool) = pool else {
        return Ok((HashMap::new(), HashMap::new()));
    };
    let runs = last_real_runs(pool).await?;
    let checks = ConnectorCheckService::new(pool)
        .latest_by_connector()
        .await
        .map_err(|err| match err {
            ConnectorCheckError::Database(err) => err,
            other => sqlx::Error::Protocol(other.to_string()),
        })?;
    Ok((runs, checks))
}

pub enum CheckError {
    NotFound,
    ProbeFailed,
    Db(sqlx::Error),
}

/// Re-probes one connector and returns its fresh status.
pub async fn check_connector(
    probes: &ConnectorProbes,
    config: &AppConfig,
    pool: Option<&PgPool>,
    id: &str,
    is_enabled: &(dyn Fn(&str) -> bool + Sync),
) -> Result<ConnectorStatusResponse, CheckError> {
    let descriptor = diagnosable(id).ok_or(CheckError::NotFound)?;
    let cached = probes
        .refresh(config, id)
        .await
        .ok_or(CheckError::ProbeFailed)?;
    let (runs, checks) = run_history(pool).await.map_err(CheckError::Db)?;
    Ok(connector_status(
        descriptor,
        is_enabled(id),
        Some(&cached),
        runs.get(id),
        checks.get(id),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn report(
        env: &[&'static str],
        paths: &[&'static str],
        probe: ProbeOutcome,
        proves: bool,
    ) -> ProbeReport {
        ProbeReport {
            binary: Some(PathBuf::from("/bin/x")),
            auth_env_set: env.to_vec(),
            auth_paths_found: paths.to_vec(),
            probe,
            probe_proves_auth: proves,
        }
    }

    fn ok() -> ProbeOutcome {
        ProbeOutcome::Ok {
            first_line: "v1".into(),
        }
    }

    #[test]
    fn auth_status_mapping() {
        assert_eq!(auth_status(None).status, "not_found");
        assert_eq!(
            auth_status(Some(&report(&["K"], &[], ok(), true))).status,
            "detected"
        );
        assert_eq!(
            auth_status(Some(&report(&[], &[".x"], ok(), false))).status,
            "detected"
        );
        assert_eq!(
            auth_status(Some(&report(&[], &[], ok(), true))).status,
            "verified_by_probe"
        );
        assert_eq!(
            auth_status(Some(&report(&[], &[], ProbeOutcome::TimedOut, true))).status,
            "not_found"
        );
        assert_eq!(
            auth_status(Some(&report(&[], &[], ok(), false))).status,
            "not_found"
        );
    }

    #[test]
    fn probe_status_mapping() {
        let s = probe_status(Some(&ok()));
        assert_eq!((s.status, s.detail.as_deref()), ("ok", Some("v1")));
        let s = probe_status(Some(&ProbeOutcome::Failed {
            message: "boom".into(),
        }));
        assert_eq!((s.status, s.detail.as_deref()), ("failed", Some("boom")));
        assert_eq!(
            probe_status(Some(&ProbeOutcome::TimedOut)).status,
            "timed_out"
        );
        assert_eq!(probe_status(None).status, "not_run");
        assert!(probe_status(Some(&ProbeOutcome::NotRun)).detail.is_none());
    }

    #[test]
    fn diagnosable_excludes_mock_and_unknown() {
        assert!(diagnosable(coppice_connectors::MOCK).is_none());
        assert!(diagnosable("nope").is_none());
        assert!(diagnosable(coppice_connectors::KILO_CODE).is_some());
    }
}
