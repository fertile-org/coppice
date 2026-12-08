use crate::domain::context_profile::ContextProfile;
use crate::domain::Id;
use crate::mcp::protocol::{ToolContent, ToolDefinition, ToolResult};
use crate::mcp::source::{
    CoreToolSource, SkillToolSource, SourceKind, SourcedTool, ToolSource, UnlistedClaim,
};
use crate::mcp::token::RunToolScope;
use crate::mcp::tools::{ToolCtx, ToolError};
use crate::AppState;
use serde_json::Value;
use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
const TRUNCATION_SUFFIX: &str = "\n…[truncated: use limit/before to page]";
const ARGS_SUMMARY_CHARS: usize = 200;
/// The chat reply path; allowed on read-only profiles despite writing.
const REPLY_TOOL: &str = "result_submit";
pub const DEFAULT_LIST_TIMEOUT: Duration = Duration::from_secs(10);

/// A non-read-only plugin tool the chat agent may propose (not call via `/mcp`).
#[derive(Debug, Clone)]
pub struct ProposableWriteTool {
    pub plugin: String,
    pub tool: String,
    pub description: String,
    pub input_schema: Value,
}

/// Failure from [`ToolRegistry::call_approved_plugin`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApprovedCallError {
    NotAvailable,
    Timeout,
    Tool(String),
    Internal(String),
}

impl ApprovedCallError {
    pub fn message(&self) -> String {
        match self {
            Self::NotAvailable => "tool is not available or not granted to this agent".into(),
            Self::Timeout => "timeout".into(),
            Self::Tool(msg) | Self::Internal(msg) => msg.clone(),
        }
    }
}

/// Synthetic Full-profile scope so plugin sources list write tools.
fn approved_call_scope(plugin_ids: &[Id]) -> RunToolScope {
    RunToolScope {
        token_id: Id::nil(),
        run_id: Id::nil(),
        agent_id: Id::nil(),
        ticket_id: None,
        chat_session_id: None,
        board_id: None,
        profile: ContextProfile::Full,
        job_type: "chat_tool_approval".into(),
        compaction_ticket_ids: Vec::new(),
        plugin_ids: plugin_ids.to_vec(),
    }
}

/// Why `find` returned no tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Miss {
    /// Listed, but not allowed for the scope's profile.
    Filtered,
    /// No source listed the name.
    Unlisted,
}

#[derive(Clone, Copy)]
enum CallStatus {
    Ok,
    Error,
    Denied,
    Timeout,
}

impl CallStatus {
    fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Error => "error",
            Self::Denied => "denied",
            Self::Timeout => "timeout",
        }
    }
}

/// Routes MCP tool calls over an ordered list of sources: merges their tools,
/// applies the profile filter, enforces limits, and logs every call.
pub struct ToolRegistry {
    sources: Vec<Arc<dyn ToolSource>>,
    list_timeout: Duration,
    warned_duplicates: Mutex<HashSet<String>>,
}

impl ToolRegistry {
    pub fn new(sources: Vec<Arc<dyn ToolSource>>) -> Self {
        Self {
            sources,
            list_timeout: DEFAULT_LIST_TIMEOUT,
            warned_duplicates: Mutex::new(HashSet::new()),
        }
    }

    /// Bounds each source's `list`; a source that overruns contributes no tools.
    pub fn with_list_timeout(mut self, list_timeout: Duration) -> Self {
        self.list_timeout = list_timeout;
        self
    }

    /// Core, then skill tools.
    pub fn builtin() -> Self {
        Self::new(vec![Arc::new(CoreToolSource), Arc::new(SkillToolSource)])
    }

    pub async fn tools_for(&self, scope: &RunToolScope) -> Vec<SourcedTool> {
        self.resolve(scope)
            .await
            .into_iter()
            .map(|(_, tool)| tool)
            .collect()
    }

    /// Plugin write tools for chat proposal context / validation. Bypasses the
    /// HumanChat/Conversation read-only filter; never exposed via `/mcp`.
    pub async fn proposable_write_tools(
        &self,
        plugin_ids: &[Id],
        plugin_names: &[(Id, String)],
    ) -> Vec<ProposableWriteTool> {
        if plugin_ids.is_empty() {
            return Vec::new();
        }
        let scope = approved_call_scope(plugin_ids);
        let mut out = Vec::new();
        for (_index, tool) in self.resolve_unfiltered(&scope).await {
            if tool.source != SourceKind::Plugin
                || tool.def.read_only
                || is_design_tool(&tool.def.name)
            {
                continue;
            }
            let Some(plugin_id) = tool.plugin_id else {
                continue;
            };
            if !plugin_ids.contains(&plugin_id) {
                continue;
            }
            let remote = tool
                .key
                .split_once('/')
                .map(|(_, name)| name)
                .unwrap_or(tool.key.as_str());
            let Some(plugin) = plugin_names
                .iter()
                .find(|(id, name)| {
                    *id == plugin_id
                        && crate::mcp::proxy::naming::exposed_name(name, remote) == tool.def.name
                })
                .map(|(_, name)| name.clone())
            else {
                continue;
            };
            out.push(ProposableWriteTool {
                plugin,
                tool: remote.to_string(),
                description: tool.def.description.clone(),
                input_schema: tool.def.input_schema.clone(),
            });
        }
        out
    }

