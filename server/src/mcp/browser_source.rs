//! Desktop-only agent browser tools: loopback HTTP to Electron's agent partition.

use crate::logs::SecretGuard;
use crate::mcp::catalog::object;
use crate::mcp::protocol::{ToolContent, ToolDefinition, ToolResult};
use crate::mcp::source::{SourceKind, SourcedTool, ToolSource};
use crate::mcp::token::RunToolScope;
use crate::mcp::tools::{ToolCtx, ToolError};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;

const URL_ENV: &str = "COPPICE_AGENT_BROWSER_URL";
const TOKEN_ENV: &str = "COPPICE_AGENT_BROWSER_TOKEN";
const LOCK_WAIT: Duration = Duration::from_secs(5);
/// Pause wait is 5 minutes; keep headroom for navigate after Hand back.
const HTTP_TIMEOUT: Duration = Duration::from_secs(5 * 60 + 60);

const TOOLS: &[&str] = &[
    "browser__navigate",
    "browser__snapshot",
    "browser__screenshot",
    "browser__list_tabs",
];

pub struct BrowserToolSource {
    base_url: String,
    token: String,
    client: reqwest::Client,
    lock: Mutex<()>,
    /// Keeps the bridge token redacted in logs for the process lifetime.
    _secrets: SecretGuard,
}

impl BrowserToolSource {
    /// Present only when both desktop bridge env vars are set (non-empty).
    pub fn from_env() -> Option<Arc<Self>> {
        let base_url = std::env::var(URL_ENV).ok()?.trim().to_string();
        let token = std::env::var(TOKEN_ENV).ok()?.trim().to_string();
        if base_url.is_empty() || token.is_empty() {
            return None;
        }
        let client = reqwest::Client::builder()
            .timeout(HTTP_TIMEOUT)
            .build()
            .ok()?;
        let secrets = SecretGuard::register([(TOKEN_ENV, token.clone())]);
        Some(Arc::new(Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            token,
            client,
            lock: Mutex::new(()),
            _secrets: secrets,
        }))
    }

    async fn with_lock<T, F, Fut>(&self, f: F) -> Result<T, ToolError>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<T, ToolError>>,
    {
        let guard = tokio::time::timeout(LOCK_WAIT, self.lock.lock())
            .await
            .map_err(|_| {
                ToolError::Limit(
                    "browser busy: another browser tool call is still running".into(),
                )
            })?;
        let result = f().await;
        drop(guard);
        result
    }

    async fn holder_payload(&self, ctx: &ToolCtx<'_>) -> Value {
        let agent_name: String = sqlx::query_scalar("SELECT name FROM agents WHERE id = $1")
            .bind(ctx.scope.agent_id)
            .fetch_optional(ctx.pool)
            .await
            .ok()
            .flatten()
            .unwrap_or_else(|| "Agent".into());

        let context_label = if let Some(ticket_id) = ctx.scope.ticket_id {
            let title: Option<String> = sqlx::query_scalar("SELECT title FROM tickets WHERE id = $1")
                .bind(ticket_id)
                .fetch_optional(ctx.pool)
                .await
                .ok()
                .flatten();
            match title {
                Some(t) => format!("ticket \"{t}\""),
                None => "ticket".into(),
            }
        } else {
            "chat".into()
        };

        json!({
            "agentName": agent_name,
            "contextLabel": context_label,
            "mode": "read only",
        })
    }

    fn map_bridge_error(msg: &str) -> ToolError {
        if msg.contains("paused by user") {
            ToolError::Limit(msg.into())
        } else {
            ToolError::InvalidArgs(msg.into())
        }
    }

    async fn post_json(&self, path: &str, body: Value) -> Result<Value, ToolError> {
        let url = format!("{}{path}", self.base_url);
        let resp = self
            .client
            .post(&url)
            .bearer_auth(&self.token)
            .json(&body)
            .send()
            .await
            .map_err(|e| ToolError::Internal(e.into()))?;
        let status = resp.status();
        let value: Value = resp
            .json()
            .await
            .map_err(|e| ToolError::Internal(e.into()))?;
        if !status.is_success() {
            let msg = value
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("bridge request failed");
            return Err(Self::map_bridge_error(msg));
        }
        Ok(value)
    }
}

#[async_trait]
impl ToolSource for BrowserToolSource {
    fn kind(&self) -> SourceKind {
        SourceKind::Core
    }

