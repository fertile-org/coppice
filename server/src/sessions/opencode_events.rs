use crate::providers::AgentRunResult;
use crate::sessions::session_snapshot::SessionSnapshot;
use crate::sessions::TerminalFrame;
use time::OffsetDateTime;

const COPPICE_RUN_PROMPT: &str = "Read .agent/context.md and complete the task described there. When finished, call the coppice result_submit tool with your result.";

const COPPICE_PLAN_RUN_PROMPT: &str = "Open `.agent/context.md`. Follow **Must do** (step 3 is mandatory). Do not end the run until `result_submit` succeeds with the plan in `summary`.";

pub fn coppice_run_prompt() -> &'static str {
    COPPICE_RUN_PROMPT
}

pub fn coppice_run_prompt_for(job_type: &str) -> &'static str {
    if job_type == crate::domain::workflow::JOB_TYPE_PLAN_TICKET {
        COPPICE_PLAN_RUN_PROMPT
    } else {
        COPPICE_RUN_PROMPT
    }
}

/// Chat prompt: the human text is in the prompt, so the agent can answer
/// without first opening `.agent/context.md`. Ticket drafts still go through
/// `result_submit`.
pub fn chat_launch_prompt(user_text: &str, resumed: bool) -> String {
    let heading = if resumed {
        "Latest human message"
    } else {
        "Conversation"
    };
    format!(
        "{heading}: {user_text} Reply to the human in this Coppice chat. Answer an ordinary message in plain text. Use Coppice tools when you need ticket details, knowledge, or skills. If the human asked you to draft a ticket, propose knowledge, propose a plugin action, or ask structured questions, read `.agent/context.md` and finish with `result_submit`."
    )
}

pub fn session_status_from_sse(event: &serde_json::Value, session_id: &str) -> Option<String> {
    if event.get("type")?.as_str()? != "session.status" {
        return None;
    }
    let props = event.get("properties")?;
    if props.get("sessionID")?.as_str()? != session_id {
        return None;
    }
    props
        .get("status")?
        .get("type")?
        .as_str()
        .map(str::to_string)
}

fn message_role(msg: &serde_json::Value) -> Option<&str> {
    msg.get("info")
        .and_then(|info| info.get("role"))
        .or_else(|| msg.get("role"))
        .and_then(|role| role.as_str())
}

pub fn extract_result_from_messages(messages: &[serde_json::Value]) -> Option<AgentRunResult> {
    for msg in messages.iter().rev() {
        if message_role(msg) != Some("assistant") {
            continue;
        }
        let parts = msg.get("parts")?.as_array()?;
        for part in parts.iter().rev() {
            let part_type = part.get("type")?.as_str()?;
            if part_type != "text" && part_type != "reasoning" && part_type != "compaction" {
                continue;
            }
            let text = part.get("text")?.as_str()?;
            if let Some(result) = extract_result_from_text(text) {
                if !looks_like_template_contract(&result) {
                    return Some(result);
                }
            }
        }
    }
    None
}

pub fn extract_result_from_snapshot(snapshot: &SessionSnapshot) -> Option<AgentRunResult> {
    extract_result_from_messages(&snapshot.messages_for_extraction())
}