    /// Look up one granted plugin write tool by plugin + remote tool name.
    pub async fn lookup_proposable_write_tool(
        &self,
        plugin_ids: &[Id],
        plugin_names: &[(Id, String)],
        plugin: &str,
        tool: &str,
    ) -> Option<ProposableWriteTool> {
        self.proposable_write_tools(plugin_ids, plugin_names)
            .await
            .into_iter()
            .find(|t| t.plugin == plugin && t.tool == tool)
    }

    /// Classify a proposed `call_tool` against granted plugin tools (write or read-only).
    pub async fn lookup_granted_plugin_tool(
        &self,
        plugin_ids: &[Id],
        plugin_names: &[(Id, String)],
        plugin: &str,
        tool: &str,
    ) -> crate::domain::chat_action::CallToolLookup {
        use crate::domain::chat_action::CallToolLookup;
        if plugin_ids.is_empty() {
            return CallToolLookup::Missing;
        }
        let scope = approved_call_scope(plugin_ids);
        let exposed = crate::mcp::proxy::naming::exposed_name(plugin, tool);
        for (_index, sourced) in self.resolve_unfiltered(&scope).await {
            if sourced.source != SourceKind::Plugin || is_design_tool(&sourced.def.name) {
                continue;
            }
            if sourced.def.name != exposed {
                continue;
            }
            let Some(plugin_id) = sourced.plugin_id else {
                continue;
            };
            if !plugin_ids.contains(&plugin_id) {
                continue;
            }
            if !plugin_names
                .iter()
                .any(|(id, name)| *id == plugin_id && name == plugin)
            {
                continue;
            }
            return CallToolLookup::Found {
                read_only: sourced.def.read_only,
                input_schema: sourced.def.input_schema.clone(),
            };
        }
        CallToolLookup::Missing
    }

    /// Run a previously approved plugin write tool. Bypasses `allowed_for`;
    /// unreachable from the `/mcp` handler. Does not write `run_tool_calls`.
    pub async fn call_approved_plugin(
        &self,
        state: &AppState,
        plugin_ids: &[Id],
        plugin_names: &[(Id, String)],
        plugin: &str,
        tool: &str,
        args: Value,
    ) -> Result<ToolResult, ApprovedCallError> {
        let scope = approved_call_scope(plugin_ids);
        let exposed = crate::mcp::proxy::naming::exposed_name(plugin, tool);
        let Some((source_index, sourced)) =
            self.resolve_unfiltered(&scope)
                .await
                .into_iter()
                .find(|(_, t)| {
                    t.source == SourceKind::Plugin
                        && !t.def.read_only
                        && !is_design_tool(&t.def.name)
                        && t.def.name == exposed
                        && t.plugin_id.is_some_and(|id| plugin_ids.contains(&id))
                        && plugin_names
                            .iter()
                            .any(|(id, name)| t.plugin_id == Some(*id) && name == plugin)
                })
        else {
            let _ = plugin_names;
            return Err(ApprovedCallError::NotAvailable);
        };
        let Some(pool) = state.db.as_ref() else {
            return Err(ApprovedCallError::Internal("no database".into()));
        };
        let ctx = ToolCtx {
            state,
            pool,
            scope: &scope,
        };
        let timeout = Duration::from_secs(state.config.mcp.call_timeout_secs);
        match tokio::time::timeout(
            timeout,
            self.sources[source_index].call(&ctx, &sourced, args),
        )
        .await
        {
            Err(_) => Err(ApprovedCallError::Timeout),
            Ok(Ok(result)) => Ok(result),
            Ok(Err(err)) => Err(ApprovedCallError::Tool(err.message())),
        }
    }

    /// Like `resolve`, but skips the profile read-only filter.
    async fn resolve_unfiltered(&self, scope: &RunToolScope) -> Vec<(usize, SourcedTool)> {
        let listed = futures_util::future::join_all(
            self.sources
                .iter()
                .map(|source| self.list_source(source.as_ref(), scope)),
        )
        .await;
        let mut seen = HashSet::new();
        let mut merged = Vec::new();
        for (index, tools) in listed.into_iter().enumerate() {
            for tool in tools {
                if seen.insert(tool.def.name.clone()) {
                    merged.push((index, tool));
                } else {
                    self.warn_duplicate(&tool);
                }
            }
        }
        merged
    }

    async fn list_source(&self, source: &dyn ToolSource, scope: &RunToolScope) -> Vec<SourcedTool> {
        match tokio::time::timeout(self.list_timeout, source.list(scope)).await {
            Ok(tools) => tools,
            Err(_) => {
                // `source` on a log line is server, http, or cli. The catalog kind is separate.
                tracing::warn!(
                    tool_source = source.kind().as_str(),
                    "tool source list timed out"
                );
                Vec::new()
            }
        }
    }

