use super::cli_runner::{
    log_launch, run_cli, run_log_dir, CliError, CliInvocation, LineHandler, LineStep, RunIo,
};
use super::usage::UsageHook;
use super::cli_version;
use super::kilo_console::KiloConsolePublisher;
use super::{
    run_dir, worktree_dir_from_context, AgentProvider, AgentRunInput, AgentRunResult, ProviderError,
};
use crate::mcp::grant::McpAccess;
use crate::mcp::wiring::McpServerSpec;
use crate::services::ticket_attachments;
use crate::sessions::opencode_events::extract_result_from_text;
use crate::sessions::run_registry::RunStreamHandle;
use async_trait::async_trait;
use coppice_config::KiloCodeProviderConfig;
use serde_json::Value;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// Kilo spawns one `kilo run` process per run, so it takes the same shape as
/// its OpenCode ancestor: a config file in the run's artifacts dir, pointed at
/// by a per-process config-path env var, with `{env:…}` token interpolation.
///
/// Unverified against a live CLI — the env var name follows the OpenCode
/// `OPENCODE_CONFIG` convention. See `docs/providers/README.md`.
fn kilo_mcp_setup(access: &McpAccess, run_dir: &Path) -> std::io::Result<Vec<(String, String)>> {
    std::fs::create_dir_all(run_dir)?;
    let path = run_dir.join("kilo-config.json");
    std::fs::write(&path, McpServerSpec::from_access(access).kilo_json())?;
    Ok(vec![(
        "KILO_CONFIG".to_string(),
        path.display().to_string(),
    )])
}

/// Kilo Code CLI connector.
///
/// Kilo is a documented OpenCode fork (`@kilocode/cli`, binary `kilo`). Public
/// docs describe `kilo run --format json` for machine-readable events but do
/// **not** document a stable HTTP/SSE daemon API or confirm OpenCode endpoint
/// compatibility, so this connector uses the subprocess path (like `codex` /
/// `claude-code`) rather than the OpenCode daemon client.
///
/// The exact `--format json` event schema for the installed Kilo version is not
/// verified in CI. Event parsing is therefore defensive: session IDs and
/// assistant text are pulled from the common OpenCode-style shapes plus generic
/// top-level `text` / `content` fields. Result extraction relies on
/// `extract_result_from_text`, which scans the accumulated assistant output for
/// the JSON result contract regardless of the surrounding event envelope.
pub struct KiloCodeProvider {
    config: KiloCodeProviderConfig,
}

impl KiloCodeProvider {
    pub fn new(config: KiloCodeProviderConfig) -> Self {
        Self { config }
    }

    /// Build the `--model` argument. Kilo expects `provider/model` format.
    /// When both are configured, join them. When only `model` is set, pass it
    /// through (allows a fully-qualified `provider/model` string stored in
    /// `model`). When only `model_provider` is set, omit the flag.
    fn model_arg(&self, input: &AgentRunInput) -> Option<String> {
        let model = crate::providers::model_flag::selected_model(input.model.as_deref())?;
        match crate::providers::model_flag::selected_model(input.model_provider.as_deref()) {
            Some(provider) if !model.contains('/') => Some(format!("{provider}/{model}")),
            _ => Some(model.to_string()),
        }
    }

    fn push_model_arg(&self, args: &mut Vec<String>, input: &AgentRunInput) {
        if let Some(model) = self.model_arg(input) {
            args.push("--model".to_string());
            args.push(model);
        }
    }
}

#[async_trait]
impl AgentProvider for KiloCodeProvider {
    fn id(&self) -> &str {
        "kilo-code"
    }

