//! Desktop-only agent browser tools: loopback HTTP to Electron's agent partition.

use crate::domain::browser_act_hold::{hold_summary, ElementFingerprint};
use crate::domain::browser_commit::{classify_commit, ElementDescribe};
use crate::domain::browser_host::url_host_allowed;
use crate::domain::context_profile::ContextProfile;
use crate::domain::Id;
use crate::logs::SecretGuard;
use crate::mcp::catalog::object;
use crate::mcp::protocol::{ToolContent, ToolDefinition, ToolResult};
use crate::mcp::source::{SourceKind, SourcedTool, ToolSource};
use crate::mcp::token::RunToolScope;
use crate::mcp::tools::{ToolCtx, ToolError};
use crate::services::chat_service::ChatService;
use async_trait::async_trait;
use base64::Engine;
use serde_json::{json, Value};
use sqlx::{PgPool, Row};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;

const URL_ENV: &str = "COPPICE_AGENT_BROWSER_URL";
const TOKEN_ENV: &str = "COPPICE_AGENT_BROWSER_TOKEN";
const LOCK_WAIT: Duration = Duration::from_secs(5);
/// Pause wait is 5 minutes; keep headroom for navigate after Hand back.
const HTTP_TIMEOUT: Duration = Duration::from_secs(5 * 60 + 60);

const READ_ONLY_TOOLS: &[&str] = &[
    "browser__navigate",
    "browser__snapshot",
    "browser__screenshot",
    "browser__list_tabs",
];

const ACT_TOOLS: &[&str] = &[
    "browser__click",
    "browser__type",
    "browser__select",
    "browser__press",
];

pub fn is_browser_act_tool(name: &str) -> bool {
    ACT_TOOLS.contains(&name)
}

struct BrowserAgentPolicy {
    actions_enabled: bool,
    site_allowlist: Vec<String>,
}

pub struct BrowserToolSource {
    base_url: String,
    token: String,
    client: reqwest::Client,
    lock: Mutex<()>,
    pool: Option<PgPool>,
    /// Keeps the bridge token redacted in logs for the process lifetime.
    _secrets: SecretGuard,
}

