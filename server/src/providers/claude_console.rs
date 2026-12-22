use crate::mcp::protocol::SERVER_NAME;
use crate::providers::AgentRunResult;
use crate::sessions::opencode_events::extract_result_from_text;
use crate::sessions::{run_registry::RunStreamHandle, LiveMessage};
use coppice_connectors::{gateway_tool, ToolNameStyle};
use serde_json::{json, Value};
use std::sync::Arc;

/// Structured live-console events for Claude Code (rendered like OpenCode session UI).
pub struct ClaudeConsolePublisher {
    contract_published: bool,
    tool_names: ToolNameStyle,
    stream_id: Option<String>,
    streamed_text: String,
    streamed_thinking: String,
    streamed_message: bool,
}

impl ClaudeConsolePublisher {
    pub fn new(tool_names: ToolNameStyle) -> Self {
        Self {
            contract_published: false,
            tool_names,
            stream_id: None,
            streamed_text: String::new(),
            streamed_thinking: String::new(),
            streamed_message: false,
        }
    }

    pub fn handle_stream_json(&mut self, stream: &Arc<RunStreamHandle>, value: &Value) {
        let Some(ty) = value.get("type").and_then(|v| v.as_str()) else {
            return;
        };
        match ty {
            "system" => self.handle_system(stream, value),
            "stream_event" => self.handle_partial(stream, value),
            "assistant" | "user" => self.handle_message(stream, value),
            "result" => {
                stream.flush_console();
                self.handle_result(stream, value);
            }
            _ => {}
        }
    }

    fn handle_partial(&mut self, stream: &Arc<RunStreamHandle>, value: &Value) {
        if value
            .get("parent_tool_use_id")
            .and_then(|v| v.as_str())
            .is_some_and(|id| !id.is_empty())
        {
            return;
        }
        let Some(event) = value.get("event") else {
            return;
        };
        match event.get("type").and_then(|v| v.as_str()) {
            Some("message_start") => {
                stream.flush_console();
                self.streamed_text.clear();
                self.streamed_thinking.clear();
                self.streamed_message = false;
                self.stream_id = value
                    .get("api_message_id")
                    .or_else(|| event.pointer("/message/id"))
                    .and_then(|v| v.as_str())
                    .map(str::to_string);
            }
            Some("content_block_delta") => {
                let delta = event.get("delta");
                match delta.and_then(|d| d.get("type")).and_then(|v| v.as_str()) {
                    Some("text_delta") => {
                        if let Some(text) =
                            delta.and_then(|d| d.get("text")).and_then(|v| v.as_str())
                        {
                            self.streamed_text.push_str(text);
                            self.streamed_message = true;
                            self.publish_stream_text(stream, "text", &self.streamed_text);
                        }
                    }
                    Some("thinking_delta") => {
                        if let Some(text) = delta
                            .and_then(|d| d.get("thinking"))
                            .and_then(|v| v.as_str())
                        {
                            self.streamed_thinking.push_str(text);
                            self.streamed_message = true;
                            self.publish_stream_text(stream, "thinking", &self.streamed_thinking);
                        }
                    }
                    _ => {}
                }
            }
            Some("message_stop") => stream.flush_console(),
            _ => {}
        }
    }

    fn publish_stream_text(&self, stream: &Arc<RunStreamHandle>, kind: &str, text: &str) {
        if text.is_empty() {
            return;
        }
        let id = self.stream_id.as_deref().unwrap_or("claude-stream");
        let event = if kind == "thinking" {
            json!({
                "type": "claude.console.thinking",
                "id": id,
                "text": text,
            })
        } else {
            json!({
                "type": "claude.console.text",
                "id": id,
                "markdown": text,
            })
        };
        stream.publish(LiveMessage::Event { event });
    }