    async fn run(&self, input: AgentRunInput) -> Result<AgentRunResult, ProviderError> {
        let worktree = worktree_dir_from_context(&input.context_path)?;

        let run_timeout = Duration::from_secs(self.config.run_timeout_secs);
        let contract = coppice_connectors::get(coppice_connectors::KILO_CODE)
            .expect("kilo-code descriptor")
            .run_contract;
        let version = cli_version::detect(&self.config.command)
            .await
            .map_err(|err| {
                ProviderError::InvalidFixture(cli_version::version_unavailable(
                    &self.config.command,
                    &err,
                ))
            })?;
        let worktree_arg = worktree.display().to_string();
        // Pinned flags (including `--dir`) come from the descriptor. The prompt
        // is appended after them; model and session stay dynamic.
        let pinned = contract.argv(&coppice_connectors::LaunchSubst {
            read_only: input.read_only_tools,
            plan: crate::domain::workflow::is_read_only_job(&input.job_type),
            worktree: &worktree_arg,
            hostname: "",
            port: "",
            version: Some(version.as_str()),
        });
        let staged = ticket_attachments::load_for_run(
            input.artifacts_dir.as_deref(),
            input.ticket_id.as_deref(),
        );
        let mut args = contract.with_prompt(
            pinned,
            &ticket_attachments::launch_prompt(&input.cli_prompt(), &staged),
        );

        self.push_model_arg(&mut args, &input);

        // Resume a previous Kilo session if we have its id. `kilo run -s <id>`
        // is documented for resuming a specific session.
        if let Some(sid) = &input.resume_session_id {
            if !sid.is_empty() {
                args.push("--session".to_string());
                args.push(sid.clone());
            }
        }

        // Auth is host-managed: the operator runs `kilo` → `/connect` (or
        // `kilo auth login`) wherever the server runs. The child process
        // inherits that environment directly — same model as claude-code and
        // codex. Coppice does not inject or strip credentials.

        let mut env = Vec::new();
        if let Some(access) = &input.mcp {
            let run_dir = run_dir(&input, "kilo-code")?;
            env.extend(kilo_mcp_setup(access, &run_dir)?);
            env.extend(access.env().map(|(k, v)| (k.to_string(), v)));
        }
        if let Some(dir) = ticket_attachments::external_read_dir(&staged) {
            ticket_attachments::apply_external_read_env(
                &mut env,
                "KILO_CONFIG",
                &dir,
                input.artifacts_dir.as_deref(),
                input.run_id.as_deref(),
            )?;
        }

        log_launch(
            &self.config.command,
            &version,
            &args,
            run_log_dir(input.artifacts_dir.as_deref(), input.run_id.as_deref()).as_deref(),
        );
        let invocation = CliInvocation {
            program: self.config.command.clone(),
            args,
            env,
            cwd: if contract.process_cwd_is_worktree {
                worktree
            } else {
                std::env::current_dir().map_err(ProviderError::Io)?
            },
            timeout: run_timeout,
            run_id: input.run_id.clone(),
            artifacts_dir: input.artifacts_dir.clone(),
            ticket_id: input.ticket_id.clone(),
            result_before_exit: contract.result_before_exit,
            result_exit_grace: None,
            stall_limits: None,
            usage: UsageHook::for_connector(&input, coppice_connectors::KILO_CODE, Some(&version)),
        };
        let mut handler = KiloLines {
            stream: input.stream.clone(),
            console: KiloConsolePublisher::new(),
            assistant_text: String::new(),
            saw_error: false,
        };
        let io = RunIo {
            cancel_rx: input.cancel_rx,
            session_created_tx: input.session_created_tx,
            stream: input.stream.clone(),
        };

        let exit = match run_cli(invocation, &mut handler, io).await {
            Ok(exit) => exit,
            Err(CliError::Spawn(e) | CliError::Io(e)) => return Err(ProviderError::Io(e)),
            Err(CliError::Cancelled) => return Err(ProviderError::Cancelled),
            Err(CliError::Stalled {
                reason,
                stderr_tail,
            }) => {
                return Err(super::terminal::stalled("Kilo Code", &reason, &stderr_tail));
            }
            Err(CliError::TimedOut { stderr_tail }) => {
                return Err(ProviderError::InvalidFixture(format!(
                    "kilo-code run timed out after {}s{}",
                    run_timeout.as_secs(),
                    super::terminal::stderr_suffix(&stderr_tail)
                )));
            }
        };

        let resuming = input
            .resume_session_id
            .as_ref()
            .is_some_and(|sid| !sid.is_empty());
        // A resumed Kilo session that is gone shows up as a non-zero exit
        // (`Session not found` on stderr), a JSON `error` event, or no result.
        // The chat worker retries that once without `--session`.
        if !exit.status.success() && !exit.had_terminal_result {
            let detail = format!("kilo-code exited with status {}", exit.status);
            if resuming {
                return Err(ProviderError::ResumeSessionInvalid(with_stderr(
                    detail,
                    &exit.stderr_tail,
                )));
            }
            return Err(ProviderError::InvalidFixture(with_stderr(
                detail,
                &exit.stderr_tail,
            )));
        }

        if let Some(result) = extract_result_from_text(&handler.assistant_text) {
            if !(resuming && handler.saw_error) {
                return Ok(result);
            }
        } else if !resuming {
            let stderr = super::terminal::stderr_suffix(&exit.stderr_tail);
            return super::terminal::result_from_text(
                &handler.assistant_text,
                input.context_profile,
                "Kilo Code",
                || format!("no result contract found in kilo-code output{stderr}"),
            );
        }

        let mut detail = if handler.saw_error {
            "kilo-code resume error event".to_string()
        } else {
            "no result contract found in kilo-code output".to_string()
        };
        detail = with_stderr(detail, &exit.stderr_tail);
        Err(ProviderError::ResumeSessionInvalid(detail))
    }
}