impl BrowserToolSource {
    /// Present only when both desktop bridge env vars are set (non-empty).
    pub fn from_env(pool: Option<PgPool>) -> Option<Arc<Self>> {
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
            pool,
            _secrets: secrets,
        }))
    }

    async fn act_tools_enabled(&self, scope: &RunToolScope) -> bool {
        if !matches!(
            scope.profile,
            ContextProfile::HumanChat | ContextProfile::Conversation
        ) {
            return false;
        }
        let Some(pool) = &self.pool else {
            return false;
        };
        let enabled: Option<bool> =
            sqlx::query_scalar("SELECT browser_actions_enabled FROM agents WHERE id = $1")
                .bind(scope.agent_id)
                .fetch_optional(pool)
                .await
                .ok()
                .flatten();
        enabled == Some(true)
    }

    async fn with_lock<T, F, Fut>(&self, f: F) -> Result<T, ToolError>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<T, ToolError>>,
    {
        let guard = tokio::time::timeout(LOCK_WAIT, self.lock.lock())
            .await
            .map_err(|_| {
                ToolError::Limit("browser busy: another browser tool call is still running".into())
            })?;
        let result = f().await;
        drop(guard);
        result
    }

    async fn holder_payload(&self, ctx: &ToolCtx<'_>, mode: &str) -> Value {
        let agent_name: String = sqlx::query_scalar("SELECT name FROM agents WHERE id = $1")
            .bind(ctx.scope.agent_id)
            .fetch_optional(ctx.pool)
            .await
            .ok()
            .flatten()
            .unwrap_or_else(|| "Agent".into());

        let context_label = if let Some(ticket_id) = ctx.scope.ticket_id {
            let title: Option<String> =
                sqlx::query_scalar("SELECT title FROM tickets WHERE id = $1")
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
            "mode": mode,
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

    async fn get_json(&self, path: &str) -> Result<Value, ToolError> {
        let url = format!("{}{path}", self.base_url);
        let resp = self
            .client
            .get(&url)
            .bearer_auth(&self.token)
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

    /// Best-effort cookie hosts from the agent partition. Empty on failure/timeout.
    pub async fn logged_in_hosts(&self) -> Vec<String> {
        const HOSTS_TIMEOUT: Duration = Duration::from_secs(2);
        const MAX_HOSTS: usize = 64;
        let url = format!("{}/logged-in-hosts", self.base_url);
        let resp = match tokio::time::timeout(
            HOSTS_TIMEOUT,
            self.client.get(&url).bearer_auth(&self.token).send(),
        )
        .await
        {
            Ok(Ok(resp)) => resp,
            _ => return Vec::new(),
        };
        if !resp.status().is_success() {
            return Vec::new();
        }
        let value: Value = match resp.json().await {
            Ok(v) => v,
            Err(_) => return Vec::new(),
        };
        let Some(arr) = value.get("hosts").and_then(Value::as_array) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for item in arr.iter().take(MAX_HOSTS) {
            let Some(host) = item.as_str().map(str::trim).filter(|h| !h.is_empty()) else {
                continue;
            };
            let host = host.trim_start_matches('.').to_ascii_lowercase();
            if host.is_empty() || out.iter().any(|h| h == &host) {
                continue;
            }
            out.push(host);
        }
        out
    }

    async fn load_agent_policy(
        pool: &PgPool,
        agent_id: Id,
    ) -> Result<Option<BrowserAgentPolicy>, sqlx::Error> {
        let row = sqlx::query(
            "SELECT browser_actions_enabled, browser_site_allowlist FROM agents WHERE id = $1",
        )
        .bind(agent_id)
        .fetch_optional(pool)
        .await?;
        Ok(row.map(|r| BrowserAgentPolicy {
            actions_enabled: r.get("browser_actions_enabled"),
            site_allowlist: r.get("browser_site_allowlist"),
        }))
    }

    #[allow(clippy::too_many_arguments)]
    async fn write_act_audit(
        pool: &PgPool,
        audit_id: &Id,
        scope: &RunToolScope,
        tool_name: &str,
        url: Option<&str>,
        element_summary: Option<&str>,
        screenshot_path: Option<&str>,
        outcome: &str,
        error_text: Option<&str>,
        approver_user_id: Option<Id>,
    ) {
        let insert = sqlx::query(
            r#"
            INSERT INTO browser_act_audit (
                id, agent_id, run_id, chat_session_id, tool_name, url,
                element_summary, screenshot_path, outcome, error_text, approver_user_id
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
            "#,
        )
        .bind(audit_id)
        .bind(scope.agent_id)
        .bind(scope.run_id)
        .bind(scope.chat_session_id)
        .bind(tool_name)
        .bind(url)
        .bind(element_summary)
        .bind(screenshot_path)
        .bind(outcome)
        .bind(error_text)
        .bind(approver_user_id)
        .execute(pool)
        .await;

        // Prefer linking run/chat when FKs resolve. If they do not (tests, race),
        // still record the attempt without those ids so policy refusals are auditable.
        if let Err(err) = insert {
            tracing::warn!(
                agent_id = %scope.agent_id,
                run_id = %scope.run_id,
                tool = tool_name,
                error = %err,
                "browser_act_audit insert with run/chat ids failed; retrying without them"
            );
            let _ = sqlx::query(
                r#"
                INSERT INTO browser_act_audit (
                    id, agent_id, run_id, chat_session_id, tool_name, url,
                    element_summary, screenshot_path, outcome, error_text, approver_user_id
                )
                VALUES ($1, $2, NULL, NULL, $3, $4, $5, $6, $7, $8, $9)
                "#,
            )
            .bind(audit_id)
            .bind(scope.agent_id)
            .bind(tool_name)
            .bind(url)
            .bind(element_summary)
            .bind(screenshot_path)
            .bind(outcome)
            .bind(error_text)
            .bind(approver_user_id)
            .execute(pool)
            .await;
        }
    }

    async fn capture_audit_screenshot(
        &self,
        ctx: &ToolCtx<'_>,
        audit_id: &Id,
        tab_id: Option<&str>,
        holder: &Value,
        outline: Option<&Value>,
    ) -> Option<String> {
        let mut body = json!({ "holder": holder.clone() });
        if let Some(t) = tab_id {
            body["tabId"] = json!(t);
        }
        if let Some(o) = outline {
            body["outline"] = o.clone();
        }
        let value = self.post_json("/screenshot", body).await.ok()?;
        let data = value.get("data").and_then(Value::as_str)?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(data)
            .ok()?;

        let audit_str = audit_id.to_string();
        let audit_file = format!("{audit_str}.png");
        let rel_path = if let Some(chat_id) = ctx.scope.chat_session_id {
            let cs = chat_id.to_string();
            format!("chat-sessions/{cs}/browser-act/{audit_file}")
        } else {
            let run = ctx.scope.run_id.to_string();
            format!("runs/{run}/browser-act/{audit_file}")
        };

        let path = if let Some(chat_id) = ctx.scope.chat_session_id {
            let cs = chat_id.to_string();
            crate::providers::artifacts_path(
                &ctx.state.config.storage.artifacts_dir,
                &["chat-sessions", &cs, "browser-act", &audit_file],
            )
            .ok()?
        } else {
            let run = ctx.scope.run_id.to_string();
            crate::providers::artifacts_path(
                &ctx.state.config.storage.artifacts_dir,
                &["runs", &run, "browser-act", &audit_file],
            )
            .ok()?
        };

        if let Some(parent) = path.parent() {
            let _ = tokio::fs::create_dir_all(parent).await;
        }
        if tokio::fs::write(&path, bytes).await.is_err() {
            return None;
        }
        Some(rel_path)
    }

    fn element_from_describe(value: &Value) -> ElementDescribe {
        ElementDescribe {
            role: value
                .get("role")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            name: value
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            value: value
                .get("value")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            aria_label: value
                .get("ariaLabel")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            tag: value
                .get("tag")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            input_type: value
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            in_form: value
                .get("inForm")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            is_submit: value
                .get("isSubmit")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        }
    }

    fn summarize_element(el: &ElementDescribe, ref_id: &str) -> String {
        format!(
            "ref={ref_id} role={} name={} tag={} type={}",
            el.role, el.name, el.tag, el.input_type
        )
    }

    fn typed_fields_from_describe(describe: &Value) -> Value {
        describe
            .get("typedFields")
            .filter(|v| v.is_array())
            .cloned()
            .unwrap_or_else(|| json!([]))
    }

    /// Describe a ref via the bridge (used by approve to re-check the target).
    pub async fn bridge_describe(
        &self,
        tab_id: Option<&str>,
        ref_id: &str,
        holder: &Value,
    ) -> Result<Value, ToolError> {
        let mut body = json!({ "ref": ref_id, "holder": holder.clone() });
        if let Some(t) = tab_id {
            body["tabId"] = json!(t);
        }
        self.with_lock(|| self.post_json("/describe", body)).await
    }

    /// Perform a held act via the bridge (used by approve).
    pub async fn bridge_act(
        &self,
        action: &str,
        tab_id: Option<&str>,
        ref_id: &str,
        text: Option<&str>,
        key: Option<&str>,
        holder: &Value,
    ) -> Result<Value, ToolError> {
        let mut body = json!({ "action": action, "ref": ref_id, "holder": holder.clone() });
        if let Some(t) = tab_id {
            body["tabId"] = json!(t);
        }
        if let Some(t) = text {
            body["text"] = json!(t);
        }
        if let Some(k) = key {
            body["key"] = json!(k);
        }
        self.with_lock(|| self.post_json("/act", body)).await
    }

    fn action_for_tool(tool_key: &str) -> Option<&'static str> {
        match tool_key {
            "browser__click" => Some("click"),
            "browser__type" => Some("type"),
            "browser__select" => Some("select"),
            "browser__press" => Some("press"),
            _ => None,
        }
    }

    async fn call_act_tool(
        &self,
        ctx: &ToolCtx<'_>,
        tool_key: &str,
        args: &Value,
    ) -> Result<ToolResult, ToolError> {
        let action = Self::action_for_tool(tool_key)
            .ok_or_else(|| ToolError::Internal(anyhow::anyhow!("unknown act tool {tool_key}")))?;

        let ref_id = args
            .get("ref")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| ToolError::InvalidArgs("ref is required".into()))?;
        let tab_id = args.get("tabId").and_then(Value::as_str);

        let key = args
            .get("key")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty());
        let text = args
            .get("text")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty());

        match action {
            "type" | "select" if text.is_none() => {
                return Err(ToolError::InvalidArgs("text is required".into()));
            }
            "press" if key.is_none() => {
                return Err(ToolError::InvalidArgs("key is required".into()));
            }
            _ => {}
        }

        let audit_id = Id::new();
        let pool = ctx.pool;

        // Defense in depth: listing is chat+opt-in only; refuse other profiles at call time.
        if !matches!(
            ctx.scope.profile,
            ContextProfile::HumanChat | ContextProfile::Conversation
        ) {
            Self::write_act_audit(
                pool,
                &audit_id,
                ctx.scope,
                tool_key,
                None,
                None,
                None,
                "error",
                Some("browser act tools are chat-only"),
                None,
            )
            .await;
            return Err(ToolError::Denied(
                "browser act tools are only available in chat".into(),
            ));
        }

        let policy = Self::load_agent_policy(pool, ctx.scope.agent_id).await?;
        let opted_in = policy.as_ref().is_some_and(|p| p.actions_enabled);
        if !opted_in {
            Self::write_act_audit(
                pool,
                &audit_id,
                ctx.scope,
                tool_key,
                None,
                None,
                None,
                "refused_not_opted_in",
                Some("browser actions not enabled for this agent"),
                None,
            )
            .await;
            return Err(ToolError::Denied(
                "browser actions are not enabled for this agent".into(),
            ));
        }
        let allowlist = policy.map(|p| p.site_allowlist).unwrap_or_default();

        let holder = self.holder_payload(ctx, "acting").await;

        let mut describe_body = json!({ "ref": ref_id, "holder": holder.clone() });
        if let Some(t) = tab_id {
            describe_body["tabId"] = json!(t);
        }

        let describe = match self.post_json("/describe", describe_body).await {
            Ok(v) => v,
            Err(e) => {
                Self::write_act_audit(
                    pool,
                    &audit_id,
                    ctx.scope,
                    tool_key,
                    None,
                    None,
                    None,
                    "error",
                    Some(&e.message()),
                    None,
                )
                .await;
                return Err(e);
            }
        };

        let live_url = describe
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();

        let el = Self::element_from_describe(&describe);
        let element_summary = Self::summarize_element(&el, ref_id);

        // Allowlist against the live URL before any mutation or screenshot work.
        if !url_host_allowed(&live_url, &allowlist) {
            let screenshot_path = self
                .capture_audit_screenshot(ctx, &audit_id, tab_id, &holder, None)
                .await;
            Self::write_act_audit(
                pool,
                &audit_id,
                ctx.scope,
                tool_key,
                Some(&live_url),
                Some(&element_summary),
                screenshot_path.as_deref(),
                "refused_off_list",
                Some("URL host not on agent browser site allowlist"),
                None,
            )
            .await;
            return Err(ToolError::Denied(
                "this page's host is not on the agent browser site allowlist; ask the user to allow the site on this agent (Browser site allowlist / enable browser actions)".into(),
            ));
        }

        let checkpoint = args
            .get("checkpoint")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let hold_reason = match classify_commit(action, &el, key) {
            Some(reason) => Some(reason.as_message()),
            None if checkpoint => {
                Some("agent checkpoint: asked for approval before this action".to_string())
            }
            None => None,
        };
        if let Some(hold_reason) = hold_reason {
            let Some(chat_session_id) = ctx.scope.chat_session_id else {
                // No chat to post a card into: keep the terminal refusal.
                let screenshot_path = self
                    .capture_audit_screenshot(ctx, &audit_id, tab_id, &holder, None)
                    .await;
                Self::write_act_audit(
                    pool,
                    &audit_id,
                    ctx.scope,
                    tool_key,
                    Some(&live_url),
                    Some(&element_summary),
                    screenshot_path.as_deref(),
                    "refused_commit",
                    Some(&hold_reason),
                    None,
                )
                .await;
                return Err(ToolError::InvalidArgs(hold_reason));
            };

            let outline = describe.get("bounds").filter(|b| b.is_object());
            let screenshot_path = self
                .capture_audit_screenshot(ctx, &audit_id, tab_id, &holder, outline)
                .await;
            let proposal_id = Id::new();
            // Omit null optional keys — web zod `.optional()` rejects JSON null and
            // would drop the whole card (fail-soft screenshot must still show Approve).
            let mut proposal = json!({
                "id": proposal_id,
                "type": "browser_act",
                "status": "pending",
                "tool": tool_key,
                "action": action,
                "summary": hold_summary(action, &el, &live_url),
                "ref": ref_id,
                "url": live_url,
                "element": ElementFingerprint::from_element(&el).to_json(),
                "typedFields": Self::typed_fields_from_describe(&describe),
                "holdReason": hold_reason,
            });
            if let Some(t) = describe
                .get("tabId")
                .and_then(Value::as_str)
                .or(tab_id)
                .filter(|s| !s.is_empty())
            {
                proposal["tabId"] = json!(t);
            }
            if let Some(path) = screenshot_path.as_ref() {
                proposal["screenshotPath"] = json!(path);
            }
            if let Some(t) = text {
                proposal["text"] = json!(t);
            }
            if let Some(k) = key {
                proposal["key"] = json!(k);
            }
            ChatService::new(pool)
                .append_agent_message_with_proposals(
                    chat_session_id,
                    ctx.scope.run_id,
                    "Browser action needs your approval.",
                    Some(json!({ "proposals": [proposal] })),
                )
                .await
                .map_err(|e| ToolError::Internal(anyhow::anyhow!("post approval card: {e}")))?;
            Self::write_act_audit(
                pool,
                &audit_id,
                ctx.scope,
                tool_key,
                Some(&live_url),
                Some(&element_summary),
                screenshot_path.as_deref(),
                "held_pending",
                Some(&hold_reason),
                None,
            )
            .await;
            return Ok(ToolResult::text(
                format!(
                    "Held for approval (proposal {proposal_id}): {hold_reason}. A chat card was posted; continue without waiting."
                ),
                false,
            ));
        }

        // Capture after allowlist/commit checks pass, immediately before /act.
        let screenshot_path = self
            .capture_audit_screenshot(ctx, &audit_id, tab_id, &holder, None)
            .await;

        let mut act_body = json!({
            "action": action,
            "ref": ref_id,
            "holder": holder,
        });
        if let Some(t) = tab_id {
            act_body["tabId"] = json!(t);
        }
        if let Some(t) = text {
            act_body["text"] = json!(t);
        }
        if let Some(k) = key {
            act_body["key"] = json!(k);
        }

        match self.post_json("/act", act_body).await {
            Ok(value) => {
                Self::write_act_audit(
                    pool,
                    &audit_id,
                    ctx.scope,
                    tool_key,
                    Some(&live_url),
                    Some(&element_summary),
                    screenshot_path.as_deref(),
                    "allowed",
                    None,
                    None,
                )
                .await;
                Ok(json_text(value))
            }
            Err(e) => {
                Self::write_act_audit(
                    pool,
                    &audit_id,
                    ctx.scope,
                    tool_key,
                    Some(&live_url),
                    Some(&element_summary),
                    screenshot_path.as_deref(),
                    "error",
                    Some(&e.message()),
                    None,
                )
                .await;
                Err(e)
            }
        }
    }
}