    async fn list(&self, _scope: &RunToolScope) -> Vec<SourcedTool> {
        TOOLS
            .iter()
            .map(|name| SourcedTool {
                def: ToolDefinition {
                    name: (*name).to_string(),
                    description: description(name).to_string(),
                    input_schema: input_schema(name),
                    read_only: true,
                },
                source: SourceKind::Core,
                plugin_id: None,
                key: (*name).to_string(),
            })
            .collect()
    }

    async fn call(
        &self,
        ctx: &ToolCtx<'_>,
        tool: &SourcedTool,
        args: Value,
    ) -> Result<ToolResult, ToolError> {
        self.with_lock(|| async {
            let holder = self.holder_payload(ctx).await;
            match tool.key.as_str() {
                "browser__navigate" => {
                    let url = args
                        .get("url")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| ToolError::InvalidArgs("url is required".into()))?;
                    let mut body = json!({ "url": url, "holder": holder });
                    if let Some(tab_id) = args.get("tabId").and_then(Value::as_str) {
                        body["tabId"] = json!(tab_id);
                    }
                    let value = self.post_json("/navigate", body).await?;
                    Ok(json_text(value))
                }
                "browser__snapshot" => {
                    let mut body = json!({ "holder": holder });
                    if let Some(tab_id) = args.get("tabId").and_then(Value::as_str) {
                        body["tabId"] = json!(tab_id);
                    }
                    let value = self.post_json("/snapshot", body).await?;
                    let text = value
                        .get("text")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let meta = json!({
                        "tabId": value.get("tabId"),
                        "url": value.get("url"),
                        "title": value.get("title"),
                    });
                    Ok(ToolResult {
                        content: vec![
                            ToolContent::Text(serde_json::to_string_pretty(&meta).unwrap_or_default()),
                            ToolContent::Text(text.to_string()),
                        ],
                        is_error: false,
                    })
                }
                "browser__screenshot" => {
                    let mut body = json!({ "holder": holder });
                    if let Some(tab_id) = args.get("tabId").and_then(Value::as_str) {
                        body["tabId"] = json!(tab_id);
                    }
                    let value = self.post_json("/screenshot", body).await?;
                    let data = value
                        .get("data")
                        .and_then(Value::as_str)
                        .ok_or_else(|| ToolError::Internal(anyhow::anyhow!("missing png data")))?
                        .to_string();
                    let mime = value
                        .get("mimeType")
                        .and_then(Value::as_str)
                        .unwrap_or("image/png")
                        .to_string();
                    let meta = json!({
                        "tabId": value.get("tabId"),
                        "url": value.get("url"),
                        "title": value.get("title"),
                    });
                    Ok(ToolResult {
                        content: vec![
                            ToolContent::Text(serde_json::to_string_pretty(&meta).unwrap_or_default()),
                            ToolContent::Image {
                                data,
                                mime_type: mime,
                            },
                        ],
                        is_error: false,
                    })
                }
                "browser__list_tabs" => {
                    let body = json!({ "holder": holder });
                    let value = self.post_json("/tabs", body).await?;
                    Ok(json_text(value))
                }
                other => Err(ToolError::Internal(anyhow::anyhow!(
                    "unknown browser tool {other}"
                ))),
            }
        })
        .await
    }
}

fn json_text(value: Value) -> ToolResult {
    let text = serde_json::to_string_pretty(&value).unwrap_or_else(|_| value.to_string());
    ToolResult::text(text, false)
}

fn description(name: &str) -> &'static str {
    match name {
        "browser__navigate" => {
            "Load a URL in the desktop agent browser pane (agent partition). Wait for load. Optional tabId."
        }
        "browser__snapshot" => {
            "Return an accessibility/text snapshot of the active (or specified) agent browser tab."
        }
        "browser__screenshot" => {
            "Capture a PNG screenshot of the active (or specified) agent browser tab."
        }
        "browser__list_tabs" => "List open agent browser tabs and the active tab id.",
        _ => "",
    }
}