/// Forwards console events and accumulates assistant text. Kilo/OpenCode use
/// `session.idle` / `session.finished` to signal end of turn; stdout EOF is
/// the backstop.
struct KiloLines {
    stream: Option<Arc<RunStreamHandle>>,
    console: KiloConsolePublisher,
    assistant_text: String,
    saw_error: bool,
}

impl LineHandler for KiloLines {
    fn on_json(&mut self, value: &Value) -> LineStep {
        if let Some(stream) = &self.stream {
            if let Some(model) =
                crate::providers::reported_model::reported_model("kilo-code", value)
            {
                stream.note_reported_model(&model);
            }
            self.console.handle_json(stream, value);
        }

        if is_error_event(value) {
            self.saw_error = true;
        }
        if let Some(text) = extract_assistant_text(value) {
            self.assistant_text.push_str(&text);
        }

        LineStep {
            session_id: extract_session_id(value),
            stop: is_terminal_event(value),
        }
    }
}

fn with_stderr(detail: String, stderr_tail: &[String]) -> String {
    let joined = stderr_tail
        .iter()
        .map(|line| line.trim())
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" | ");
    if joined.is_empty() {
        detail
    } else {
        format!("{detail}; stderr: {joined}")
    }
}

fn is_error_event(value: &Value) -> bool {
    matches!(
        value.get("type").and_then(|v| v.as_str()),
        Some("error") | Some("session.error")
    )
}

fn is_terminal_event(value: &Value) -> bool {
    matches!(
        value.get("type").and_then(|v| v.as_str()),
        Some("session.idle") | Some("session.finished")
    )
}

/// Extract a session id from common OpenCode-style event shapes. Defensive:
/// returns the first non-empty id-like field found.
fn extract_session_id(value: &Value) -> Option<String> {
    let candidates = [
        value
            .get("properties")
            .and_then(|p| p.get("sessionID"))
            .and_then(|v| v.as_str()),
        value.get("sessionID").and_then(|v| v.as_str()),
        value.get("session_id").and_then(|v| v.as_str()),
        value
            .get("session")
            .and_then(|s| s.get("id"))
            .and_then(|v| v.as_str()),
        value
            .get("properties")
            .and_then(|p| p.get("session"))
            .and_then(|s| s.get("id"))
            .and_then(|v| v.as_str()),
    ];
    for c in candidates {
        if let Some(s) = c.filter(|s| !s.is_empty()) {
            return Some(s.to_string());
        }
    }
    None
}