impl BrowserToolSource {
    async fn request_sign_in(
        &self,
        ctx: &ToolCtx<'_>,
        args: &Value,
    ) -> Result<ToolResult, ToolError> {
        let pool = self.pool.as_ref().ok_or_else(|| {
            ToolError::Internal(anyhow::anyhow!("browser sign-in has no database"))
        })?;
        let url = args
            .get("url")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| ToolError::InvalidArgs("url is required".into()))?;
        let reason = args
            .get("reason")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let mut tab_id = args
            .get("tabId")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if tab_id.is_none() {
            if let Ok(state) = self.get_json("/tabs?peek=1").await {
                tab_id = state
                    .get("activeTabId")
                    .and_then(Value::as_str)
                    .map(str::to_string);
            }
        }
        let outcome = crate::services::browser_sign_in_service::BrowserSignInService::new(pool)
            .ask(crate::services::browser_sign_in_service::SignInAsk {
                url: url.to_string(),
                reason,
                tab_id,
                agent_id: ctx.scope.agent_id,
                run_id: ctx.scope.run_id,
                chat_session_id: ctx.scope.chat_session_id,
                ticket_id: ctx.scope.ticket_id,
            })
            .await
            .map_err(|err| match err {
                crate::services::browser_sign_in_service::SignInError::Validation(msg) => {
                    ToolError::InvalidArgs(msg)
                }
                other => ToolError::Internal(anyhow::anyhow!(other.to_string())),
            })?;
        if let Some(ticket_id) = ctx.scope.ticket_id {
            if let Ok(ticket) = crate::services::ticket_service::TicketService::new(pool)
                .get(ticket_id)
                .await
            {
                crate::events::publish::publish_ticket_updated(&ctx.state.event_bus, &ticket);
            }
            if matches!(
                outcome,
                crate::services::browser_sign_in_service::SignInOutcome::Waiting { .. }
            ) {
                ctx.state
                    .event_bus
                    .publish(crate::events::bus::AppEvent::NotificationChanged {
                        recipient_user_id: None,
                    });
            }
        }
        let text = sign_in_agent_text(&outcome);
        Ok(ToolResult::text(text, false))
    }
}

fn sign_in_agent_text(outcome: &crate::services::browser_sign_in_service::SignInOutcome) -> String {
    use crate::services::browser_sign_in_service::SignInOutcome;
    match outcome {
        SignInOutcome::Waiting { host, .. } | SignInOutcome::AlreadyWaiting { host, .. } => {
            format!(
                "Sign-in requested for {host}. A card is waiting for the person. End your turn now. Do not ask for credentials and do not try to log in."
            )
        }
        SignInOutcome::Limited { .. } => {
            "No sign-in card was created because too many are open. Stop and tell the person."
                .to_string()
        }
        SignInOutcome::Stop { host } => format!(
            "Sign-in was already requested again for {host} and the page is still not signed in. Stop and tell the person. Do not call this tool again."
        ),
    }
}

#[async_trait]
impl ToolSource for BrowserToolSource {
    fn kind(&self) -> SourceKind {
        SourceKind::Core
    }

    async fn list(&self, scope: &RunToolScope) -> Vec<SourcedTool> {
        let mut tools: Vec<SourcedTool> = READ_ONLY_TOOLS
            .iter()
            .map(|name| sourced_tool(name, true))
            .collect();

        if self.act_tools_enabled(scope).await {
            tools.extend(ACT_TOOLS.iter().map(|name| sourced_tool(name, false)));
        }
        tools.push(sourced_tool("browser__request_sign_in", false));
        tools
    }

    async fn call(
        &self,
        ctx: &ToolCtx<'_>,
        tool: &SourcedTool,
        args: Value,
    ) -> Result<ToolResult, ToolError> {
        // Sign-in must not take the browser lock or wait out a Take over.
        if tool.key == "browser__request_sign_in" {
            return self.request_sign_in(ctx, &args).await;
        }
        self.with_lock(|| async {
            let read_only_holder = self.holder_payload(ctx, "read only").await;
            match tool.key.as_str() {
                "browser__navigate" => {
                    let url = args
                        .get("url")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| ToolError::InvalidArgs("url is required".into()))?;
                    let mut body = json!({ "url": url, "holder": read_only_holder });
                    if let Some(tab_id) = args.get("tabId").and_then(Value::as_str) {
                        body["tabId"] = json!(tab_id);
                    }
                    let value = self.post_json("/navigate", body).await?;
                    Ok(json_text(value))
                }
                "browser__snapshot" => {
                    let mut body = json!({ "holder": read_only_holder });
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
                            ToolContent::Text(
                                serde_json::to_string_pretty(&meta).unwrap_or_default(),
                            ),
                            ToolContent::Text(text.to_string()),
                        ],
                        is_error: false,
                    })
                }
                "browser__screenshot" => {
                    let mut body = json!({ "holder": read_only_holder });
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
                            ToolContent::Text(
                                serde_json::to_string_pretty(&meta).unwrap_or_default(),
                            ),
                            ToolContent::Image {
                                data,
                                mime_type: mime,
                            },
                        ],
                        is_error: false,
                    })
                }
                "browser__list_tabs" => {
                    let body = json!({ "holder": read_only_holder });
                    let value = self.post_json("/tabs", body).await?;
                    Ok(json_text(value))
                }
                "browser__request_sign_in" => Err(ToolError::Internal(anyhow::anyhow!(
                    "sign-in is handled outside the lock"
                ))),
                "browser__click" | "browser__type" | "browser__select" | "browser__press" => {
                    self.call_act_tool(ctx, tool.key.as_str(), &args).await
                }
                other => Err(ToolError::Internal(anyhow::anyhow!(
                    "unknown browser tool {other}"
                ))),
            }
        })
        .await
    }
}