    /// Merged tool set for `scope`, each paired with the index of its source.
    async fn resolve(&self, scope: &RunToolScope) -> Vec<(usize, SourcedTool)> {
        let listed = futures_util::future::join_all(
            self.sources
                .iter()
                .map(|source| self.list_source(source.as_ref(), scope)),
        )
        .await;
        let mut seen = HashSet::new();
        let mut merged = Vec::new();
        for (index, tools) in listed.into_iter().enumerate() {
            for tool in tools {
                if seen.insert(tool.def.name.clone()) {
                    merged.push((index, tool));
                } else {
                    self.warn_duplicate(&tool);
                }
            }
        }
        merged.retain(|(_, tool)| allowed_for(scope.profile, &scope.job_type, &tool.def));
        merged
    }

    /// Same answer as `resolve` for one name, but stops at the first source that
    /// has it, so core calls never wait on later (e.g. plugin) sources.
    async fn find(&self, scope: &RunToolScope, name: &str) -> Result<(usize, SourcedTool), Miss> {
        for (index, source) in self.sources.iter().enumerate() {
            let found = self
                .list_source(source.as_ref(), scope)
                .await
                .into_iter()
                .find(|tool| tool.def.name == name);
            if let Some(tool) = found {
                return if allowed_for(scope.profile, &scope.job_type, &tool.def) {
                    Ok((index, tool))
                } else {
                    Err(Miss::Filtered)
                };
            }
        }
        Err(Miss::Unlisted)
    }

    /// First source that claims an unlisted `name`, each bounded like `list`.
    async fn claim(&self, scope: &RunToolScope, name: &str) -> Option<(SourceKind, UnlistedClaim)> {
        for source in &self.sources {
            let claim = tokio::time::timeout(self.list_timeout, source.claim_unlisted(scope, name))
                .await
                .ok()
                .flatten();
            if let Some(claim) = claim {
                return Some((source.kind(), claim));
            }
        }
        None
    }

    fn warn_duplicate(&self, tool: &SourcedTool) {
        let mut warned = self
            .warned_duplicates
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if warned.insert(tool.def.name.clone()) {
            tracing::warn!(
                tool = %tool.def.name,
                tool_source = tool.source.as_str(),
                "duplicate mcp tool name; keeping the first source's tool"
            );
        }
    }

    #[cfg(test)]
    fn warned_duplicates(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .warned_duplicates
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .cloned()
            .collect();
        names.sort();
        names
    }

    pub async fn call(
        &self,
        state: &AppState,
        scope: &RunToolScope,
        name: &str,
        args: Value,
    ) -> ToolResult {
        let started = Instant::now();
        let (index, tool) = match self.find(scope, name).await {
            Ok(found) => found,
            Err(miss) => {
                let claim = match miss {
                    Miss::Unlisted => self.claim(scope, name).await,
                    Miss::Filtered => None,
                };
                let (source, plugin_id, status, message) = match claim {
                    Some((source, claim)) => {
                        (source, claim.plugin_id, CallStatus::Error, claim.message)
                    }
                    None => (
                        SourceKind::Core,
                        None,
                        CallStatus::Denied,
                        format!("denied: tool \"{name}\" is not available for this run"),
                    ),
                };
                let entry = CallLog {
                    tool: name,
                    source,
                    plugin_id,
                    args: &args,
                    status,
                    error: Some(&message),
                    started,
                };
                log_call(state, scope, entry).await;
                return ToolResult::text(message, true);
            }
        };

        let (status, result, error) = self
            .run(
                state,
                scope,
                self.sources[index].as_ref(),
                &tool,
                args.clone(),
            )
            .await;
        let entry = CallLog {
            tool: name,
            source: tool.source,
            plugin_id: tool.plugin_id,
            args: &args,
            status,
            error: error.as_deref(),
            started,
        };
        log_call(state, scope, entry).await;
        result
    }

    async fn run(
        &self,
        state: &AppState,
        scope: &RunToolScope,
        source: &dyn ToolSource,
        tool: &SourcedTool,
        args: Value,
    ) -> (CallStatus, ToolResult, Option<String>) {
        let name = tool.def.name.as_str();
        let Some(pool) = state.db.as_ref() else {
            tracing::error!(tool = name, "mcp tool call without database");
            return error_output(CallStatus::Error, "internal error");
        };
        let ctx = ToolCtx { state, pool, scope };
        let timeout = Duration::from_secs(state.config.mcp.call_timeout_secs);
        match tokio::time::timeout(timeout, source.call(&ctx, tool, args)).await {
            Err(_) => error_output(CallStatus::Timeout, "timeout"),
            Ok(result) => {
                if let Err(ToolError::Internal(inner)) = &result {
                    tracing::error!(tool = name, run_id = %scope.run_id, error = ?inner, "mcp tool failed");
                }
                classify(result, state.config.mcp.max_output_bytes)
            }
        }
    }
}

fn is_design_tool(name: &str) -> bool {
    name.starts_with("design__")
}