/// Extract assistant text from common event shapes. Handles OpenCode-style
/// `session.message` events (assistant role with text parts) and falls back to
/// top-level `text` / `content` fields for simpler envelopes.
pub(crate) fn extract_assistant_text(value: &Value) -> Option<String> {
    let ty = value.get("type").and_then(|v| v.as_str())?;
    if ty == "session.message" {
        let message = value.get("properties")?.get("message")?;
        let role = message
            .get("info")
            .and_then(|i| i.get("role"))
            .or_else(|| message.get("role"))
            .and_then(|r| r.as_str());
        if role != Some("assistant") {
            return None;
        }
        let parts = message.get("parts")?.as_array()?;
        let mut text = String::new();
        for part in parts {
            let part_type = part.get("type").and_then(|t| t.as_str()).unwrap_or("");
            if part_type != "text" && part_type != "reasoning" && part_type != "compaction" {
                continue;
            }
            if let Some(t) = part.get("text").and_then(|v| v.as_str()) {
                text.push_str(t);
            }
        }
        return if text.is_empty() { None } else { Some(text) };
    }
    // Generic fallback: top-level text/content. Tool events don't carry these,
    // so this does not pick up tool output.
    value
        .get("text")
        .and_then(|v| v.as_str())
        .or_else(|| value.get("content").and_then(|v| v.as_str()))
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use crate::domain::Id;

    use super::*;
    use crate::mcp::protocol::SERVER_NAME;
    use std::path::PathBuf;

    fn fixtures_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fixtures/kilo-code")
    }

    #[test]
    fn provider_id() {
        let provider = KiloCodeProvider::new(KiloCodeProviderConfig::default());
        assert_eq!(provider.id(), "kilo-code");
    }

    #[test]
    fn kilo_mcp_setup_writes_run_config_and_points_env_at_it() {
        let access = crate::mcp::grant::McpAccess {
            url: "http://127.0.0.1:5000/mcp".into(),
            token: "super-secret-run-token".into(),
        };
        let tmp = tempfile::tempdir().expect("tempdir");
        let run_dir = tmp.path().join("runs").join("run-1");

        let env = kilo_mcp_setup(&access, &run_dir).expect("setup");
        let path = run_dir.join("kilo-config.json");
        assert_eq!(
            env,
            vec![("KILO_CONFIG".to_string(), path.display().to_string())]
        );

        let raw = std::fs::read_to_string(&path).expect("read kilo-config.json");
        let doc: Value = serde_json::from_str(&raw).expect("parse kilo-config.json");
        let server = &doc["mcp"][SERVER_NAME];
        assert_eq!(server["type"], "remote");
        assert_eq!(server["enabled"], true);
        assert_eq!(server["url"], "http://127.0.0.1:5000/mcp");
        assert_eq!(
            server["headers"]["Authorization"],
            "Bearer {env:COPPICE_MCP_TOKEN}"
        );
        assert!(!raw.contains("super-secret-run-token"));
    }

    #[test]
    fn model_arg_joins_provider_and_model() {
        let provider = KiloCodeProvider::new(KiloCodeProviderConfig::default());
        let input = AgentRunInput {
            agent_id: "a".into(),
            agent_key: "a".into(),
            agent_role: "Backend Engineer".into(),
            job_type: "work_on_ticket".into(),
            ticket_id: None,
            ticket_status: None,
            context_profile: crate::domain::context_profile::ContextProfile::Full,
            context_path: "/tmp/.agent/context.md".into(),
            run_id: None,
            chat_session_id: None,
            artifacts_dir: None,
            stream: None,
            cancel_rx: None,
            model_provider: Some("anthropic".into()),
            model: Some("claude-sonnet-4-20250514".into()),
            thinking_level: None,
            session_created_tx: None,
            resume_context: None,
            resume_session_id: None,
            read_only_tools: false,
            mcp: None,
            launch_prompt: None,
        };
        assert_eq!(
            provider.model_arg(&input).as_deref(),
            Some("anthropic/claude-sonnet-4-20250514")
        );
    }

    #[test]
    fn kilo_catalog_id_is_the_model_flag() {
        let provider = KiloCodeProvider::new(KiloCodeProviderConfig::default());
        let input = AgentRunInput {
            agent_id: "a".into(),
            agent_key: "a".into(),
            agent_role: "Backend Engineer".into(),
            job_type: "work_on_ticket".into(),
            ticket_id: None,
            ticket_status: None,
            context_profile: crate::domain::context_profile::ContextProfile::Full,
            context_path: "/tmp/.agent/context.md".into(),
            run_id: None,
            chat_session_id: None,
            artifacts_dir: None,
            stream: None,
            cancel_rx: None,
            model_provider: Some("anthropic".into()),
            model: Some("anthropic/claude-sonnet-4-20250514".into()),
            thinking_level: None,
            session_created_tx: None,
            resume_context: None,
            resume_session_id: None,
            read_only_tools: false,
            mcp: None,
            launch_prompt: None,
        };
        assert_eq!(
            provider.model_arg(&input).as_deref(),
            Some("anthropic/claude-sonnet-4-20250514")
        );
        let tilde = AgentRunInput {
            model_provider: Some("~openai".into()),
            model: Some("~openai/gpt-4o".into()),
            thinking_level: None,
            ..input
        };
        assert_eq!(
            provider.model_arg(&tilde).as_deref(),
            Some("~openai/gpt-4o")
        );
    }

    #[test]
    fn model_arg_passes_through_qualified_model() {
        let provider = KiloCodeProvider::new(KiloCodeProviderConfig::default());
        let input = AgentRunInput {
            agent_id: "a".into(),
            agent_key: "a".into(),
            agent_role: "Backend Engineer".into(),
            job_type: "work_on_ticket".into(),
            ticket_id: None,
            ticket_status: None,
            context_profile: crate::domain::context_profile::ContextProfile::Full,
            context_path: "/tmp/.agent/context.md".into(),
            run_id: None,
            chat_session_id: None,
            artifacts_dir: None,
            stream: None,
            cancel_rx: None,
            model_provider: Some("anthropic".into()),
            model: Some("anthropic/claude-sonnet-4-20250514".into()),
            thinking_level: None,
            session_created_tx: None,
            resume_context: None,
            resume_session_id: None,
            read_only_tools: false,
            mcp: None,
            launch_prompt: None,
        };
        assert_eq!(
            provider.model_arg(&input).as_deref(),
            Some("anthropic/claude-sonnet-4-20250514")
        );
    }

    #[test]
    fn model_arg_none_when_only_provider() {
        let provider = KiloCodeProvider::new(KiloCodeProviderConfig::default());
        let input = AgentRunInput {
            agent_id: "a".into(),
            agent_key: "a".into(),
            agent_role: "Backend Engineer".into(),
            job_type: "work_on_ticket".into(),
            ticket_id: None,
            ticket_status: None,
            context_profile: crate::domain::context_profile::ContextProfile::Full,
            context_path: "/tmp/.agent/context.md".into(),
            run_id: None,
            chat_session_id: None,
            artifacts_dir: None,
            stream: None,
            cancel_rx: None,
            model_provider: Some("anthropic".into()),
            model: None,
            thinking_level: None,
            session_created_tx: None,
            resume_context: None,
            resume_session_id: None,
            read_only_tools: false,
            mcp: None,
            launch_prompt: None,
        };
        assert!(provider.model_arg(&input).is_none());
    }

    #[test]
    fn blank_model_omits_model_flag_from_launched_command() {
        let provider = KiloCodeProvider::new(KiloCodeProviderConfig::default());
        let contract = coppice_connectors::get(coppice_connectors::KILO_CODE)
            .expect("kilo descriptor")
            .run_contract;
        let base = contract.with_prompt(
            contract.argv(&coppice_connectors::LaunchSubst {
                read_only: false,
                plan: false,
                worktree: "/tmp/wt",
                hostname: "",
                port: "",
                version: None,
            }),
            "prompt",
        );
        for model in [None, Some(String::new()), Some("   ".into())] {
            let input = AgentRunInput {
                model_provider: Some("anthropic".into()),
                model,
                ..blank_kilo_input()
            };
            let mut args = base.clone();
            provider.push_model_arg(&mut args, &input);
            assert!(
                args.iter().all(|arg| arg != "--model" && arg != "-m"),
                "model {:?} launched {args:?}",
                input.model
            );
        }
    }

    fn blank_kilo_input() -> AgentRunInput {
        AgentRunInput {
            agent_id: "a".into(),
            agent_key: "a".into(),
            agent_role: "Backend Engineer".into(),
            job_type: "work_on_ticket".into(),
            ticket_id: None,
            ticket_status: None,
            context_profile: crate::domain::context_profile::ContextProfile::Full,
            context_path: "/tmp/.agent/context.md".into(),
            run_id: None,
            chat_session_id: None,
            artifacts_dir: None,
            stream: None,
            cancel_rx: None,
            model_provider: None,
            model: None,
            thinking_level: None,
            session_created_tx: None,
            resume_context: None,
            resume_session_id: None,
            read_only_tools: false,
            mcp: None,
        launch_prompt: None,
        }
    }

    #[test]
    fn extract_session_id_from_properties() {
        let event = serde_json::json!({
            "type": "session.updated",
            "properties": {"sessionID": "kilo_sess_123"}
        });
        assert_eq!(extract_session_id(&event).as_deref(), Some("kilo_sess_123"));
    }

    #[test]
    fn extract_session_id_from_nested_session() {
        let event = serde_json::json!({
            "type": "session.idle",
            "properties": {"session": {"id": "kilo_sess_456"}}
        });
        assert_eq!(extract_session_id(&event).as_deref(), Some("kilo_sess_456"));
    }

    #[test]
    fn extract_assistant_text_from_session_message() {
        let event = serde_json::json!({
            "type": "session.message",
            "properties": {
                "message": {
                    "info": {"role": "assistant"},
                    "parts": [
                        {"type": "text", "text": "Reading .agent/context.md..."},
                        {"type": "text", "text": "Implementing..."}
                    ]
                }
            }
        });
        let text = extract_assistant_text(&event).expect("assistant text");
        assert!(text.contains("Reading .agent/context.md"));
        assert!(text.contains("Implementing"));
    }

    #[test]
    fn extract_assistant_text_ignores_user_message() {
        let event = serde_json::json!({
            "type": "session.message",
            "properties": {
                "message": {
                    "info": {"role": "user"},
                    "parts": [{"type": "text", "text": "go"}]
                }
            }
        });
        assert!(extract_assistant_text(&event).is_none());
    }

    #[test]
    fn extract_result_from_stream_json_done_fixture() {
        let raw =
            std::fs::read_to_string(fixtures_root().join("done.jsonl")).expect("read done.jsonl");
        let mut assistant_text = String::new();
        for line in raw.lines() {
            let Ok(value) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            if let Some(text) = extract_assistant_text(&value) {
                assistant_text.push_str(&text);
            }
        }
        let result = extract_result_from_text(&assistant_text).expect("extract result");
        match result {
            AgentRunResult::Done { summary, .. } => {
                assert_eq!(summary, "Kilo feature implementation complete.");
            }
            _ => panic!("expected done"),
        }
    }

    #[test]
    fn extract_result_from_stream_json_blocked_fixture() {
        let raw = std::fs::read_to_string(fixtures_root().join("blocked.jsonl"))
            .expect("read blocked.jsonl");
        let mut assistant_text = String::new();
        for line in raw.lines() {
            let Ok(value) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            if let Some(text) = extract_assistant_text(&value) {
                assistant_text.push_str(&text);
            }
        }
        let result = extract_result_from_text(&assistant_text).expect("extract result");
        match result {
            AgentRunResult::Blocked { blocker_type, .. } => {
                assert_eq!(blocker_type, "missing_capability");
            }
            _ => panic!("expected blocked"),
        }
    }

    #[test]
    fn session_id_extracted_from_fixture() {
        let raw =
            std::fs::read_to_string(fixtures_root().join("done.jsonl")).expect("read done.jsonl");
        let mut captured_id = None::<String>;
        for line in raw.lines() {
            let Ok(value) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            if let Some(sid) = extract_session_id(&value) {
                captured_id = Some(sid);
                break;
            }
        }
        assert_eq!(captured_id.as_deref(), Some("kilo_sess_abc123"));
    }

    fn collect_console_events(messages: &[crate::sessions::LiveMessage]) -> Vec<serde_json::Value> {
        messages
            .iter()
            .filter_map(|msg| match msg {
                crate::sessions::LiveMessage::Event { event } => Some(event.clone()),
                _ => None,
            })
            .collect()
    }

    fn publish_fixture_lines(
        handle: &std::sync::Arc<crate::sessions::run_registry::RunStreamHandle>,
        raw: &str,
    ) {
        let mut console = KiloConsolePublisher::new();
        for line in raw.lines() {
            let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else {
                continue;
            };
            console.handle_json(handle, &value);
        }
    }

    #[test]
    fn streaming_pipeline_publishes_console_events() {
        use crate::sessions::run_registry::RunStreamRegistry;

        let raw =
            std::fs::read_to_string(fixtures_root().join("done.jsonl")).expect("read done.jsonl");

        let registry = RunStreamRegistry::new();
        let handle = registry.register(Id::new());

        publish_fixture_lines(&handle, &raw);

        let events = collect_console_events(&handle.buffered_tail());
        assert_eq!(events.len(), 2, "assistant text + result");
        assert_eq!(events[0]["type"], "kilo.console.text");
        assert!(events[0]["markdown"]
            .as_str()
            .unwrap()
            .contains("Reading .agent/context.md"));
        assert_eq!(events[1]["type"], "kilo.console.result");
        assert_eq!(
            events[1]["contract"]["summary"],
            "Kilo feature implementation complete."
        );
    }

    #[test]
    fn streaming_pipeline_blocked_fixture_publishes_console_events() {
        use crate::sessions::run_registry::RunStreamRegistry;

        let raw = std::fs::read_to_string(fixtures_root().join("blocked.jsonl"))
            .expect("read blocked.jsonl");

        let registry = RunStreamRegistry::new();
        let handle = registry.register(Id::new());

        publish_fixture_lines(&handle, &raw);

        let events = collect_console_events(&handle.buffered_tail());
        assert_eq!(events.len(), 2, "assistant text + blocked result");
        assert_eq!(events.last().unwrap()["contract"]["status"], "blocked");
    }
}