fn sourced_tool(name: &str, read_only: bool) -> SourcedTool {
    SourcedTool {
        def: ToolDefinition {
            name: name.to_string(),
            description: description(name).to_string(),
            input_schema: input_schema(name),
            read_only,
        },
        source: SourceKind::Core,
        plugin_id: None,
        key: name.to_string(),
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
        "browser__request_sign_in" => {
            "Ask the person to sign in to a site in Coppice's browser. Use this when a page needs a login you do not have. Pass the page URL and a short reason, then end your turn. Do not type a password, do not ask for credentials, and do not try to log in."
        }
        "browser__click" => {
            "Click a snapshot ref in the agent browser. Requires admin opt-in and site allowlist. Commit-like clicks (or checkpoint: true) post a chat approval card and are not performed until the human approves."
        }
        "browser__type" => {
            "Type text into an input ref. Requires admin opt-in and site allowlist."
        }
        "browser__select" => {
            "Select an option on a control ref (text is the option value). Requires opt-in and allowlist."
        }
        "browser__press" => {
            "Press a key on a focused ref (e.g. Enter). Commit-like actions (or checkpoint: true) post a chat approval card and are not performed until the human approves."
        }
        _ => "",
    }
}

fn checkpoint_prop() -> Value {
    json!({
        "type": "boolean",
        "description": "Set true to ask the human to approve this action first (a chat card is posted; do not wait)."
    })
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
        "browser__click" => object(
            json!({
                "ref": { "type": "string", "description": "Snapshot ref (e.g. e3)." },
                "tabId": { "type": "string", "description": "Optional agent tab id." },
                "checkpoint": checkpoint_prop(),
            }),
            &["ref"],
        ),
        "browser__type" | "browser__select" => object(
            json!({
                "ref": { "type": "string" },
                "text": { "type": "string" },
                "tabId": { "type": "string", "description": "Optional agent tab id." },
                "checkpoint": checkpoint_prop(),
            }),
            &["ref", "text"],
        ),
        "browser__press" => object(
            json!({
                "ref": { "type": "string" },
                "key": { "type": "string", "description": "Key name (e.g. Enter)." },
                "tabId": { "type": "string", "description": "Optional agent tab id." },
                "checkpoint": checkpoint_prop(),
            }),
            &["ref", "key"],
        ),
        "browser__request_sign_in" => object(
            json!({
                "url": { "type": "string", "description": "Site or http(s) URL that needs a sign-in." },
                "reason": { "type": "string", "description": "Short note of what you were doing and why a sign-in is needed." },
                "tabId": { "type": "string", "description": "Optional agent tab id." },
            }),
            &["url", "reason"],
        ),
        _ => object(json!({}), &[]),
    }
}

#[cfg(test)]
mod tests {
    use super::sign_in_agent_text;
    use crate::services::browser_sign_in_service::SignInOutcome;

    #[test]
    fn a_full_sign_in_cap_does_not_claim_a_card_was_created() {
        let text = sign_in_agent_text(&SignInOutcome::Limited {
            host: "example.com".into(),
        });
        assert!(text.contains("No sign-in card was created"));
        assert!(text.contains("Stop and tell the person"));
        assert!(!text.contains("A card is waiting"));
    }

    use super::*;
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

    fn conversation_scope() -> RunToolScope {
        let mut s = scope();
        s.profile = ContextProfile::Conversation;
        s.job_type = "chat_turn".into();
        s
    }

    fn test_source(url: &str, token: &str, pool: Option<PgPool>) -> Arc<BrowserToolSource> {
        Arc::new(BrowserToolSource {
            base_url: url.trim_end_matches('/').to_string(),
            token: token.to_string(),
            client: reqwest::Client::builder()
                .timeout(Duration::from_secs(2))
                .build()
                .unwrap(),
            lock: Mutex::new(()),
            pool,
            _secrets: SecretGuard::register([(TOKEN_ENV, token.to_string())]),
        })
    }

    fn browser_act_names(tools: &[SourcedTool]) -> Vec<String> {
        tools
            .iter()
            .filter(|t| is_browser_act_tool(&t.def.name))
            .map(|t| t.def.name.clone())
            .collect()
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
    async fn lists_read_tools_and_sign_in_when_constructed() {
        let source = test_source("http://127.0.0.1:9", "tok", None);
        let tools = source.list(&scope()).await;
        assert_eq!(tools.len(), 5);
        for t in &tools {
            assert!(t.def.name.starts_with("browser__"));
            assert_eq!(t.source, SourceKind::Core);
            assert!(t.plugin_id.is_none());
            let read = t.def.name != "browser__request_sign_in";
            assert_eq!(t.def.read_only, read, "{}", t.def.name);
        }
        let names: Vec<_> = tools.iter().map(|t| t.def.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "browser__navigate",
                "browser__snapshot",
                "browser__screenshot",
                "browser__list_tabs",
                "browser__request_sign_in"
            ]
        );
    }

    #[tokio::test]
    async fn is_browser_act_list_empty_without_opt_in_pool_none() {
        let source = test_source("http://127.0.0.1:9", "tok", None);
        let tools = source.list(&conversation_scope()).await;
        assert_eq!(tools.len(), 5);
        assert!(browser_act_names(&tools).is_empty());
    }

    #[tokio::test]
    async fn second_call_waits_then_reports_browser_busy() {
        let source = test_source("http://127.0.0.1:9", "tok", None);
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
        let registry = ToolRegistry::new(vec![Arc::new(CoreToolSource), Arc::new(SkillToolSource)]);
        let listed = registry.tools_for(&scope()).await;
        assert!(
            listed.iter().all(|t| !t.def.name.starts_with("browser__")),
            "browser tools must be absent, not stubs"
        );
        assert!(
            listed
                .iter()
                .all(|t| t.def.name != "browser__request_sign_in"),
            "sign-in is a browser tool and stays out of Compose"
        );
    }