/// Detect placeholder text copied from `.agent/context.md`, not real agent output.
fn looks_like_template_contract(result: &AgentRunResult) -> bool {
    match result {
        AgentRunResult::Done {
            summary,
            changed_files,
            tests_run,
            assign_to,
            updated_description,
            acceptance_criteria,
            mention_agents,
            agent_requests,
            split_tickets,
            ..
        } => {
            if field_looks_like_template(summary) {
                return true;
            }
            if changed_files.iter().any(|p| field_looks_like_template(p)) {
                return true;
            }
            if tests_run.iter().any(|t| field_looks_like_template(t)) {
                return true;
            }
            if assign_to.as_deref().is_some_and(field_looks_like_template) {
                return true;
            }
            if updated_description
                .as_deref()
                .is_some_and(field_looks_like_template)
            {
                return true;
            }
            if acceptance_criteria
                .as_deref()
                .is_some_and(field_looks_like_template)
            {
                return true;
            }
            for split in split_tickets {
                if field_looks_like_template(&split.title)
                    || field_looks_like_template(&split.description)
                {
                    return true;
                }
                if split
                    .acceptance_criteria
                    .as_deref()
                    .is_some_and(field_looks_like_template)
                {
                    return true;
                }
                if split
                    .assign_to
                    .as_deref()
                    .is_some_and(field_looks_like_template)
                {
                    return true;
                }
            }
            mention_agents.iter().any(|m| field_looks_like_template(m))
                || agent_requests.iter().any(|request| {
                    field_looks_like_template(&request.agent_key)
                        || field_looks_like_template(&request.intent)
                        || field_looks_like_template(&request.request)
                })
        }
        AgentRunResult::Blocked {
            summary,
            blocker_type,
            mention_agents,
            ..
        } => {
            if field_looks_like_template(summary) || field_looks_like_template(blocker_type) {
                return true;
            }
            mention_agents.iter().any(|m| field_looks_like_template(m))
        }
        AgentRunResult::Continued {
            summary,
            progress_note,
            changed_files,
            tests_run,
            blockers,
        } => {
            if field_looks_like_template(summary) {
                return true;
            }
            if progress_note
                .as_deref()
                .is_some_and(field_looks_like_template)
            {
                return true;
            }
            if changed_files.iter().any(|p| field_looks_like_template(p)) {
                return true;
            }
            if tests_run.iter().any(|t| field_looks_like_template(t)) {
                return true;
            }
            blockers.iter().any(|b| field_looks_like_template(b))
        }
    }
}

fn field_looks_like_template(value: &str) -> bool {
    const MARKERS: &[&str] = &[
        "<markdown summary",
        "<optional full ticket description",
        "<optional acceptance criteria",
        "<paths changed>",
        "<paths>",
        "<commands run>",
        "<agent key",
        "<missing_capability",
        "<why you are blocked>",
    ];
    MARKERS.iter().any(|marker| value.contains(marker))
}

pub fn event_line_to_frame(seq: u64, line: &str) -> Option<TerminalFrame> {
    let value: serde_json::Value = serde_json::from_str(line).ok()?;
    let text = value
        .get("text")
        .or_else(|| value.get("content"))
        .and_then(|v| v.as_str())?;
    Some(TerminalFrame {
        seq,
        data: format!("{text}\n").into_bytes(),
        ts: OffsetDateTime::now_utc(),
    })
}

pub fn extract_result_from_events(lines: &[String]) -> Option<AgentRunResult> {
    for line in lines.iter().rev() {
        if let Ok(result) = serde_json::from_str::<AgentRunResult>(line) {
            if !looks_like_template_contract(&result) {
                return Some(result);
            }
        }
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(line) {
            let text = value
                .get("text")
                .or_else(|| value.get("content"))
                .and_then(|v| v.as_str());
            if let Some(text) = text {
                if let Some(result) = extract_result_from_text(text) {
                    return Some(result);
                }
            }
        }
    }
    None
}

fn try_parse_contract(text: &str) -> Option<AgentRunResult> {
    let result = serde_json::from_str::<AgentRunResult>(text.trim()).ok()?;
    if looks_like_template_contract(&result) {
        None
    } else {
        Some(result)
    }
}

fn extract_json_objects_from_text(text: &str) -> Vec<AgentRunResult> {
    let mut candidates = Vec::new();
    let mut depth = 0usize;
    let mut start: Option<usize> = None;
    let bytes = text.as_bytes();

    for (i, &byte) in bytes.iter().enumerate() {
        if byte == b'{' {
            if depth == 0 {
                start = Some(i);
            }
            depth += 1;
        } else if byte == b'}' {
            if depth == 0 {
                continue;
            }
            depth -= 1;
            if depth == 0 {
                if let Some(s) = start {
                    if let Some(result) = try_parse_contract(&text[s..=i]) {
                        candidates.push(result);
                    }
                }
                start = None;
            }
        }
    }

    candidates
}

