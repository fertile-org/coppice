use crate::domain::Id;
use dashmap::DashMap;
use crate::domain::agent::Agent;
use crate::providers::ConnectorRegistry;

pub use crate::domain::agent_health::{health_status_to_str, AgentHealthStatus};

#[derive(Debug, Clone)]
pub struct AgentHealthRecord {
    pub status: AgentHealthStatus,
    pub detail: Option<String>,
    pub checked_at: Option<time::OffsetDateTime>,
}

pub struct AgentHealthRegistry {
    inner: DashMap<Id, AgentHealthRecord>,
}

impl Default for AgentHealthRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl AgentHealthRegistry {
    pub fn new() -> Self {
        Self {
            inner: DashMap::new(),
        }
    }

    pub fn ensure_agent(&self, agent_id: Id) {
        self.inner.entry(agent_id).or_insert(AgentHealthRecord {
            status: AgentHealthStatus::Unknown,
            detail: None,
            checked_at: None,
        });
    }

    pub fn set(&self, agent_id: Id, status: AgentHealthStatus, detail: Option<String>) {
        self.inner.insert(
            agent_id,
            AgentHealthRecord {
                status,
                detail,
                checked_at: Some(time::OffsetDateTime::now_utc()),
            },
        );
    }

    pub fn get(&self, agent_id: Id) -> AgentHealthRecord {
        self.inner
            .get(&agent_id)
            .map(|e| e.clone())
            .unwrap_or(AgentHealthRecord {
                status: AgentHealthStatus::Unknown,
                detail: None,
                checked_at: None,
            })
    }
}

pub async fn evaluate_agent_health(
    agent: &Agent,
    registry: &ConnectorRegistry,
    explicitly_off: bool,
    readiness: Option<coppice_connectors::sign_in::Readiness>,
) -> (AgentHealthStatus, Option<String>) {
    let Some(models) = registry.models(&agent.connector) else {
        return (
            AgentHealthStatus::MissingConfig,
            Some(missing_connector_detail(
                &agent.connector,
                explicitly_off,
                readiness,
            )),
        );
    };
    if let Some(ref mp) = agent.model_provider {
        if models.checks_model_provider()
            && !models.model_providers(false).await.iter().any(|p| p == mp)
        {
            return (
                AgentHealthStatus::MissingConfig,
                Some(format!(
                    "Model provider '{}' is not configured on this server",
                    mp
                )),
            );
        }
    }
    (AgentHealthStatus::Healthy, None)
}

/// Known connectors missing from the registry: config Off, signed out, not
/// installed, or still checking. Unknown ids keep "not configured".
pub fn missing_connector_detail(
    id: &str,
    explicitly_off: bool,
    readiness: Option<coppice_connectors::sign_in::Readiness>,
) -> String {
    crate::connectors_runtime::missing_connector_reason(id, explicitly_off, readiness).message
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_status_serializes_snake_case() {
        assert_eq!(
            health_status_to_str(AgentHealthStatus::MissingConfig),
            "missing_config"
        );
    }

    fn agent(connector: &str, model_provider: Option<&str>) -> Agent {
        let now = time::OffsetDateTime::now_utc();
        Agent {
            id: Id::new(),
            name: "Bot".into(),
            role: "Developer".into(),
            responsibilities: vec![],
            system_prompt: "x".into(),
            connector: connector.into(),
            model_provider: model_provider.map(Into::into),
            model: None,
            thinking_level: None,
            browser_actions_enabled: false,
            browser_site_allowlist: vec![],
            enabled: true,
            preset_source: None,
            archived_at: None,
            created_at: now,
            updated_at: now,
        }
    }

    fn registry(config: &crate::config::AppConfig) -> ConnectorRegistry {
        ConnectorRegistry::from_config(
            config,
            crate::sessions::opencode_run_server::OpenCodeRunServers::new(
                "opencode".into(),
                "127.0.0.1".into(),
            ),
        )
    }

    #[tokio::test]
    async fn health_disabled_connector_says_turned_off() {
        let mut config = crate::config::AppConfig::load_defaults().expect("config");
        let reg = registry(&config);
        let (status, detail) =
            evaluate_agent_health(&agent("cursor", None), &reg, true, None).await;
        assert_eq!(status, AgentHealthStatus::MissingConfig);
        assert_eq!(
            detail.as_deref(),
            Some(
                "Cursor is turned off. Turn it on in System → Connectors, or switch this agent to another connector."
            )
        );
        let (_status, detail) =
            evaluate_agent_health(&agent("not-a-connector", None), &reg, false, None).await;
        assert_eq!(
            detail.as_deref(),
            Some("Connector 'not-a-connector' is not configured on this server")
        );

        config.agent.connectors.cursor.enabled = Some(true);
        let reg = registry(&config);
        let (status, detail) =
            evaluate_agent_health(&agent("cursor", Some("x")), &reg, false, None).await;
        assert_eq!(status, AgentHealthStatus::MissingConfig);
        assert_eq!(
            detail.as_deref(),
            Some("Model provider 'x' is not configured on this server")
        );
        let (status, detail) =
            evaluate_agent_health(&agent("cursor", Some("cursor")), &reg, false, None).await;
        assert_eq!(status, AgentHealthStatus::Healthy);
        assert_eq!(detail, None);
        let (status, detail) =
            evaluate_agent_health(&agent("cursor", None), &reg, false, None).await;
        assert_eq!(status, AgentHealthStatus::Healthy);
        assert_eq!(detail, None);
    }

    #[tokio::test]
    async fn health_signed_out_connector_says_signed_out() {
        let config = crate::config::AppConfig::load_defaults().expect("config");
        let reg = registry(&config);
        let (status, detail) = evaluate_agent_health(
            &agent("cursor", None),
            &reg,
            false,
            Some(coppice_connectors::sign_in::Readiness::FoundNotSignedIn),
        )
        .await;
        assert_eq!(status, AgentHealthStatus::MissingConfig);
        assert_eq!(
            detail.as_deref(),
            Some("Cursor is signed out. Its sign-in may have expired.")
        );
    }

    #[cfg(feature = "mock-provider")]
    #[tokio::test]
    async fn health_mock_ignores_model_provider() {
        let config = crate::config::AppConfig::load_defaults().expect("config");
        let reg = registry(&config);
        let (status, detail) =
            evaluate_agent_health(&agent("mock", Some("x")), &reg, false, None).await;
        assert_eq!(status, AgentHealthStatus::Healthy);
        assert_eq!(detail, None);
    }

    #[test]
    fn registry_starts_unknown() {
        let reg = AgentHealthRegistry::new();
        let id = Id::new();
        reg.ensure_agent(id);
        assert_eq!(reg.get(id).status, AgentHealthStatus::Unknown);
    }
}