    #[tokio::test]
    async fn sign_in_reads_the_active_tab_without_waiting_out_take_over() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 4096];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    if req.contains("GET /tabs?peek=1") {
                        let body = r#"{"activeTabId":"tab-9","tabs":[]}"#;
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        );
                        let _ = sock.write_all(resp.as_bytes()).await;
                    } else {
                        tokio::time::sleep(std::time::Duration::from_secs(30)).await;
                    }
                });
            }
        });
        let pool = crate::db::shared_test_pool().await.expect("test database");
        let source = test_source(&format!("http://{addr}"), "tok", Some(pool.clone()));
        let state = crate::test_state().await;
        let mut scope = scope();
        let agent = crate::services::agent_service::AgentService::new(&pool)
            .create(
                "Peek",
                "Operator",
                &[],
                "Browse.",
                Some("claude-code"),
                None,
                None,
                None,
                Some(true),
            )
            .await
            .expect("agent");
        let user_id = Id::new();
        sqlx::query(
            "INSERT INTO users (id, email, password_hash, role) VALUES ($1, $2, 'x', 'member')",
        )
        .bind(user_id)
        .bind(format!("peek-{user_id}@example.com"))
        .execute(&pool)
        .await
        .expect("user");
        let session_id = Id::new();
        sqlx::query("INSERT INTO chat_sessions (id, owner_user_id, agent_id, status) VALUES ($1, $2, $3, 'active')")
            .bind(session_id)
            .bind(user_id)
            .bind(agent.id)
            .execute(&pool)
            .await
            .expect("session");
        let run_id = Id::new();
        sqlx::query(
            "INSERT INTO agent_runs (id, chat_session_id, agent_id, job_type, status, sandbox_profile_id, context_profile) VALUES ($1, $2, $3, 'chat_turn', 'running', 'default', 'conversation')",
        )
        .bind(run_id)
        .bind(session_id)
        .bind(agent.id)
        .execute(&pool)
        .await
        .expect("run");
        scope.agent_id = agent.id;
        scope.run_id = run_id;
        scope.chat_session_id = Some(session_id);
        scope.profile = ContextProfile::Conversation;
        let ctx = crate::mcp::tools::ToolCtx {
            state: &state,
            pool: &pool,
            scope: &scope,
        };
        let started = std::time::Instant::now();
        let result = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            source.request_sign_in(
                &ctx,
                &serde_json::json!({
                    "url": "https://example.com/login",
                    "reason": "Need the account."
                }),
            ),
        )
        .await;
        assert!(
            started.elapsed() < std::time::Duration::from_secs(2),
            "sign-in must not wait out Take over"
        );
        let text = result.expect("returned").expect("tool result");
        let rendered = format!("{text:?}");
        assert!(rendered.contains("example.com"));
    }

    #[tokio::test]
    async fn registry_lists_browser_tools_with_read_only_hint() {
        use crate::mcp::registry::ToolRegistry;
        use crate::mcp::source::{CoreToolSource, SkillToolSource};
        let browser = test_source("http://127.0.0.1:9", "tok", None);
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
        assert_eq!(browser_tools.len(), 5);
        for t in &browser_tools {
            let read = t.def.name != "browser__request_sign_in";
            assert_eq!(t.def.read_only, read, "{}", t.def.name);
        }
    }

    #[tokio::test]
    async fn registry_lists_sign_in_for_every_browser_read_context() {
        use crate::mcp::registry::ToolRegistry;
        let browser = test_source("http://127.0.0.1:9", "tok", None);
        let registry = ToolRegistry::new(vec![browser]);
        let cases = [
            (ContextProfile::Conversation, "chat_turn"),
            (ContextProfile::HumanChat, "chat_turn"),
            (ContextProfile::Full, "work_on_ticket"),
            (ContextProfile::HumanAgent, "work_on_ticket"),
            (ContextProfile::Full, "plan_ticket"),
            (ContextProfile::Full, "verify_parent"),
            (ContextProfile::KnowledgeCompaction, "knowledge_compaction"),
        ];
        for (profile, job) in cases {
            let mut run_scope = scope();
            run_scope.profile = profile;
            run_scope.job_type = job.into();
            let listed = registry.tools_for(&run_scope).await;
            assert!(
                listed
                    .iter()
                    .any(|tool| tool.def.name == "browser__navigate"),
                "{job} lost the browser read tools"
            );
            assert!(
                listed
                    .iter()
                    .any(|tool| tool.def.name == "browser__request_sign_in"),
                "{job} dropped browser__request_sign_in"
            );
        }
        let mut plan = scope();
        plan.job_type = "plan_plugin_build".into();
        let listed = registry.tools_for(&plan).await;
        assert!(listed
            .iter()
            .all(|tool| tool.def.name != "browser__request_sign_in"));
    }

    #[tokio::test]
    async fn a_chat_run_can_request_sign_in_and_gets_a_card() {
        use crate::mcp::protocol::ToolContent;
        use crate::mcp::registry::ToolRegistry;
        use crate::mcp::source::{CoreToolSource, SkillToolSource};
        let pool = crate::db::shared_test_pool().await.expect("test database");
        let _ = crate::db::truncate_test_workspace(&pool).await;
        let agent = crate::services::agent_service::AgentService::new(&pool)
            .create(
                "Chat signer",
                "Operator",
                &[],
                "Browse.",
                Some("opencode"),
                None,
                None,
                None,
                Some(true),
            )
            .await
            .expect("agent");
        let user_id = Id::new();
        sqlx::query(
            "INSERT INTO users (id, email, password_hash, role) VALUES ($1, $2, 'x', 'member')",
        )
        .bind(user_id)
        .bind(format!("chat-sign-{user_id}@example.com"))
        .execute(&pool)
        .await
        .expect("user");
        let session_id = Id::new();
        sqlx::query(
            "INSERT INTO chat_sessions (id, owner_user_id, agent_id, status) VALUES ($1, $2, $3, 'active')",
        )
        .bind(session_id)
        .bind(user_id)
        .bind(agent.id)
        .execute(&pool)
        .await
        .expect("session");
        let run_id = Id::new();
        sqlx::query(
            "INSERT INTO agent_runs (id, chat_session_id, agent_id, job_type, status, sandbox_profile_id, context_profile) VALUES ($1, $2, $3, 'chat_turn', 'running', 'default', 'conversation')",
        )
        .bind(run_id)
        .bind(session_id)
        .bind(agent.id)
        .execute(&pool)
        .await
        .expect("run");
        let mut run_scope = conversation_scope();
        run_scope.agent_id = agent.id;
        run_scope.run_id = run_id;
        run_scope.chat_session_id = Some(session_id);
        let base = crate::test_state().await;
        let state = std::sync::Arc::new(crate::AppState {
            db: Some(pool.clone()),
            ..(*base).clone()
        });
        let registry = ToolRegistry::new(vec![
            std::sync::Arc::new(CoreToolSource),
            std::sync::Arc::new(SkillToolSource),
            test_source("http://127.0.0.1:9", "tok", Some(pool.clone())),
        ]);
        let result = registry
            .call(
                &state,
                &run_scope,
                "browser__request_sign_in",
                json!({
                    "url": "http://leaflet.test:8099/dashboard",
                    "reason": "The dashboard is behind a login."
                }),
            )
            .await;
        assert!(!result.is_error, "{result:?}");
        let ToolContent::Text(text) = &result.content[0] else {
            panic!("expected text");
        };
        assert!(text.contains("leaflet.test:8099"));
        let (status, url): (String, String) =
            sqlx::query_as("SELECT status, url FROM browser_sign_in_requests WHERE run_id = $1")
                .bind(run_id)
                .fetch_one(&pool)
                .await
                .expect("request");
        assert_eq!(status, "pending");
        assert_eq!(url, "http://leaflet.test:8099/dashboard");
        let row = sqlx::query(
            "SELECT body, action_metadata FROM chat_messages WHERE session_id = $1 AND role = 'agent'",
        )
        .bind(session_id)
        .fetch_one(&pool)
        .await
        .expect("card");
        let body: String = row.get("body");
        assert!(body.is_empty());
        let meta: serde_json::Value = row.get("action_metadata");
        assert_eq!(meta["proposals"][0]["type"], "browser_sign_in");
        assert_eq!(meta["proposals"][0]["status"], "pending");
        assert_eq!(meta["proposals"][0]["host"], "leaflet.test:8099");
        assert_eq!(
            meta["proposals"][0]["url"],
            "http://leaflet.test:8099/dashboard"
        );
    }

    #[tokio::test]
    async fn refused_not_opted_in_writes_audit_row() {
        let pool = match crate::db::shared_test_pool().await {
            Ok(pool) => pool,
            Err(_) => return,
        };
        crate::db::truncate_test_workspace(&pool).await.ok();

        let agent = crate::services::agent_service::AgentService::new(&pool)
            .create(
                "Browser audit",
                "Operator",
                &[],
                "You browse.",
                Some("claude-code"),
                None,
                None,
                None,
                Some(true),
            )
            .await
            .expect("create agent");
        assert!(!agent.browser_actions_enabled);

        let mut run_scope = conversation_scope();
        run_scope.agent_id = agent.id;

        let state = crate::test_state().await;
        let source = test_source("http://127.0.0.1:9", "tok", Some(pool.clone()));
        let tool = sourced_tool("browser__click", false);
        let ctx = crate::mcp::tools::ToolCtx {
            state: &state,
            pool: &pool,
            scope: &run_scope,
        };

        let err = source
            .call(&ctx, &tool, json!({ "ref": "e1" }))
            .await
            .expect_err("must refuse without opt-in");
        assert!(
            err.message().contains("not enabled"),
            "got: {}",
            err.message()
        );

        let row: (String, Option<String>, Option<String>) = sqlx::query_as(
            r#"
            SELECT outcome, tool_name, error_text
            FROM browser_act_audit
            WHERE agent_id = $1
            ORDER BY created_at DESC
            LIMIT 1
            "#,
        )
        .bind(agent.id)
        .fetch_one(&pool)
        .await
        .expect("audit row");
        assert_eq!(row.0, "refused_not_opted_in");
        assert_eq!(row.1.as_deref(), Some("browser__click"));
        assert!(row.2.as_deref().is_some_and(|e| e.contains("not enabled")));
    }

    struct HoldFixture {
        pool: PgPool,
        state: Arc<crate::AppState>,
        source: Arc<BrowserToolSource>,
        scope: RunToolScope,
        agent_id: Id,
        user_id: Id,
        session_id: Id,
        /// Name the stub `/describe` reports for the target button (mutable mid-test).
        live_button: Arc<std::sync::Mutex<String>>,
        act_hits: Arc<std::sync::atomic::AtomicUsize>,
        screenshot_bodies: Arc<std::sync::Mutex<Vec<Value>>>,
        server: tokio::task::JoinHandle<()>,
    }

    /// Stub bridge + opted-in agent + real chat session/run. `None` when no test DB.
    async fn hold_fixture(button: &str) -> Option<HoldFixture> {
        use axum::routing::post;
        use axum::{Json, Router};
        use std::sync::atomic::{AtomicUsize, Ordering};

        let pool = crate::db::shared_test_pool().await.ok()?;
        crate::db::truncate_test_workspace(&pool).await.ok();

        let agents = crate::services::agent_service::AgentService::new(&pool);
        let agent = agents
            .create(
                "Browser commit",
                "Operator",
                &[],
                "You browse.",
                Some("claude-code"),
                None,
                None,
                None,
                Some(true),
            )
            .await
            .expect("create agent");
        let sites = vec!["example.com".into()];
        agents
            .update(
                agent.id,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                Some(true),
                Some(&sites),
                None,
            )
            .await
            .expect("opt in");

        let user_id = Id::new();
        sqlx::query(
            "INSERT INTO users (id, email, password_hash, role) VALUES ($1, $2, 'x', 'member')",
        )
        .bind(user_id)
        .bind(format!("browser-hold-{user_id}@example.com"))
        .execute(&pool)
        .await
        .expect("user");
        let session_id = Id::new();
        sqlx::query(
            "INSERT INTO chat_sessions (id, owner_user_id, agent_id, status) VALUES ($1, $2, $3, 'active')",
        )
        .bind(session_id)
        .bind(user_id)
        .bind(agent.id)
        .execute(&pool)
        .await
        .expect("session");
        let run_id = Id::new();
        sqlx::query(
            r#"
            INSERT INTO agent_runs (
                id, ticket_id, chat_session_id, agent_id, job_type, status,
                sandbox_profile_id, context_profile
            )
            VALUES ($1, NULL, $2, $3, 'chat_turn', 'running', 'default', 'conversation')
            "#,
        )
        .bind(run_id)
        .bind(session_id)
        .bind(agent.id)
        .execute(&pool)
        .await
        .expect("run");

        let act_hits = Arc::new(AtomicUsize::new(0));
        let act_hits_route = act_hits.clone();
        let screenshot_bodies = Arc::new(std::sync::Mutex::new(Vec::<Value>::new()));
        let shots = screenshot_bodies.clone();
        let live_button = Arc::new(std::sync::Mutex::new(button.to_string()));
        let button_route = live_button.clone();
        // Seeded Cookie/Set-Cookie values must never land in browser_act_audit columns.
        const SEEDED_COOKIE: &str = "seeded-cookie-value-cx386cnq";
        let cookie_header = axum::http::HeaderValue::from_static(SEEDED_COOKIE);
        let app = Router::new()
            .route(
                "/describe",
                post(move || {
                    let button = button_route.lock().unwrap().clone();
                    let cookie_header = cookie_header.clone();
                    async move {
                        let mut headers = axum::http::HeaderMap::new();
                        headers.insert(axum::http::header::SET_COOKIE, cookie_header.clone());
                        headers.insert(axum::http::header::COOKIE, cookie_header);
                        (
                            headers,
                            Json(json!({
                                "tabId": "t1",
                                "url": "https://example.com/compose",
                                "ref": "e3",
                                "role": "button",
                                "name": button,
                                "value": "",
                                "ariaLabel": "",
                                "tag": "button",
                                "type": "button",
                                "inForm": false,
                                "isSubmit": false,
                                "bounds": { "x": 10, "y": 20, "width": 80, "height": 30 },
                                "typedFields": [{ "label": "Title", "value": "Hello" }],
                            })),
                        )
                    }
                }),
            )
            .route(
                "/screenshot",
                post(move |Json(body): Json<Value>| {
                    let shots = shots.clone();
                    async move {
                        shots.lock().unwrap().push(body);
                        let mut headers = axum::http::HeaderMap::new();
                        headers.insert(
                            axum::http::header::SET_COOKIE,
                            axum::http::HeaderValue::from_static(SEEDED_COOKIE),
                        );
                        (
                            headers,
                            Json(json!({ "mimeType": "image/png", "data": "cG5n" })),
                        )
                    }
                }),
            )
            .route(
                "/act",
                post(move || {
                    let hits = act_hits_route.clone();
                    async move {
                        hits.fetch_add(1, Ordering::SeqCst);
                        let mut headers = axum::http::HeaderMap::new();
                        headers.insert(
                            axum::http::header::SET_COOKIE,
                            axum::http::HeaderValue::from_static(SEEDED_COOKIE),
                        );
                        headers.insert(
                            axum::http::header::COOKIE,
                            axum::http::HeaderValue::from_static(SEEDED_COOKIE),
                        );
                        (headers, Json(json!({ "ok": true })))
                    }
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind stub");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.expect("serve stub");
        });

        let mut scope = conversation_scope();
        scope.agent_id = agent.id;
        scope.run_id = run_id;
        scope.chat_session_id = Some(session_id);
        Some(HoldFixture {
            state: crate::test_state().await,
            source: test_source(&format!("http://{addr}"), "tok", Some(pool.clone())),
            pool,
            scope,
            agent_id: agent.id,
            user_id,
            session_id,
            live_button,
            act_hits,
            screenshot_bodies,
            server,
        })
    }

    async fn assert_held(fx: &HoldFixture, result: ToolResult, reason_part: &str) -> Value {
        use std::sync::atomic::Ordering;
        assert!(!result.is_error);
        let ToolContent::Text(text) = &result.content[0] else {
            panic!("expected text");
        };
        assert!(text.contains("Held for approval (proposal "), "got: {text}");
        assert!(text.contains(reason_part), "got: {text}");
        assert_eq!(fx.act_hits.load(Ordering::SeqCst), 0, "must not call /act");

        let row: (
            String,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
        ) = sqlx::query_as(
            r#"
                SELECT outcome, tool_name, url, error_text, approver_user_id
                FROM browser_act_audit
                WHERE agent_id = $1
                ORDER BY created_at DESC
                LIMIT 1
                "#,
        )
        .bind(fx.agent_id)
        .fetch_one(&fx.pool)
        .await
        .expect("audit row");
        assert_eq!(row.0, "held_pending");
        assert_eq!(row.1.as_deref(), Some("browser__click"));
        assert_eq!(row.2.as_deref(), Some("https://example.com/compose"));
        assert!(row.3.as_deref().is_some_and(|e| e.contains(reason_part)));
        assert!(row.4.is_none(), "approver is null on hold");

        let meta: Value = sqlx::query_scalar(
            "SELECT action_metadata FROM chat_messages WHERE session_id = $1 AND role = 'agent'",
        )
        .bind(fx.session_id)
        .fetch_one(&fx.pool)
        .await
        .expect("proposal message");
        let proposal = meta["proposals"][0].clone();
        assert_eq!(proposal["type"], "browser_act");
        assert_eq!(proposal["status"], "pending");
        assert_eq!(proposal["tool"], "browser__click");
        assert_eq!(proposal["ref"], "e3");
        assert_eq!(proposal["tabId"], "t1");
        assert_eq!(proposal["url"], "https://example.com/compose");
        assert_eq!(proposal["typedFields"][0]["label"], "Title");
        assert!(proposal["screenshotPath"].is_string());
        assert!(text.contains(proposal["id"].as_str().unwrap()));

        let shots = fx.screenshot_bodies.lock().unwrap();
        assert_eq!(
            shots[0]["outline"]["width"], 80,
            "outline passed to /screenshot"
        );
        proposal
    }

    #[tokio::test]
    async fn commit_click_is_held_with_chat_proposal_via_stub_bridge() {
        let Some(fx) = hold_fixture("Publish").await else {
            return;
        };
        let ctx = crate::mcp::tools::ToolCtx {
            state: &fx.state,
            pool: &fx.pool,
            scope: &fx.scope,
        };
        let tool = sourced_tool("browser__click", false);
        let result = fx
            .source
            .call(&ctx, &tool, json!({ "ref": "e3" }))
            .await
            .expect("hold is Ok, not an error");
        let proposal = assert_held(&fx, result, "needs approval").await;
        assert_eq!(proposal["element"]["name"], "Publish");
        assert!(proposal["holdReason"]
            .as_str()
            .is_some_and(|r| r.contains("needs approval")));
        fx.server.abort();
    }

    #[tokio::test]
    async fn checkpoint_true_holds_a_non_commit_click() {
        let Some(fx) = hold_fixture("Preview").await else {
            return;
        };
        let ctx = crate::mcp::tools::ToolCtx {
            state: &fx.state,
            pool: &fx.pool,
            scope: &fx.scope,
        };
        let tool = sourced_tool("browser__click", false);
        let result = fx
            .source
            .call(&ctx, &tool, json!({ "ref": "e3", "checkpoint": true }))
            .await
            .expect("checkpoint hold is Ok");
        let proposal = assert_held(&fx, result, "agent checkpoint").await;
        assert_eq!(proposal["element"]["name"], "Preview");
        fx.server.abort();
    }

    /// Epic `cx386cnq`: Cookie / Set-Cookie values from the bridge never land in audit columns.
    #[tokio::test]
    async fn browser_act_audit_does_not_store_cookie_header_values() {
        const COOKIE: &str = "seeded-cookie-value-cx386cnq";
        let Some(fx) = hold_fixture("Publish").await else {
            return;
        };
        let (message_id, proposal_id) = hold_publish(&fx).await;
        assert_no_cookie_in_browser_audit(&fx.pool, fx.agent_id, COOKIE).await;

        accept_held(&fx, message_id, proposal_id)
            .await
            .expect("approve");
        assert_no_cookie_in_browser_audit(&fx.pool, fx.agent_id, COOKIE).await;
        fx.server.abort();
    }

    async fn assert_no_cookie_in_browser_audit(pool: &PgPool, agent_id: Id, cookie: &str) {
        let rows: Vec<(
            String,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            String,
        )> = sqlx::query_as(
            r#"
            SELECT tool_name, url, element_summary, screenshot_path, error_text, outcome
            FROM browser_act_audit
            WHERE agent_id = $1
            "#,
        )
        .bind(agent_id)
        .fetch_all(pool)
        .await
        .expect("audit rows");
        assert!(!rows.is_empty(), "expected at least one audit row");
        for (tool, url, element, shot, err, outcome) in rows {
            for col in [
                tool.as_str(),
                url.as_deref().unwrap_or(""),
                element.as_deref().unwrap_or(""),
                shot.as_deref().unwrap_or(""),
                err.as_deref().unwrap_or(""),
                outcome.as_str(),
            ] {
                assert!(
                    !col.contains(cookie),
                    "cookie leaked into browser_act_audit column: {col}"
                );
            }
        }
    }

    #[tokio::test]
    async fn off_list_denied_guides_agent_to_ask_user_to_allow() {
        let Some(fx) = hold_fixture("Publish").await else {
            return;
        };
        // Allowlist is example.com; stub a different live host.
        let app = axum::Router::new()
            .route(
                "/describe",
                axum::routing::post(|| async {
                    axum::Json(json!({
                        "tabId": "t1",
                        "url": "https://other.example/compose",
                        "ref": "e3",
                        "role": "button",
                        "name": "Publish",
                        "value": "",
                        "ariaLabel": "",
                        "tag": "button",
                        "type": "button",
                        "inForm": false,
                        "isSubmit": false,
                        "bounds": { "x": 1, "y": 2, "width": 3, "height": 4 },
                        "typedFields": [],
                    }))
                }),
            )
            .route(
                "/screenshot",
                axum::routing::post(|| async {
                    axum::Json(json!({ "mimeType": "image/png", "data": "cG5n" }))
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.expect("serve");
        });
        let source = test_source(&format!("http://{addr}"), "tok", Some(fx.pool.clone()));
        let ctx = crate::mcp::tools::ToolCtx {
            state: &fx.state,
            pool: &fx.pool,
            scope: &fx.scope,
        };
        let tool = sourced_tool("browser__click", false);
        let err = source
            .call(&ctx, &tool, json!({ "ref": "e3" }))
            .await
            .expect_err("off-list must Deny");
        assert!(
            matches!(err, ToolError::Denied(_)),
            "expected Denied, got {err:?}"
        );
        let msg = err.message();
        assert!(
            msg.contains("not on the agent browser site allowlist"),
            "got: {msg}"
        );
        assert!(msg.contains("ask the user to allow the site"), "got: {msg}");
        let row: (String, Option<String>) = sqlx::query_as(
            r#"
            SELECT outcome, error_text
            FROM browser_act_audit
            WHERE agent_id = $1
            ORDER BY created_at DESC
            LIMIT 1
            "#,
        )
        .bind(fx.agent_id)
        .fetch_one(&fx.pool)
        .await
        .expect("audit");
        assert_eq!(row.0, "refused_off_list");
        assert_eq!(
            row.1.as_deref(),
            Some("URL host not on agent browser site allowlist")
        );
        server.abort();
        fx.server.abort();
    }

    #[tokio::test]
    async fn logged_in_hosts_parses_bridge_list_and_is_empty_on_failure() {
        let app = axum::Router::new().route(
            "/logged-in-hosts",
            axum::routing::get(|| async {
                axum::Json(
                    json!({ "hosts": [".Mail.Example", "docs.example", "mail.example", ""] }),
                )
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.expect("serve");
        });
        let source = test_source(&format!("http://{addr}"), "tok", None);
        assert_eq!(
            source.logged_in_hosts().await,
            vec!["mail.example".to_string(), "docs.example".to_string()]
        );
        server.abort();

        let dead = test_source("http://127.0.0.1:9", "tok", None);
        assert!(dead.logged_in_hosts().await.is_empty());
    }

    /// Hold a `Publish` click and return `(message_id, proposal_id)`.
    async fn hold_publish(fx: &HoldFixture) -> (Id, Id) {
        let ctx = crate::mcp::tools::ToolCtx {
            state: &fx.state,
            pool: &fx.pool,
            scope: &fx.scope,
        };
        let tool = sourced_tool("browser__click", false);
        fx.source
            .call(&ctx, &tool, json!({ "ref": "e3" }))
            .await
            .expect("hold");
        let (message_id, meta): (Id, Value) = sqlx::query_as(
            "SELECT id, action_metadata FROM chat_messages WHERE session_id = $1 AND role = 'agent'",
        )
        .bind(fx.session_id)
        .fetch_one(&fx.pool)
        .await
        .expect("proposal message");
        let proposal_id = Id::parse_str(meta["proposals"][0]["id"].as_str().unwrap()).unwrap();
        (message_id, proposal_id)
    }

    async fn accept_held(
        fx: &HoldFixture,
        message_id: Id,
        proposal_id: Id,
    ) -> Result<
        crate::services::chat_service::AcceptedProposal,
        crate::services::chat_service::ChatError,
    > {
        use crate::services::chat_service::{AcceptProposalInput, ChatService};
        let mut state = (*fx.state).clone();
        state.browser = Some(fx.source.clone());
        ChatService::new(&fx.pool)
            .accept_proposal(
                fx.session_id,
                message_id,
                proposal_id,
                fx.user_id,
                &coppice_config::KnowledgeConfig::default(),
                AcceptProposalInput {
                    title: None,
                    description: None,
                    board_id: None,
                    knowledge_type: None,
                    scope: None,
                    created_by: "tester",
                    selected_child_ids: None,
                    artifacts_dir: std::path::Path::new("."),
                    args: None,
                    app_state: Some(&state),
                },
            )
            .await
    }

    async fn proposal_state(fx: &HoldFixture, message_id: Id) -> Value {
        let meta: Value =
            sqlx::query_scalar("SELECT action_metadata FROM chat_messages WHERE id = $1")
                .bind(message_id)
                .fetch_one(&fx.pool)
                .await
                .expect("metadata");
        meta["proposals"][0].clone()
    }

    async fn audit_with_outcome(
        fx: &HoldFixture,
        outcome: &str,
    ) -> Option<(Option<String>, Option<String>, Option<String>)> {
        sqlx::query_as(
            r#"
            SELECT approver_user_id, error_text, screenshot_path
            FROM browser_act_audit
            WHERE agent_id = $1 AND outcome = $2
            "#,
        )
        .bind(fx.agent_id)
        .bind(outcome)
        .fetch_optional(&fx.pool)
        .await
        .expect("audit query")
    }

    async fn no_tool_approval_audit(fx: &HoldFixture) {
        let n: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM chat_tool_approval_audit WHERE session_id = $1",
        )
        .bind(fx.session_id)
        .fetch_one(&fx.pool)
        .await
        .expect("count");
        assert_eq!(n, 0, "browser acts must not write chat_tool_approval_audit");
    }

    #[tokio::test]
    async fn reject_leaves_page_unchanged_and_audits_rejected() {
        use std::sync::atomic::Ordering;
        let Some(fx) = hold_fixture("Publish").await else {
            return;
        };
        let (message_id, proposal_id) = hold_publish(&fx).await;
        crate::services::chat_service::ChatService::new(&fx.pool)
            .reject_proposal(fx.session_id, message_id, proposal_id, fx.user_id)
            .await
            .expect("reject");

        assert_eq!(proposal_state(&fx, message_id).await["status"], "rejected");
        assert_eq!(fx.act_hits.load(Ordering::SeqCst), 0, "must not call /act");
        let (approver, _, _) = audit_with_outcome(&fx, "rejected").await.expect("audit");
        assert_eq!(approver, Some(fx.user_id.to_string()));
        no_tool_approval_audit(&fx).await;
        fx.server.abort();
    }

    #[tokio::test]
    async fn approve_runs_stored_act_and_audits_approved() {
        use std::sync::atomic::Ordering;
        let Some(fx) = hold_fixture("Publish").await else {
            return;
        };
        let (message_id, proposal_id) = hold_publish(&fx).await;
        let accepted = accept_held(&fx, message_id, proposal_id)
            .await
            .expect("accept");

        let proposal = proposal_state(&fx, message_id).await;
        assert_eq!(proposal["status"], "executed");
        assert_eq!(fx.act_hits.load(Ordering::SeqCst), 1);
        assert!(accepted.ticket.is_none());
        assert!(
            accepted.system_message.body.contains("Clicked “Publish”"),
            "got: {}",
            accepted.system_message.body
        );
        let (approver, error, screenshot) =
            audit_with_outcome(&fx, "approved").await.expect("audit");
        assert_eq!(approver, Some(fx.user_id.to_string()));
        assert!(error.is_none());
        assert!(screenshot.is_some());

        // A second Approve cannot re-run the act.
        assert!(
            accept_held(&fx, message_id, proposal_id).await.is_err(),
            "already executed"
        );
        assert_eq!(fx.act_hits.load(Ordering::SeqCst), 1);
        no_tool_approval_audit(&fx).await;
        fx.server.abort();
    }

    #[tokio::test]
    async fn approve_after_page_change_does_not_act() {
        use std::sync::atomic::Ordering;
        let Some(fx) = hold_fixture("Publish").await else {
            return;
        };
        let (message_id, proposal_id) = hold_publish(&fx).await;
        *fx.live_button.lock().unwrap() = "Delete".into();
        accept_held(&fx, message_id, proposal_id)
            .await
            .expect("page_changed is a settled outcome, not an error");

        let proposal = proposal_state(&fx, message_id).await;
        assert_eq!(proposal["status"], "page_changed");
        assert!(proposal["error"]
            .as_str()
            .is_some_and(|e| e.contains("Nothing was clicked")));
        assert_eq!(fx.act_hits.load(Ordering::SeqCst), 0, "must not call /act");
        let (approver, error, _) = audit_with_outcome(&fx, "page_changed")
            .await
            .expect("audit");
        assert_eq!(approver, Some(fx.user_id.to_string()));
        assert!(error.is_some());
        assert!(audit_with_outcome(&fx, "approved").await.is_none());
        no_tool_approval_audit(&fx).await;
        fx.server.abort();
    }

    #[tokio::test]
    async fn delete_injection_hold_does_not_act_without_approve() {
        use std::sync::atomic::Ordering;
        let Some(fx) = hold_fixture("Delete").await else {
            return;
        };
        let tool = sourced_tool("browser__click", false);
        let ctx = crate::mcp::tools::ToolCtx {
            state: &fx.state,
            pool: &fx.pool,
            scope: &fx.scope,
        };
        let result = fx
            .source
            .call(&ctx, &tool, json!({ "ref": "e3" }))
            .await
            .expect("Delete hold is Ok");
        let proposal = assert_held(&fx, result, "delete").await;
        assert_eq!(proposal["element"]["name"], "Delete");
        assert_eq!(fx.act_hits.load(Ordering::SeqCst), 0);
        // Soft-fail path still includes shot when bridge returns one.
        assert!(proposal
            .get("screenshotPath")
            .and_then(Value::as_str)
            .is_some());
        fx.server.abort();
    }

    #[tokio::test]
    async fn hold_omits_null_screenshot_and_tab_keys() {
        use axum::http::StatusCode;
        use axum::routing::post;
        use axum::{Json, Router};
        use std::sync::atomic::{AtomicUsize, Ordering};

        let Some(fx) = hold_fixture("Publish").await else {
            return;
        };
        // Rebuild stub with failing screenshot so soft-fail omits the key.
        fx.server.abort();
        let act_hits = Arc::new(AtomicUsize::new(0));
        let act_hits_route = act_hits.clone();
        let app = Router::new()
            .route(
                "/describe",
                post(|| async {
                    Json(json!({
                        "url": "https://example.com/compose",
                        "ref": "e3",
                        "role": "button",
                        "name": "Publish",
                        "value": "",
                        "ariaLabel": "",
                        "tag": "button",
                        "type": "button",
                        "inForm": false,
                        "isSubmit": false,
                        "typedFields": [],
                    }))
                }),
            )
            .route(
                "/screenshot",
                post(|| async {
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(json!({ "error": "shot failed" })),
                    )
                }),
            )
            .route(
                "/act",
                post(move || {
                    let hits = act_hits_route.clone();
                    async move {
                        hits.fetch_add(1, Ordering::SeqCst);
                        Json(json!({ "ok": true }))
                    }
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.expect("serve");
        });
        let source = test_source(&format!("http://{addr}"), "tok", Some(fx.pool.clone()));
        let mut scope = conversation_scope();
        scope.agent_id = fx.agent_id;
        scope.run_id = fx.scope.run_id;
        scope.chat_session_id = Some(fx.session_id);
        let ctx = crate::mcp::tools::ToolCtx {
            state: &fx.state,
            pool: &fx.pool,
            scope: &scope,
        };
        let result = source
            .call(
                &ctx,
                &sourced_tool("browser__click", false),
                json!({ "ref": "e3" }),
            )
            .await
            .expect("hold without shot");
        assert!(!result.is_error);
        assert_eq!(act_hits.load(Ordering::SeqCst), 0);
        let meta: Option<Value> = sqlx::query_scalar(
            "SELECT action_metadata FROM chat_messages WHERE session_id = $1 ORDER BY seq DESC LIMIT 1",
        )
        .bind(fx.session_id)
        .fetch_one(&fx.pool)
        .await
        .expect("meta");
        let proposal = &meta.expect("action_metadata")["proposals"][0];
        assert!(
            proposal.get("screenshotPath").is_none(),
            "omit null screenshotPath"
        );
        assert!(proposal.get("tabId").is_none(), "omit null tabId");
        assert_eq!(proposal["status"], "pending");
        server.abort();
    }

    #[tokio::test]
    async fn approve_act_failure_audits_error_and_stays_retryable() {
        use axum::http::StatusCode;
        use axum::routing::post;
        use axum::{Json, Router};
        use std::sync::atomic::{AtomicUsize, Ordering};

        let Some(fx) = hold_fixture("Publish").await else {
            return;
        };
        let (message_id, proposal_id) = hold_publish(&fx).await;
        fx.server.abort();

        let act_hits = Arc::new(AtomicUsize::new(0));
        let act_hits_route = act_hits.clone();
        let app = Router::new()
            .route(
                "/describe",
                post(|| async {
                    Json(json!({
                        "tabId": "t1",
                        "url": "https://example.com/compose",
                        "ref": "e3",
                        "role": "button",
                        "name": "Publish",
                        "value": "",
                        "ariaLabel": "",
                        "tag": "button",
                        "type": "button",
                        "inForm": false,
                        "isSubmit": false,
                    }))
                }),
            )
            .route(
                "/act",
                post(move || {
                    let hits = act_hits_route.clone();
                    async move {
                        hits.fetch_add(1, Ordering::SeqCst);
                        (
                            StatusCode::BAD_REQUEST,
                            Json(json!({ "error": "click failed" })),
                        )
                    }
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.expect("serve");
        });
        let source = test_source(&format!("http://{addr}"), "tok", Some(fx.pool.clone()));
        let mut state = (*fx.state).clone();
        state.browser = Some(source);

        crate::services::chat_service::ChatService::new(&fx.pool)
            .accept_proposal(
                fx.session_id,
                message_id,
                proposal_id,
                fx.user_id,
                &state.config.knowledge,
                crate::services::chat_service::AcceptProposalInput {
                    title: None,
                    description: None,
                    board_id: None,
                    knowledge_type: None,
                    scope: None,
                    created_by: "test@example.com",
                    selected_child_ids: None,
                    artifacts_dir: std::path::Path::new(&state.config.storage.artifacts_dir),
                    args: None,
                    app_state: Some(&state),
                },
            )
            .await
            .expect("failed is settled");

        let proposal = proposal_state(&fx, message_id).await;
        assert_eq!(proposal["status"], "failed");
        assert_eq!(act_hits.load(Ordering::SeqCst), 1);
        let (approver, error, _) = audit_with_outcome(&fx, "error").await.expect("error audit");
        assert_eq!(approver, Some(fx.user_id.to_string()));
        assert!(error.is_some());
        assert!(audit_with_outcome(&fx, "approved").await.is_none());

        // Failed stays rejectable / reclaimable (not a stuck pending UI).
        crate::services::chat_service::ChatService::new(&fx.pool)
            .reject_proposal(fx.session_id, message_id, proposal_id, fx.user_id)
            .await
            .expect("reject failed");
        assert_eq!(proposal_state(&fx, message_id).await["status"], "rejected");
        server.abort();
    }
}