fn is_browser_act_tool(name: &str) -> bool {
    crate::mcp::browser_source::is_browser_act_tool(name)
}

/// Creates a sign-in request. It does not click or type, so it belongs with
/// the browser read tools, including chat and plan/verify runs.
fn is_browser_sign_in_tool(name: &str) -> bool {
    name == "browser__request_sign_in"
}

fn allowed_for(profile: ContextProfile, job_type: &str, def: &ToolDefinition) -> bool {
    // Plugin builder plan/build: result_submit only (no ticket/knowledge/design/skills/proxy).
    if crate::domain::plugin_build::is_plugin_build_job(job_type) {
        return def.name == REPLY_TOOL;
    }
    if crate::domain::workflow::is_read_only_job(job_type) {
        // Act tools stay chat-only; do not exempt them on plan/verify jobs.
        // Sign-in only creates a request, so it stays with the read tools.
        return def.read_only
            || def.name == REPLY_TOOL
            || is_design_tool(&def.name)
            || is_browser_sign_in_tool(&def.name);
    }
    match profile {
        ContextProfile::HumanChat | ContextProfile::Conversation => {
            def.read_only
                || def.name == REPLY_TOOL
                || is_design_tool(&def.name)
                || is_browser_act_tool(&def.name)
                || is_browser_sign_in_tool(&def.name)
        }
        ContextProfile::Full | ContextProfile::HumanAgent | ContextProfile::KnowledgeCompaction => {
            // Act tools are chat-only; Full/ticket profiles never list them (source filters),
            // and must not pass the filter if a source misfires.
            !is_browser_act_tool(&def.name)
        }
        ContextProfile::ConnectorCheck => crate::mcp::catalog::core_tools_for(profile)
            .into_iter()
            .any(|tool| tool.name() == def.name),
    }
}

struct CallLog<'a> {
    tool: &'a str,
    source: SourceKind,
    plugin_id: Option<Id>,
    args: &'a Value,
    status: CallStatus,
    error: Option<&'a str>,
    started: Instant,
}

async fn log_call(state: &AppState, scope: &RunToolScope, entry: CallLog<'_>) {
    let Some(pool) = state.db.as_ref() else {
        return;
    };
    let duration_ms = i32::try_from(entry.started.elapsed().as_millis()).unwrap_or(i32::MAX);
    let result = sqlx::query(
        r#"
        INSERT INTO run_tool_calls (id, run_id, tool, source, plugin_id, args_summary, status, error, duration_ms)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
        "#,
    )
    .bind(Id::new())
    .bind(scope.run_id)
    .bind(entry.tool)
    .bind(entry.source.as_str())
    .bind(entry.plugin_id)
    .bind(summarize_args(entry.args))
    .bind(entry.status.as_str())
    .bind(entry.error)
    .bind(duration_ms)
    .execute(pool)
    .await;
    if let Err(e) = result {
        tracing::warn!(run_id = %scope.run_id, tool = entry.tool, error = %e, "failed to log mcp tool call");
    }
}

fn error_output(status: CallStatus, message: &str) -> (CallStatus, ToolResult, Option<String>) {
    (
        status,
        ToolResult::text(message, true),
        Some(message.to_string()),
    )
}

fn summarize_args(args: &Value) -> String {
    args.to_string().chars().take(ARGS_SUMMARY_CHARS).collect()
}

fn classify(
    result: Result<ToolResult, ToolError>,
    max_output_bytes: usize,
) -> (CallStatus, ToolResult, Option<String>) {
    match result {
        Ok(mut output) => {
            for block in &mut output.content {
                if let ToolContent::Text(text) = block {
                    *text = truncate_output(std::mem::take(text), max_output_bytes);
                }
            }
            if !output.is_error {
                return (CallStatus::Ok, output, None);
            }
            let error = output
                .content
                .iter()
                .find_map(|block| match block {
                    ToolContent::Text(text) => Some(text.clone()),
                    ToolContent::Image { .. } => None,
                })
                .unwrap_or_else(|| "tool error".to_string());
            (CallStatus::Error, output, Some(error))
        }
        Err(e) => {
            let status = match e {
                ToolError::Denied(_) => CallStatus::Denied,
                _ => CallStatus::Error,
            };
            error_output(status, &e.message())
        }
    }
}