fn input_schema(name: &str) -> Value {
    match name {
        "browser__navigate" => object(
            json!({
                "url": { "type": "string" },
                "tabId": { "type": "string", "description": "Optional agent tab id." },
            }),
            &["url"],
        ),
        "browser__snapshot" | "browser__screenshot" => object(
            json!({
                "tabId": { "type": "string", "description": "Optional agent tab id." },
            }),
            &[],
        ),
        _ => object(json!({}), &[]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::context_profile::ContextProfile;
    use crate::domain::Id;
    use crate::mcp::token::RunToolScope;
    use std::time::Instant;

    fn scope() -> RunToolScope {
        RunToolScope {
            token_id: Id::new(),
            run_id: Id::new(),
            agent_id: Id::new(),
            ticket_id: None,
            chat_session_id: None,
            board_id: None,
            profile: ContextProfile::Full,
            job_type: "work_on_ticket".into(),
            compaction_ticket_ids: vec![],
            plugin_ids: vec![],
        }
    }

    fn test_source(url: &str, token: &str) -> Arc<BrowserToolSource> {
        Arc::new(BrowserToolSource {
            base_url: url.trim_end_matches('/').to_string(),
            token: token.to_string(),
            client: reqwest::Client::builder()
                .timeout(Duration::from_secs(2))
                .build()
                .unwrap(),
            lock: Mutex::new(()),
            _secrets: SecretGuard::register([(TOKEN_ENV, token.to_string())]),
        })
    }

    #[test]
    fn maps_paused_by_user_to_limit() {
        let err = BrowserToolSource::map_bridge_error("paused by user");
        assert!(matches!(err, ToolError::Limit(_)));
        assert!(err.message().contains("paused by user"));

        let other = BrowserToolSource::map_bridge_error("Enter an http(s) address.");
        assert!(matches!(other, ToolError::InvalidArgs(_)));
    }

    #[test]
    fn http_timeout_covers_pause_wait() {
        assert!(HTTP_TIMEOUT >= Duration::from_secs(5 * 60 + 30));
    }

    #[tokio::test]
    async fn lists_four_read_only_tools_when_constructed() {
        let source = test_source("http://127.0.0.1:9", "tok");
        let tools = source.list(&scope()).await;
        assert_eq!(tools.len(), 4);
        for t in &tools {
            assert!(t.def.name.starts_with("browser__"));
            assert!(t.def.read_only);
            assert_eq!(t.source, SourceKind::Core);
            assert!(t.plugin_id.is_none());
        }
        let names: Vec<_> = tools.iter().map(|t| t.def.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "browser__navigate",
                "browser__snapshot",
                "browser__screenshot",
                "browser__list_tabs"
            ]
        );
    }

    #[tokio::test]
    async fn second_call_waits_then_reports_browser_busy() {
        let source = test_source("http://127.0.0.1:9", "tok");
        let hold_guard = source.lock.lock().await;
        let started = Instant::now();
        let err = source
            .with_lock(|| async { Ok(()) })
            .await
            .expect_err("second call should fail while lock held");
        assert!(
            started.elapsed() >= LOCK_WAIT - Duration::from_millis(500),
            "should wait near the bound, got {:?}",
            started.elapsed()
        );
        assert!(
            err.message().contains("browser busy"),
            "got: {}",
            err.message()
        );
        drop(hold_guard);
    }

    #[tokio::test]
    async fn registry_omits_browser_tools_without_source() {
        use crate::mcp::registry::ToolRegistry;
        use crate::mcp::source::{CoreToolSource, SkillToolSource};
        let registry = ToolRegistry::new(vec![
            Arc::new(CoreToolSource),
            Arc::new(SkillToolSource),
        ]);
        let listed = registry.tools_for(&scope()).await;
        assert!(
            listed
                .iter()
                .all(|t| !t.def.name.starts_with("browser__")),
            "browser tools must be absent, not stubs"
        );
    }

    #[tokio::test]
    async fn registry_lists_browser_tools_with_read_only_hint() {
        use crate::mcp::registry::ToolRegistry;
        use crate::mcp::source::{CoreToolSource, SkillToolSource};
        let browser = test_source("http://127.0.0.1:9", "tok");
        let registry = ToolRegistry::new(vec![
            Arc::new(CoreToolSource),
            Arc::new(SkillToolSource),
            browser,
        ]);
        let listed = registry.tools_for(&scope()).await;
        let browser_tools: Vec<_> = listed
            .iter()
            .filter(|t| t.def.name.starts_with("browser__"))
            .collect();
        assert_eq!(browser_tools.len(), 4);
        for t in &browser_tools {
            assert!(t.def.read_only, "{} must be read_only", t.def.name);
        }
    }
}