    fn handle_system(&self, stream: &Arc<RunStreamHandle>, value: &Value) {
        if value.get("subtype").and_then(|v| v.as_str()) != Some("init") {
            return;
        }
        let model = value
            .get("model")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown");
        emit(
            stream,
            json!({
                "type": "claude.console.session",
                "model": model,
            }),
        );
    }

    fn handle_message(&mut self, stream: &Arc<RunStreamHandle>, value: &Value) {
        let Some(content) = value
            .get("message")
            .and_then(|m| m.get("content"))
            .and_then(|c| c.as_array())
        else {
            return;
        };
        for block in content {
            let Some(block_ty) = block.get("type").and_then(|t| t.as_str()) else {
                continue;
            };
            match block_ty {
                "text" => {
                    if self.streamed_message && !self.streamed_text.is_empty() {
                        continue;
                    }
                    if let Some(text) = block.get("text").and_then(|v| v.as_str()) {
                        self.publish_text(stream, text);
                    }
                }
                "tool_use" => self.publish_tool_start(stream, block),
                "tool_result" => self.publish_tool_result(stream, block),
                "thinking" => {
                    if self.streamed_message && !self.streamed_thinking.is_empty() {
                        continue;
                    }
                    if let Some(text) = block.get("thinking").and_then(|v| v.as_str()) {
                        if !text.trim().is_empty() {
                            emit(
                                stream,
                                json!({
                                    "type": "claude.console.thinking",
                                    "text": text,
                                }),
                            );
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn handle_result(&mut self, stream: &Arc<RunStreamHandle>, value: &Value) {
        let Some(text) = value.get("result").and_then(|v| v.as_str()) else {
            return;
        };
        if self.streamed_message && !self.streamed_text.is_empty() {
            if let Some(result) = extract_result_from_text(text.trim()) {
                self.publish_result(stream, &result);
            }
            return;
        }
        self.publish_text(stream, text);
    }

    fn publish_text(&mut self, stream: &Arc<RunStreamHandle>, text: &str) {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Some(result) = extract_result_from_text(trimmed) {
            self.publish_result(stream, &result);
            return;
        }
        emit(
            stream,
            json!({
                "type": "claude.console.text",
                "markdown": trimmed,
            }),
        );
    }

    fn publish_result(&mut self, stream: &Arc<RunStreamHandle>, result: &AgentRunResult) {
        if self.contract_published {
            return;
        }
        self.contract_published = true;
        let contract = serde_json::to_value(result).unwrap_or(json!({}));
        emit(
            stream,
            json!({
                "type": "claude.console.result",
                "contract": contract,
            }),
        );
    }

    fn publish_tool_start(&self, stream: &Arc<RunStreamHandle>, block: &Value) {
        let Some(id) = block.get("id").and_then(|v| v.as_str()) else {
            return;
        };
        let Some(name) = block.get("name").and_then(|v| v.as_str()) else {
            return;
        };
        let input = block.get("input").unwrap_or(&Value::Null);
        let (variant, title) = match gateway_tool(self.tool_names, SERVER_NAME, name) {
            Some(tool) => ("action", tool.title(SERVER_NAME)),
            None => tool_title(name, input),
        };
        emit(
            stream,
            json!({
                "type": "claude.console.tool",
                "id": id,
                "variant": variant,
                "status": "running",
                "title": title,
            }),
        );
    }

    fn publish_tool_result(&self, stream: &Arc<RunStreamHandle>, block: &Value) {
        let Some(id) = block
            .get("tool_use_id")
            .and_then(|v| v.as_str())
            .or_else(|| block.get("id").and_then(|v| v.as_str()))
        else {
            return;
        };
        let is_error = block
            .get("is_error")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let output = tool_result_text(block.get("content"));
        emit(
            stream,
            json!({
                "type": "claude.console.tool",
                "id": id,
                "status": if is_error { "error" } else { "completed" },
                "output": output,
            }),
        );
    }
}

fn emit(stream: &Arc<RunStreamHandle>, event: Value) {
    stream.publish(LiveMessage::Event { event });
}

fn tool_title(name: &str, input: &Value) -> (&'static str, String) {
    if name == "Bash" {
        if let Some(command) = input.get("command").and_then(|v| v.as_str()) {
            return ("shell", command.to_string());
        }
    }
    let detail = match name {
        "Read" | "Write" | "Edit" | "MultiEdit" | "Glob" | "Grep" | "NotebookEdit" => input
            .get("file_path")
            .or_else(|| input.get("path"))
            .and_then(|v| v.as_str())
            .map(|p| format!("{name} {p}")),
        "WebSearch" | "WebFetch" => input
            .get("url")
            .or_else(|| input.get("query"))
            .and_then(|v| v.as_str())
            .map(|target| format!("{name} {target}")),
        _ => None,
    };
    ("action", detail.unwrap_or_else(|| name.to_string()))
}

fn tool_result_text(content: Option<&Value>) -> Option<String> {
    let content = content?;
    if let Some(text) = content.as_str() {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return None;
        }
        return Some(trimmed.to_string());
    }
    if let Some(parts) = content.as_array() {
        let mut text = String::new();
        for part in parts {
            if part.get("type").and_then(|t| t.as_str()) == Some("text") {
                if let Some(t) = part.get("text").and_then(|v| v.as_str()) {
                    text.push_str(t);
                }
            }
        }
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return None;
        }
        return Some(trimmed.to_string());
    }
    None
}

#[cfg(test)]
mod tests {
    use crate::domain::Id;

    use super::*;
    use crate::sessions::run_registry::RunStreamRegistry;

    fn publisher() -> ClaudeConsolePublisher {
        ClaudeConsolePublisher::new(coppice_connectors::ToolNameStyle::McpDoubleUnderscore)
    }

    #[test]
    fn publishes_session_and_tool_events() {
        let registry = RunStreamRegistry::new();
        let handle = registry.register(Id::new());
        let mut rx = handle.subscribe();
        let mut publisher = publisher();

        publisher.handle_stream_json(
            &handle,
            &json!({
                "type": "system",
                "subtype": "init",
                "model": "claude-opus-4",
            }),
        );
        publisher.handle_stream_json(
            &handle,
            &json!({
                "type": "assistant",
                "message": {
                    "content": [{
                        "type": "tool_use",
                        "id": "tu_1",
                        "name": "Read",
                        "input": {"file_path": "src/main.rs"}
                    }]
                }
            }),
        );

        let mut events = Vec::new();
        while let Ok(LiveMessage::Event { event }) = rx.try_recv() {
            events.push(event);
        }
        assert_eq!(events.len(), 2);
        assert_eq!(events[0]["type"], "claude.console.session");
        assert_eq!(events[1]["type"], "claude.console.tool");
        assert_eq!(events[1]["title"], "Read src/main.rs");
    }

    fn tool_start_event(name: &str, input: Value) -> Value {
        let registry = RunStreamRegistry::new();
        let handle = registry.register(Id::new());
        let mut rx = handle.subscribe();
        let mut publisher = publisher();
        publisher.handle_stream_json(
            &handle,
            &json!({
                "type": "assistant",
                "message": {"content": [{"type": "tool_use", "id": "tu_1", "name": name, "input": input}]}
            }),
        );
        match rx.try_recv() {
            Ok(LiveMessage::Event { event }) => event,
            _ => panic!("expected a tool event"),
        }
    }

    #[test]
    fn claude_console_titles_gateway_tool() {
        let event = tool_start_event("mcp__coppice__github__create_issue", json!({}));
        assert_eq!(event["title"], "github · create_issue");
        assert_eq!(event["variant"], "action");

        let event = tool_start_event("mcp__coppice__ticket_get", json!({}));
        assert_eq!(event["title"], "coppice · ticket_get");

        let event = tool_start_event("Bash", json!({"command": "ls"}));
        assert_eq!(event["title"], "ls");
        assert_eq!(event["variant"], "shell");
    }

    #[test]
    fn duplicate_result_contract_is_skipped() {
        let registry = RunStreamRegistry::new();
        let handle = registry.register(Id::new());
        let mut rx = handle.subscribe();
        let mut publisher = publisher();
        let contract =
            r#"{"status":"done","summary":"Done.","changedFiles":[],"testsRun":[],"blockers":[]}"#;

        publisher.handle_stream_json(
            &handle,
            &json!({
                "type": "assistant",
                "message": {"content": [{"type": "text", "text": contract}]}
            }),
        );
        publisher.handle_stream_json(&handle, &json!({"type": "result", "result": contract}));

        let mut result_count = 0;
        while let Ok(LiveMessage::Event { event }) = rx.try_recv() {
            if event.get("type").and_then(|v| v.as_str()) == Some("claude.console.result") {
                result_count += 1;
            }
        }
        assert_eq!(result_count, 1);
    }

    #[test]
    fn partial_text_deltas_are_published_as_they_arrive() {
        let registry = RunStreamRegistry::new();
        let handle = registry.register(Id::new());
        let mut publisher = publisher();
        publisher.handle_stream_json(
            &handle,
            &json!({
                "type": "stream_event",
                "api_message_id": "msg_1",
                "event": { "type": "message_start", "message": { "id": "msg_1" } }
            }),
        );
        publisher.handle_stream_json(
            &handle,
            &json!({
                "type": "stream_event",
                "api_message_id": "msg_1",
                "event": {
                    "type": "content_block_delta",
                    "delta": { "type": "text_delta", "text": "Hel" }
                }
            }),
        );
        publisher.handle_stream_json(
            &handle,
            &json!({
                "type": "stream_event",
                "api_message_id": "msg_1",
                "event": {
                    "type": "content_block_delta",
                    "delta": { "type": "text_delta", "text": "lo" }
                }
            }),
        );
        publisher.handle_stream_json(
            &handle,
            &json!({
                "type": "assistant",
                "message": { "content": [{ "type": "text", "text": "Hello" }] }
            }),
        );
        handle.flush_console();
        let texts: Vec<_> = handle
            .buffered_tail()
            .into_iter()
            .filter_map(|message| match message {
                LiveMessage::Event { event }
                    if event.get("type").and_then(|v| v.as_str())
                        == Some("claude.console.text") =>
                {
                    Some(event)
                }
                _ => None,
            })
            .collect();
        assert_eq!(texts.len(), 1);
        assert_eq!(texts[0]["markdown"], "Hello");
    }

    #[test]
    fn result_text_is_skipped_when_the_message_was_already_streamed() {
        let registry = RunStreamRegistry::new();
        let handle = registry.register(Id::new());
        let mut publisher = publisher();
        publisher.handle_stream_json(
            &handle,
            &json!({
                "type": "stream_event",
                "api_message_id": "msg_1",
                "event": { "type": "message_start", "message": { "id": "msg_1" } }
            }),
        );
        publisher.handle_stream_json(
            &handle,
            &json!({
                "type": "stream_event",
                "api_message_id": "msg_1",
                "event": {
                    "type": "content_block_delta",
                    "delta": { "type": "text_delta", "text": "Hello" }
                }
            }),
        );
        publisher.handle_stream_json(&handle, &json!({ "type": "result", "result": "Hello" }));
        handle.flush_console();
        let texts: Vec<_> = handle
            .buffered_tail()
            .into_iter()
            .filter_map(|message| match message {
                LiveMessage::Event { event }
                    if event.get("type").and_then(|v| v.as_str())
                        == Some("claude.console.text") =>
                {
                    Some(event)
                }
                _ => None,
            })
            .collect();
        assert_eq!(texts.len(), 1);
        assert_eq!(texts[0]["markdown"], "Hello");
        assert_eq!(texts[0]["id"], "msg_1");
    }
}