pub fn extract_result_from_text(text: &str) -> Option<AgentRunResult> {
    if let Some(result) = try_parse_contract(text) {
        return Some(result);
    }

    let concatenated = extract_json_objects_from_text(text);
    if let Some(result) = concatenated.into_iter().last() {
        return Some(result);
    }

    let mut search_from = 0;
    while let Some(start) = text[search_from..].find("```json") {
        let abs_start = search_from + start + 7;
        let after = &text[abs_start..];
        if let Some(end) = after.find("```") {
            let json_str = after[..end].trim();
            if let Some(result) = try_parse_contract(json_str) {
                return Some(result);
            }
            search_from = abs_start + end + 3;
        } else {
            break;
        }
    }

    for line in text.lines().rev() {
        let line = line.trim();
        if line.starts_with('{') {
            if let Some(result) = try_parse_contract(line) {
                return Some(result);
            }
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::workflow::JOB_TYPE_PLAN_TICKET;
    use crate::sessions::session_snapshot::SessionSnapshot;
    use std::path::PathBuf;

    fn fixtures_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fixtures/opencode-events")
    }

    #[test]
    fn plan_runs_get_a_shorter_launch_prompt() {
        let plan = coppice_run_prompt_for(JOB_TYPE_PLAN_TICKET);
        assert!(plan.contains("Must do"));
        assert!(plan.contains("result_submit"));
        assert_ne!(plan, coppice_run_prompt());
    }

    #[test]
    fn chat_launch_prompt_includes_the_human_message() {
        let prompt = chat_launch_prompt("Can we ship Friday?", true);
        assert!(prompt.contains("Can we ship Friday?"));
        assert!(prompt.contains("plain text"));
        assert!(prompt.contains("result_submit"));
        assert!(!prompt.contains('\n'));
        assert!(!prompt.contains("Read .agent/context.md and complete the task"));
    }

    #[test]
    fn event_line_to_frame_extracts_text_field() {
        let line = r#"{"type":"text","text":"Starting agent..."}"#;
        let frame = event_line_to_frame(0, line).expect("frame");
        assert_eq!(frame.seq, 0);
        assert_eq!(String::from_utf8_lossy(&frame.data), "Starting agent...\n");
    }

    #[test]
    fn event_line_to_frame_extracts_content_field() {
        let line = r#"{"type":"message","content":"Reading context.md"}"#;
        let frame = event_line_to_frame(1, line).expect("frame");
        assert_eq!(String::from_utf8_lossy(&frame.data), "Reading context.md\n");
    }

    #[test]
    fn event_line_to_frame_ignores_non_display_lines() {
        assert!(event_line_to_frame(0, r#"{"type":"tool","name":"read"}"#).is_none());
        assert!(event_line_to_frame(0, "not json").is_none());
    }

    #[test]
    fn extract_result_from_direct_json_line() {
        let lines = vec![
            r#"{"type":"text","text":"working"}"#.into(),
            r#"{"status":"done","summary":"All good.","changedFiles":[],"testsRun":[],"nextStatus":"In Review","mentionAgents":[],"blockers":[]}"#.into(),
        ];
        let result = extract_result_from_events(&lines).expect("result");
        match result {
            AgentRunResult::Done { summary, .. } => assert_eq!(summary, "All good."),
            _ => panic!("expected done"),
        }
    }

    #[test]
    fn extract_result_from_json_codeblock() {
        let contract = r#"{"status":"done","summary":"From code block.","changedFiles":[],"testsRun":[],"nextStatus":"In Review","mentionAgents":[],"blockers":[]}"#;
        let text = format!("```json\n{contract}\n```");
        let line = serde_json::json!({
            "type": "text",
            "text": text,
        })
        .to_string();
        let lines = vec![line];
        let result = extract_result_from_events(&lines).expect("result");
        match result {
            AgentRunResult::Done { summary, .. } => assert_eq!(summary, "From code block."),
            _ => panic!("expected done"),
        }
    }

    #[test]
    fn extract_result_from_concatenated_duplicate_json() {
        let minimal = r#"{"status":"done","summary":"Done once.","nextStatus":"Done"}"#;
        let text = format!("{minimal}{minimal}{minimal}");
        let messages = vec![serde_json::json!({
            "info": { "role": "assistant" },
            "parts": [{ "type": "text", "text": text }]
        })];
        let result = extract_result_from_messages(&messages).expect("concatenated json");
        match result {
            AgentRunResult::Done { summary, .. } => assert_eq!(summary, "Done once."),
            _ => panic!("expected done"),
        }
    }

    #[test]
    fn extract_result_from_minimal_done_json() {
        let minimal = r#"{"status":"done","summary":"Test complete.","nextStatus":"In Review"}"#;
        let messages = vec![serde_json::json!({
            "info": { "role": "assistant" },
            "parts": [{ "type": "text", "text": minimal }]
        })];
        let result = extract_result_from_messages(&messages).expect("minimal done should parse");
        match result {
            AgentRunResult::Done {
                summary,
                next_status,
                changed_files,
                tests_run,
                mention_agents,
                blockers,
                ..
            } => {
                assert_eq!(summary, "Test complete.");
                assert_eq!(next_status.as_deref(), Some("In Review"));
                assert!(changed_files.is_empty());
                assert!(tests_run.is_empty());
                assert!(mention_agents.is_empty());
                assert!(blockers.is_empty());
            }
            _ => panic!("expected done"),
        }
    }

    #[test]
    fn extract_result_from_messages_skips_template_codeblock() {
        let template = r#"{"status":"done","summary":"<markdown summary>","changedFiles":["<paths>"],"testsRun":[],"nextStatus":"In Review","mentionAgents":[],"blockers":[]}"#;
        let real = r#"{"status":"done","summary":"Research complete.","changedFiles":[],"testsRun":[],"nextStatus":"In Review","mentionAgents":[],"blockers":[]}"#;
        let messages = vec![serde_json::json!({
            "info": { "role": "assistant" },
            "parts": [{
                "type": "text",
                "text": format!("Templates:\n```json\n{template}\n```\n\nResult:\n{real}")
            }]
        })];
        let result = extract_result_from_messages(&messages).expect("result");
        match result {
            AgentRunResult::Done { summary, .. } => assert_eq!(summary, "Research complete."),
            _ => panic!("expected done"),
        }
    }

    #[test]
    fn session_status_from_sse_detects_idle() {
        let event = serde_json::json!({
            "type": "session.status",
            "properties": {
                "sessionID": "ses_test",
                "status": { "type": "idle" }
            }
        });
        assert_eq!(
            session_status_from_sse(&event, "ses_test"),
            Some("idle".into())
        );
    }

    #[test]
    fn extract_result_from_snapshot_helper() {
        let mut snap = SessionSnapshot::empty("ses_1");
        snap.messages.push(serde_json::json!({
            "id": "msg_1",
            "info": { "role": "assistant", "id": "msg_1" }
        }));
        snap.parts.insert(
            "msg_1".into(),
            vec![serde_json::json!({
                "type": "text",
                "text": r#"{"status":"done","summary":"Snap.","nextStatus":"In Review"}"#
            })],
        );
        let result = extract_result_from_snapshot(&snap).expect("snapshot extract");
        match result {
            AgentRunResult::Done { summary, .. } => assert_eq!(summary, "Snap."),
            _ => panic!("expected done"),
        }
    }

    #[test]
    fn extract_result_accepts_summary_with_angle_bracket_field_names() {
        let contract = r#"{"status":"done","summary":"Wire `ConnectorRegistry::get(<id>)` and spawn `<command>` at `<path>`.","changedFiles":[],"testsRun":[],"assignTo":"backend_engineer","mentionAgents":[],"blockers":[]}"#;
        let text = format!("Analysis complete.\n\n```json\n{contract}\n```");
        let messages = vec![serde_json::json!({
            "info": { "role": "assistant" },
            "parts": [{ "type": "text", "text": text }]
        })];
        let result = extract_result_from_messages(&messages).expect("real summary with <id> etc");
        match result {
            AgentRunResult::Done { assign_to, .. } => {
                assert_eq!(assign_to.as_deref(), Some("backend_engineer"));
            }
            _ => panic!("expected done"),
        }
    }

    #[test]
    fn extract_result_from_reasoning_part() {
        let minimal =
            r#"{"status":"done","summary":"Done from reasoning.","nextStatus":"In Review"}"#;
        let messages = vec![serde_json::json!({
            "info": { "role": "assistant" },
            "parts": [{ "type": "reasoning", "text": minimal }]
        })];
        let result = extract_result_from_messages(&messages).expect("reasoning part");
        match result {
            AgentRunResult::Done { summary, .. } => assert_eq!(summary, "Done from reasoning."),
            _ => panic!("expected done"),
        }
    }

    #[test]
    fn extract_result_after_compaction_part_in_messages() {
        let messages = vec![serde_json::json!({
            "info": { "role": "assistant" },
            "parts": [
                { "type": "compaction", "text": "Summary of prior work…", "auto": true },
                { "type": "text", "text": r#"{"status":"done","summary":"Done after compact.","nextStatus":"In Review"}"# }
            ]
        })];
        let result = extract_result_from_messages(&messages).expect("extract after compaction");
        match result {
            AgentRunResult::Done { summary, .. } => assert_eq!(summary, "Done after compact."),
            _ => panic!("expected done"),
        }
    }

    #[test]
    fn extract_result_from_compaction_fallback_layout() {
        let messages = vec![serde_json::json!({
            "info": { "role": "assistant" },
            "parts": [
                { "type": "compaction", "text": r#"{"status":"done","summary":"From compaction.","nextStatus":"In Review"}"#, "auto": true },
                { "type": "text", "text": "Implementation complete." }
            ]
        })];
        let result = extract_result_from_messages(&messages).expect("compaction fallback");
        match result {
            AgentRunResult::Done { summary, .. } => assert_eq!(summary, "From compaction."),
            _ => panic!("expected done"),
        }
    }

    #[test]
    fn compacted_done_jsonl_fixture_extracts_result_from_messages() {
        let path = fixtures_root().join("compacted-done.jsonl");
        let raw = std::fs::read_to_string(path).expect("read compacted-done.jsonl");
        let message: serde_json::Value =
            serde_json::from_str(raw.lines().next().expect("one line")).expect("parse message");
        let messages = vec![message];
        let result = extract_result_from_messages(&messages).expect("result from compacted-done");
        match result {
            AgentRunResult::Done { summary, .. } => {
                assert_eq!(summary, "Done after compact.");
            }
            _ => panic!("expected done"),
        }
    }

    #[test]
    fn sample_jsonl_fixture_parses_frames_and_result() {
        let path = fixtures_root().join("sample.jsonl");
        let raw = std::fs::read_to_string(path).expect("read sample.jsonl");
        let lines: Vec<String> = raw.lines().map(str::to_string).collect();
        assert!(lines.len() >= 3);

        let mut frame_count = 0;
        for (i, line) in lines.iter().enumerate() {
            if event_line_to_frame(i as u64, line).is_some() {
                frame_count += 1;
            }
        }
        assert!(frame_count >= 2);

        let result = extract_result_from_events(&lines).expect("result from sample");
        match result {
            AgentRunResult::Done { summary, .. } => {
                assert_eq!(summary, "OpenCode run complete.");
            }
            _ => panic!("expected done"),
        }
    }
}