/// The returned text, suffix included, never exceeds `max_bytes`.
fn truncate_output(text: String, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text;
    }
    let mut end = max_bytes.saturating_sub(TRUNCATION_SUFFIX.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let mut out = format!("{}{}", &text[..end], TRUNCATION_SUFFIX);
    if out.len() > max_bytes {
        let mut cut = max_bytes;
        while !out.is_char_boundary(cut) {
            cut -= 1;
        }
        out.truncate(cut);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::context_profile::ContextProfile;
    use crate::domain::Id;
    use crate::mcp::protocol::{ToolContent, ToolDefinition, ToolResult};
    use crate::mcp::source::{SourceKind, SourcedTool, ToolSource, UnlistedClaim};
    use crate::mcp::token::RunToolScope;
    use crate::mcp::tools::{ToolCtx, ToolError};
    use async_trait::async_trait;
    use serde_json::{json, Value};
    use std::sync::Arc;

    struct FakeSource {
        kind: SourceKind,
        tools: Vec<(&'static str, bool)>,
    }

    #[async_trait]
    impl ToolSource for FakeSource {
        fn kind(&self) -> SourceKind {
            self.kind
        }
        async fn list(&self, _scope: &RunToolScope) -> Vec<SourcedTool> {
            self.tools
                .iter()
                .map(|(name, read_only)| SourcedTool {
                    def: ToolDefinition {
                        name: (*name).to_string(),
                        description: format!("{name} from {}", self.kind.as_str()),
                        input_schema: json!({"type": "object"}),
                        read_only: *read_only,
                    },
                    source: self.kind,
                    plugin_id: None,
                    key: (*name).to_string(),
                })
                .collect()
        }
        async fn call(
            &self,
            _ctx: &ToolCtx<'_>,
            _tool: &SourcedTool,
            _args: Value,
        ) -> Result<ToolResult, ToolError> {
            Ok(ToolResult {
                content: vec![ToolContent::Text("ok".into())],
                is_error: false,
            })
        }
    }

    fn scope(profile: ContextProfile) -> RunToolScope {
        RunToolScope {
            token_id: Id::new(),
            run_id: Id::new(),
            agent_id: Id::new(),
            ticket_id: None,
            chat_session_id: None,
            board_id: None,
            profile,
            job_type: "work_on_ticket".into(),
            compaction_ticket_ids: vec![],
            plugin_ids: vec![],
        }
    }

    fn fake(kind: SourceKind, tools: Vec<(&'static str, bool)>) -> Arc<dyn ToolSource> {
        Arc::new(FakeSource { kind, tools })
    }

    async fn names(registry: &ToolRegistry, profile: ContextProfile) -> Vec<String> {
        registry
            .tools_for(&scope(profile))
            .await
            .into_iter()
            .map(|t| t.def.name)
            .collect()
    }

    #[tokio::test]
    async fn merge_keeps_source_order_and_first_duplicate() {
        let registry = ToolRegistry::new(vec![
            fake(SourceKind::Core, vec![("a", true), ("x", true)]),
            fake(SourceKind::Plugin, vec![("x", true), ("b", true)]),
        ]);
        for _ in 0..2 {
            let tools = registry.tools_for(&scope(ContextProfile::Full)).await;
            let listed: Vec<&str> = tools.iter().map(|t| t.def.name.as_str()).collect();
            assert_eq!(listed, vec!["a", "x", "b"]);
            let x = tools.iter().find(|t| t.def.name == "x").unwrap();
            assert_eq!(x.source, SourceKind::Core);
            assert_eq!(x.def.description, "x from core");
        }
        assert_eq!(registry.warned_duplicates(), vec!["x".to_string()]);
    }

    #[tokio::test]
    async fn chat_profiles_list_unchanged() {
        let registry = ToolRegistry::builtin();
        let full: Vec<&str> = vec![
            "board_agents",
            "ticket_get",
            "ticket_comments",
            "ticket_runs",
            "ticket_search",
            "knowledge_search",
            "knowledge_get",
            "knowledge_flag",
            "knowledge_propose",
            "wiki_required",
            "wiki_list",
            "wiki_get",
            "comment_post",
            "result_submit",
            "skill_list",
            "skill_load",
        ];
        let chat: Vec<&str> = full
            .iter()
            .copied()
            .filter(|n| *n != "comment_post" && *n != "knowledge_flag" && *n != "knowledge_propose")
            .collect();
        let mut conversation = chat.clone();
        conversation.insert(conversation.len() - 1, "open_repo");
        // Every conversation lists boards. The fixture scope has no board.
        conversation.push("board_list");
        let compaction = vec![
            "ticket_get",
            "ticket_comments",
            "ticket_runs",
            "knowledge_search",
            "knowledge_get",
            "skill_list",
            "skill_load",
            "result_submit",
        ];
        let check = vec!["ticket_get", "result_submit"];
        for (profile, expected) in [
            (ContextProfile::Full, &full),
            (ContextProfile::HumanAgent, &full),
            (ContextProfile::HumanChat, &chat),
            (ContextProfile::Conversation, &conversation),
            (ContextProfile::KnowledgeCompaction, &compaction),
            (ContextProfile::ConnectorCheck, &check),
        ] {
            let mut got = names(&registry, profile).await;
            got.sort();
            let mut want: Vec<String> = expected.iter().map(|s| s.to_string()).collect();
            want.sort();
            assert_eq!(got, want, "{}", profile.as_str());
        }
    }

    #[tokio::test]
    async fn boardless_conversation_lists_read_only_workspace_tools() {
        let registry = ToolRegistry::builtin();
        let tools = registry
            .tools_for(&scope(ContextProfile::Conversation))
            .await;
        let board_list = tools.iter().find(|t| t.def.name == "board_list").unwrap();
        assert!(board_list.def.read_only);
        let search = tools
            .iter()
            .find(|t| t.def.name == "ticket_search")
            .unwrap();
        assert!(
            search.def.description.contains("every board"),
            "{}",
            search.def.description
        );
        assert!(
            search.def.description.contains("matchedIn"),
            "{}",
            search.def.description
        );
        let knowledge = tools
            .iter()
            .find(|t| t.def.name == "knowledge_search")
            .unwrap();
        assert!(
            knowledge.def.description.contains("every board"),
            "{}",
            knowledge.def.description
        );
        assert!(tools
            .iter()
            .all(|t| t.def.read_only || t.def.name == "result_submit"));
        assert!(!tools.iter().any(|t| t.def.name == "comment_post"));

        // A board on the conversation token only marks the focus repo.
        let mut attached = scope(ContextProfile::Conversation);
        attached.board_id = Some(Id::new());
        let attached_tools = registry.tools_for(&attached).await;
        assert!(attached_tools.iter().any(|t| t.def.name == "board_list"));
        let attached_search = attached_tools
            .iter()
            .find(|t| t.def.name == "ticket_search")
            .unwrap();
        assert!(
            attached_search.def.description.contains("every board"),
            "{}",
            attached_search.def.description
        );
        assert!(attached_tools
            .iter()
            .all(|t| t.def.read_only || t.def.name == "result_submit"));

        let mut human = scope(ContextProfile::HumanChat);
        human.board_id = None;
        let human_tools = registry.tools_for(&human).await;
        assert!(!human_tools.iter().any(|t| t.def.name == "board_list"));
        let human_search = human_tools
            .iter()
            .find(|t| t.def.name == "ticket_search")
            .unwrap();
        assert!(human_search.def.description.contains("current board"));
        assert!(
            human_search.def.description.contains("matchedIn"),
            "{}",
            human_search.def.description
        );
    }

    #[tokio::test]
    async fn chat_filter_drops_non_read_only_but_keeps_result_submit() {
        let registry = ToolRegistry::new(vec![fake(
            SourceKind::Plugin,
            vec![
                ("writer", false),
                ("reader", true),
                ("result_submit", false),
            ],
        )]);
        assert_eq!(
            names(&registry, ContextProfile::Full).await,
            vec!["writer", "reader", "result_submit"]
        );
        for profile in [ContextProfile::HumanChat, ContextProfile::Conversation] {
            assert_eq!(
                names(&registry, profile).await,
                vec!["reader", "result_submit"]
            );
        }
    }

    #[tokio::test]
    async fn read_only_jobs_keep_design_tools() {
        let def = ToolDefinition {
            name: "design__create".into(),
            description: String::new(),
            input_schema: serde_json::json!({"type":"object"}),
            read_only: false,
        };
        assert!(allowed_for(
            ContextProfile::Conversation,
            "conversation",
            &def
        ));
        assert!(allowed_for(ContextProfile::Full, "plan_ticket", &def));
        assert!(!allowed_for(
            ContextProfile::Conversation,
            "conversation",
            &ToolDefinition {
                name: "comment_post".into(),
                description: String::new(),
                input_schema: serde_json::json!({"type":"object"}),
                read_only: false,
            }
        ));
    }

    #[test]
    fn chat_profiles_keep_browser_act_tools_full_drops_them() {
        let click = ToolDefinition {
            name: "browser__click".into(),
            description: String::new(),
            input_schema: serde_json::json!({"type":"object"}),
            read_only: false,
        };
        assert!(allowed_for(
            ContextProfile::Conversation,
            "chat_turn",
            &click
        ));
        assert!(allowed_for(ContextProfile::HumanChat, "chat_turn", &click));
        assert!(!allowed_for(ContextProfile::Full, "work_on_ticket", &click));
        assert!(
            !allowed_for(ContextProfile::Full, "plan_ticket", &click),
            "read-only jobs must not exempt browser act tools"
        );
        assert!(!allowed_for(ContextProfile::Full, "verify_parent", &click));
        assert!(!allowed_for(
            ContextProfile::Full,
            "work_on_ticket",
            &ToolDefinition {
                name: "browser__type".into(),
                description: String::new(),
                input_schema: serde_json::json!({"type":"object"}),
                read_only: false,
            }
        ));
    }

    #[test]
    fn sign_in_follows_the_browser_read_tools() {
        let sign_in = ToolDefinition {
            name: "browser__request_sign_in".into(),
            description: String::new(),
            input_schema: serde_json::json!({"type":"object"}),
            read_only: false,
        };
        let read = ToolDefinition {
            name: "browser__navigate".into(),
            description: String::new(),
            input_schema: serde_json::json!({"type":"object"}),
            read_only: true,
        };
        let click = ToolDefinition {
            name: "browser__click".into(),
            description: String::new(),
            input_schema: serde_json::json!({"type":"object"}),
            read_only: false,
        };
        let contexts = [
            (ContextProfile::HumanChat, "chat_turn"),
            (ContextProfile::Conversation, "chat_turn"),
            (ContextProfile::Full, "work_on_ticket"),
            (ContextProfile::HumanAgent, "work_on_ticket"),
            (ContextProfile::Full, "plan_ticket"),
            (ContextProfile::Full, "verify_parent"),
            (ContextProfile::KnowledgeCompaction, "knowledge_compaction"),
        ];
        for (profile, job) in contexts {
            assert!(
                allowed_for(profile, job, &read),
                "browser read tools are listed for {job}"
            );
            assert!(
                allowed_for(profile, job, &sign_in),
                "sign-in stays with the read tools for {job}"
            );
        }
        assert!(
            !allowed_for(ContextProfile::Full, "plan_ticket", &click),
            "plan runs still do not get click or type"
        );
        assert!(!allowed_for(
            ContextProfile::Conversation,
            "plan_ticket",
            &click
        ));
        assert!(!allowed_for(
            ContextProfile::Full,
            "plan_plugin_build",
            &sign_in
        ));
        assert!(!allowed_for(ContextProfile::Full, "build_plugin", &sign_in));
        assert!(!allowed_for(
            ContextProfile::ConnectorCheck,
            "connector_check",
            &sign_in
        ));
        assert!(!allowed_for(
            ContextProfile::ConnectorCheck,
            "connector_check",
            &read
        ));
    }

    #[test]
    fn plugin_build_jobs_allow_only_result_submit() {
        let reply = ToolDefinition {
            name: "result_submit".into(),
            description: String::new(),
            input_schema: serde_json::json!({"type":"object"}),
            read_only: false,
        };
        let ticket = ToolDefinition {
            name: "ticket_get".into(),
            description: String::new(),
            input_schema: serde_json::json!({"type":"object"}),
            read_only: true,
        };
        for job in ["plan_plugin_build", "build_plugin"] {
            assert!(allowed_for(ContextProfile::Full, job, &reply));
            assert!(!allowed_for(ContextProfile::Full, job, &ticket));
            assert!(!allowed_for(
                ContextProfile::Full,
                job,
                &ToolDefinition {
                    name: "design__create".into(),
                    description: String::new(),
                    input_schema: serde_json::json!({"type":"object"}),
                    read_only: false,
                }
            ));
        }
    }

    struct HungSource;

    #[async_trait]
    impl ToolSource for HungSource {
        fn kind(&self) -> SourceKind {
            SourceKind::Plugin
        }
        async fn list(&self, _scope: &RunToolScope) -> Vec<SourcedTool> {
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            Vec::new()
        }
        async fn call(
            &self,
            _ctx: &ToolCtx<'_>,
            _tool: &SourcedTool,
            _args: Value,
        ) -> Result<ToolResult, ToolError> {
            unreachable!("hung source is never resolved")
        }
    }

    #[tokio::test]
    async fn hung_source_list_times_out_core_tools_intact() {
        let registry = ToolRegistry::new(vec![Arc::new(CoreToolSource), Arc::new(HungSource)])
            .with_list_timeout(std::time::Duration::from_millis(100));
        let started = std::time::Instant::now();
        let got = names(&registry, ContextProfile::Full).await;
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
        let want: Vec<String> = crate::mcp::catalog::core_tools_for(ContextProfile::Full)
            .into_iter()
            .map(|t| t.definition().name)
            .collect();
        assert!(!want.is_empty());
        assert_eq!(got, want);
        assert_eq!(DEFAULT_LIST_TIMEOUT, std::time::Duration::from_secs(10));
    }

    struct CountingSource {
        inner: Arc<dyn ToolSource>,
        lists: std::sync::atomic::AtomicUsize,
    }

    #[async_trait]
    impl ToolSource for CountingSource {
        fn kind(&self) -> SourceKind {
            self.inner.kind()
        }
        async fn list(&self, scope: &RunToolScope) -> Vec<SourcedTool> {
            self.lists.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            self.inner.list(scope).await
        }
        async fn call(
            &self,
            ctx: &ToolCtx<'_>,
            tool: &SourcedTool,
            args: Value,
        ) -> Result<ToolResult, ToolError> {
            self.inner.call(ctx, tool, args).await
        }
    }

    #[tokio::test]
    async fn call_lookup_stops_at_first_source_with_the_name() {
        let later = Arc::new(CountingSource {
            inner: fake(SourceKind::Plugin, vec![("x", true), ("writer", false)]),
            lists: std::sync::atomic::AtomicUsize::new(0),
        });
        let registry = ToolRegistry::new(vec![
            fake(SourceKind::Core, vec![("a", true), ("x", true)]),
            later.clone(),
        ]);
        let lists = || later.lists.load(std::sync::atomic::Ordering::SeqCst);
        let full = scope(ContextProfile::Full);

        let (index, tool) = registry.find(&full, "a").await.unwrap();
        assert_eq!((index, tool.source), (0, SourceKind::Core));
        assert_eq!(lists(), 0, "core lookup must not list later sources");

        let (index, tool) = registry.find(&full, "x").await.unwrap();
        assert_eq!((index, tool.source), (0, SourceKind::Core));
        assert_eq!(tool.def.description, "x from core");
        assert_eq!(lists(), 0);

        let (index, tool) = registry.find(&full, "writer").await.unwrap();
        assert_eq!((index, tool.source), (1, SourceKind::Plugin));
        assert_eq!(lists(), 1);

        assert_eq!(
            registry
                .find(&scope(ContextProfile::HumanChat), "writer")
                .await
                .err(),
            Some(Miss::Filtered)
        );
        assert_eq!(
            registry.find(&full, "missing").await.err(),
            Some(Miss::Unlisted)
        );
    }

    struct ClaimingSource;

    #[async_trait]
    impl ToolSource for ClaimingSource {
        fn kind(&self) -> SourceKind {
            SourceKind::Plugin
        }
        async fn list(&self, _scope: &RunToolScope) -> Vec<SourcedTool> {
            Vec::new()
        }
        async fn call(
            &self,
            _ctx: &ToolCtx<'_>,
            _tool: &SourcedTool,
            _args: Value,
        ) -> Result<ToolResult, ToolError> {
            unreachable!("claiming source lists nothing")
        }
        async fn claim_unlisted(&self, _scope: &RunToolScope, name: &str) -> Option<UnlistedClaim> {
            name.starts_with("p__").then(|| UnlistedClaim {
                plugin_id: Some(Id::from_u128(5)),
                message: "plugin \"p\" unavailable".into(),
            })
        }
    }

    #[tokio::test]
    async fn unlisted_names_are_claimed_by_their_source() {
        let registry = ToolRegistry::new(vec![
            Arc::new(CoreToolSource),
            Arc::new(SkillToolSource),
            Arc::new(ClaimingSource),
        ]);
        let full = scope(ContextProfile::Full);
        assert_eq!(
            registry.claim(&full, "p__tool").await,
            Some((
                SourceKind::Plugin,
                UnlistedClaim {
                    plugin_id: Some(Id::from_u128(5)),
                    message: "plugin \"p\" unavailable".into(),
                }
            ))
        );
        assert_eq!(registry.claim(&full, "nope").await, None);
        assert_eq!(ToolRegistry::builtin().claim(&full, "p__tool").await, None);
    }

    #[test]
    fn truncate_output_stays_within_limit_and_char_boundaries() {
        assert_eq!(truncate_output("short".into(), 10), "short");

        let max = TRUNCATION_SUFFIX.len() + 10;
        let out = truncate_output("é".repeat(100), max);
        assert!(out.len() <= max, "len {} > {max}", out.len());
        assert!(out.ends_with(TRUNCATION_SUFFIX));
        assert!(out.starts_with("ééééé"));

        let ascii = truncate_output("x".repeat(500), max);
        assert_eq!(ascii.len(), max);

        let tiny = truncate_output("x".repeat(500), 5);
        assert!(tiny.len() <= 5);
    }

    fn only_text(result: &ToolResult) -> &str {
        match result.content.as_slice() {
            [ToolContent::Text(text)] => text,
            other => panic!("expected one text block, got {other:?}"),
        }
    }

    #[test]
    fn handler_denied_is_logged_as_denied() {
        let (status, output, error) = classify(Err(ToolError::Denied("nope".into())), 1000);
        assert_eq!(status.as_str(), "denied");
        assert!(output.is_error);
        assert_eq!(only_text(&output), "nope");
        assert_eq!(error.as_deref(), Some("nope"));
    }

    #[test]
    fn handler_errors_map_to_error_status() {
        for e in [
            ToolError::InvalidArgs("a".into()),
            ToolError::NotFound("b".into()),
            ToolError::Limit("c".into()),
            ToolError::Internal(anyhow::anyhow!("boom")),
        ] {
            let (status, output, _) = classify(Err(e), 1000);
            assert_eq!(status.as_str(), "error");
            assert!(output.is_error);
        }
        let (status, output, _) = classify(Err(ToolError::Internal(anyhow::anyhow!("boom"))), 1000);
        assert_eq!(status.as_str(), "error");
        assert_eq!(only_text(&output), "internal error");
    }

    #[test]
    fn ok_text_blocks_are_truncated() {
        let max = TRUNCATION_SUFFIX.len() + 10;
        let result = ToolResult {
            content: vec![
                ToolContent::Text("x".repeat(500)),
                ToolContent::Image {
                    data: "AAAA".into(),
                    mime_type: "image/png".into(),
                },
            ],
            is_error: false,
        };
        let (status, output, error) = classify(Ok(result), max);
        assert_eq!(status.as_str(), "ok");
        assert!(error.is_none());
        match &output.content[0] {
            ToolContent::Text(text) => assert!(text.ends_with(TRUNCATION_SUFFIX)),
            other => panic!("{other:?}"),
        }
        assert!(matches!(&output.content[1], ToolContent::Image { data, .. } if data == "AAAA"));
    }

    #[test]
    fn summarize_args_is_capped() {
        let args = serde_json::json!({ "body": "x".repeat(500) });
        assert_eq!(summarize_args(&args).chars().count(), ARGS_SUMMARY_CHARS);
    }
}
