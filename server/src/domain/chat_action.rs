use crate::domain::Id;
use crate::domain::knowledge::{scope_from_str, type_from_str};
use serde::{Deserialize, Serialize};
use serde_json::Value;
/// Child ticket draft nested under one `create_ticket` chat action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatTicketChild {
    pub title: String,
    #[serde(default)]
    pub description: String,
}

/// Compact server-validated chat actions (distinct from ticket result contract).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ChatAction {
    CreateTicket {
        title: String,
        #[serde(default)]
        description: String,
        #[serde(default, rename = "repoId")]
        repo_id: Option<Id>,
        #[serde(default, rename = "boardId")]
        board_id: Option<Id>,
        /// Nested Backlog children created with the parent on accept (max [`MAX_CHAT_CHILDREN`]).
        #[serde(default)]
        children: Vec<ChatTicketChild>,
        /// Published design set on this chat session to copy onto the parent ticket.
        #[serde(default, rename = "designSetId")]
        design_set_id: Option<Id>,
    },
    CreateKnowledge {
        title: String,
        content: String,
        #[serde(default = "default_knowledge_type", rename = "knowledgeType")]
        knowledge_type: String,
        #[serde(default = "default_scope")]
        scope: String,
        #[serde(default, rename = "boardId")]
        board_id: Option<Id>,
    },
    /// Propose a non-read-only plugin tool; nothing runs until the human approves.
    CallTool {
        plugin: String,
        tool: String,
        #[serde(default)]
        args: Value,
        summary: String,
    },
}

fn default_knowledge_type() -> String {
    "coding_convention".into()
}

fn default_scope() -> String {
    "board".into()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatActionResultMeta {
    pub action: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ticket_id: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub knowledge_item_id: Option<Id>,
}

/// Most proposals one chat turn may carry.
pub const MAX_CHAT_ACTIONS: usize = 5;

/// Most child tickets one `create_ticket` proposal may carry.
pub const MAX_CHAT_CHILDREN: usize = 8;

/// `knowledgeType` values a `create_knowledge` proposal may use.
pub const KNOWLEDGE_TYPES: &[&str] = &[
    "coding_convention",
    "architecture_rule",
    "bug_pattern",
    "test_command",
    "review_feedback",
    "dependency_note",
    "api_contract",
    "workflow_rule",
    "human_preference",
    "operational_runbook",
    "security_rule",
    "performance_note",
];

/// `scope` values a `create_knowledge` proposal may use.
pub const KNOWLEDGE_SCOPES: &[&str] = &["workspace", "board", "agent"];

/// Parse and validate the `actions` array of a chat-turn result.
pub fn parse_chat_actions(actions: &serde_json::Value) -> Result<Vec<ChatAction>, String> {
    let Some(arr) = actions.as_array() else {
        return Err("actions must be an array".into());
    };
    if arr.len() > MAX_CHAT_ACTIONS {
        return Err(format!(
            "actions allows at most {MAX_CHAT_ACTIONS} per turn"
        ));
    }
    let mut out = Vec::with_capacity(arr.len());
    for (i, item) in arr.iter().enumerate() {
        let action: ChatAction = serde_json::from_value(item.clone()).map_err(|err| {
            format!("invalid chat action at index {i}: {err} (unknown or malformed action type)")
        })?;
        match &action {
            ChatAction::CreateTicket { title, .. } if title.trim().is_empty() => {
                return Err(format!("create_ticket at index {i}: title is required"));
            }
            ChatAction::CreateTicket { children, .. } if children.len() > MAX_CHAT_CHILDREN => {
                return Err(format!(
                    "create_ticket at index {i}: children allows at most {MAX_CHAT_CHILDREN}"
                ));
            }
            ChatAction::CreateTicket { children, .. } => {
                for (j, child) in children.iter().enumerate() {
                    if child.title.trim().is_empty() {
                        return Err(format!(
                            "create_ticket at index {i}: children[{j}].title is required"
                        ));
                    }
                }
            }
            ChatAction::CreateKnowledge { title, content, .. }
                if title.trim().is_empty() || content.trim().is_empty() =>
            {
                return Err(format!(
                    "create_knowledge at index {i}: title and content are required"
                ));
            }
            ChatAction::CreateKnowledge { knowledge_type, .. }
                if type_from_str(knowledge_type).is_none() =>
            {
                return Err(format!(
                    "create_knowledge at index {i}: knowledgeType must be one of {}",
                    KNOWLEDGE_TYPES.join(", ")
                ));
            }
            ChatAction::CreateKnowledge { scope, .. } if scope_from_str(scope).is_none() => {
                return Err(format!(
                    "create_knowledge at index {i}: scope must be one of {}",
                    KNOWLEDGE_SCOPES.join(", ")
                ));
            }
            ChatAction::CallTool {
                plugin,
                tool,
                args,
                summary,
            } => {
                validate_call_tool_fields(i, plugin, tool, summary, args)?;
            }
            _ => {}
        }
        out.push(action);
    }
    Ok(out)
}

/// Structural checks for a `call_tool` action (grant/schema checks are separate).
pub fn validate_call_tool_fields(
    index: usize,
    plugin: &str,
    tool: &str,
    summary: &str,
    args: &Value,
) -> Result<(), String> {
    if plugin.trim().is_empty() || tool.trim().is_empty() {
        return Err(format!(
            "call_tool at index {index}: plugin and tool are required"
        ));
    }
    if summary.trim().is_empty() {
        return Err(format!("call_tool at index {index}: summary is required"));
    }
    if !args.is_object() {
        return Err(format!(
            "call_tool at index {index}: args must be a JSON object"
        ));
    }
    Ok(())
}

/// Result of looking up a proposed plugin tool against the agent's grants.
#[derive(Debug, Clone)]
pub enum CallToolLookup {
    /// Matched a granted plugin tool.
    Found {
        read_only: bool,
        input_schema: Value,
    },
    /// Unknown tool name or plugin not in the agent's current grants.
    Missing,
}

/// Reject unknown/ungranted tools, read-only tools, and missing `input_schema.required` keys.
pub fn validate_call_tool_against_lookup(
    index: usize,
    plugin: &str,
    tool: &str,
    args: &Value,
    lookup: &CallToolLookup,
) -> Result<(), String> {
    match lookup {
        CallToolLookup::Missing => Err(format!(
            "call_tool at index {index}: `{plugin}/{tool}` is not granted. \
             Install or enable the plugin and assign it under Agent → Skills, then propose again."
        )),
        CallToolLookup::Found { read_only: true, .. } => Err(format!(
            "call_tool at index {index}: `{plugin}/{tool}` is read-only — \
             call it directly via MCP; do not propose `call_tool`"
        )),
        CallToolLookup::Found {
            read_only: false,
            input_schema,
        } => missing_required_keys(index, input_schema, args),
    }
}

/// Keys listed in `input_schema.required` must be present on the args object.
pub fn missing_required_keys(
    index: usize,
    input_schema: &Value,
    args: &Value,
) -> Result<(), String> {
    let Some(required) = input_schema.get("required").and_then(Value::as_array) else {
        return Ok(());
    };
    let Some(obj) = args.as_object() else {
        return Err(format!(
            "call_tool at index {index}: args must be a JSON object"
        ));
    };
    let missing: Vec<&str> = required
        .iter()
        .filter_map(Value::as_str)
        .filter(|key| !obj.contains_key(*key))
        .collect();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "call_tool at index {index}: args missing required keys: {}",
            missing.join(", ")
        ))
    }
}

/// Pending / answered / skipped status for chat question cards.
pub const QUESTIONS_STATUS_PENDING: &str = "pending";
pub const QUESTIONS_STATUS_ANSWERED: &str = "answered";
pub const QUESTIONS_STATUS_SKIPPED: &str = "skipped";

/// Merge pending questions into agent-message `action_metadata` (alongside proposals).
pub fn merge_questions_metadata(
    existing: Option<serde_json::Value>,
    questions: &[crate::providers::PlanQuestion],
) -> Option<serde_json::Value> {
    if questions.is_empty() {
        return existing;
    }
    let mut meta = match existing {
        Some(serde_json::Value::Object(map)) => map,
        Some(_) | None => serde_json::Map::new(),
    };
    let items: Vec<serde_json::Value> = questions
        .iter()
        .map(|q| {
            serde_json::json!({
                "question": q.question,
                "choices": q.choices,
            })
        })
        .collect();
    meta.insert("questions".into(), serde_json::Value::Array(items));
    meta.insert(
        "questionsStatus".into(),
        serde_json::Value::String(QUESTIONS_STATUS_PENDING.into()),
    );
    Some(serde_json::Value::Object(meta))
}

/// True when metadata has unanswered chat questions.
pub fn has_pending_questions(metadata: &serde_json::Value) -> bool {
    let Some(questions) = metadata.get("questions").and_then(|v| v.as_array()) else {
        return false;
    };
    if questions.is_empty() {
        return false;
    }
    matches!(
        metadata
            .get("questionsStatus")
            .and_then(serde_json::Value::as_str),
        None | Some(QUESTIONS_STATUS_PENDING)
    )
}

/// Pending proposal cards for an agent message's `action_metadata`.
/// Returns `None` when there is nothing to propose.
pub fn proposals_metadata(actions: &[ChatAction]) -> Option<serde_json::Value> {
    if actions.is_empty() {
        return None;
    }
    let proposals: Vec<serde_json::Value> = actions
        .iter()
        .map(|action| match action {
            ChatAction::CreateTicket {
                title,
                description,
                repo_id,
                board_id,
                children,
                design_set_id,
            } => {
                let child_cards: Vec<serde_json::Value> = children
                    .iter()
                    .map(|child| {
                        serde_json::json!({
                            "id": Id::new(),
                            "title": child.title,
                            "description": child.description,
                        })
                    })
                    .collect();
                serde_json::json!({
                    "id": Id::new(),
                    "type": "create_ticket",
                    "title": title,
                    "description": description,
                    "repoId": repo_id,
                    "boardId": board_id,
                    "children": child_cards,
                    "designSetId": design_set_id,
                    "status": "pending",
                })
            }
            ChatAction::CreateKnowledge {
                title,
                content,
                knowledge_type,
                scope,
                board_id,
            } => serde_json::json!({
                "id": Id::new(),
                "type": "create_knowledge",
                "title": title,
                "content": content,
                "knowledgeType": knowledge_type,
                "scope": scope,
                "boardId": board_id,
                "status": "pending",
            }),
            ChatAction::CallTool {
                plugin,
                tool,
                args,
                summary,
            } => serde_json::json!({
                "id": Id::new(),
                "type": "call_tool",
                "plugin": plugin,
                "tool": tool,
                "args": args,
                "summary": summary,
                "status": "pending",
            }),
        })
        .collect();
    Some(serde_json::json!({ "proposals": proposals }))
}

/// Find one proposal in an agent message's `action_metadata` by id.
pub fn proposal_mut<'a>(
    metadata: &'a mut serde_json::Value,
    proposal_id: &str,
) -> Option<&'a mut serde_json::Value> {
    metadata
        .get_mut("proposals")?
        .as_array_mut()?
        .iter_mut()
        .find(|p| p.get("id").and_then(serde_json::Value::as_str) == Some(proposal_id))
}

/// Deterministic compact of a chat transcript for knowledge drafts.
pub fn compact_transcript(transcript: &str, max_chars: usize) -> String {
    let trimmed = transcript.trim();
    if trimmed.is_empty() {
        return "(empty conversation)".into();
    }
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let truncated: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{truncated}…")
}

/// Draft a ticket title from the latest human turn in a transcript.
pub fn draft_ticket_title(transcript: &str) -> String {
    let blocks: Vec<&str> = transcript.split("### ").collect();
    for block in blocks.into_iter().rev() {
        let block = block.trim();
        if let Some(rest) = block.strip_prefix("Human\n\n") {
            let line = rest.lines().next().unwrap_or(rest).trim();
            if !line.is_empty() {
                let title: String = line.chars().take(120).collect();
                return title;
            }
        }
    }
    "From agent chat".into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_empty_actions_ok() {
        assert_eq!(parse_chat_actions(&json!([])).unwrap(), vec![]);
    }

    #[test]
    fn parse_create_ticket_and_knowledge() {
        let value = json!([
            {
                "type": "create_ticket",
                "title": "Fix cwd",
                "description": "Details",
                "boardId": "11111111-1111-1111-1111-111111111111"
            },
            {
                "type": "create_knowledge",
                "title": "Rule",
                "content": "Always resolve chat cwd",
                "knowledgeType": "coding_convention",
                "scope": "board"
            }
        ]);
        let actions = parse_chat_actions(&value).expect("parse");
        assert_eq!(actions.len(), 2);
        match &actions[0] {
            ChatAction::CreateTicket {
                title, board_id, ..
            } => {
                assert_eq!(title, "Fix cwd");
                assert!(board_id.is_some());
            }
            other => panic!("expected create_ticket, got {other:?}"),
        }
        assert!(matches!(actions[1], ChatAction::CreateKnowledge { .. }));
    }

    #[test]
    fn unknown_action_type_fails() {
        let err = parse_chat_actions(&json!([{ "type": "board_move", "status": "done" }]))
            .expect_err("unknown");
        assert!(err.contains("invalid chat action") || err.contains("unknown"));
    }

    #[test]
    fn parse_call_tool_rejects_non_object_args_and_empty_summary() {
        let err = parse_chat_actions(&json!([{
            "type": "call_tool",
            "plugin": "social",
            "tool": "post_tweet",
            "args": ["not", "an", "object"],
            "summary": "Post it",
        }]))
        .expect_err("args");
        assert!(err.contains("args must be a JSON object"), "{err}");

        let err = parse_chat_actions(&json!([{
            "type": "call_tool",
            "plugin": "social",
            "tool": "post_tweet",
            "args": {},
            "summary": "   ",
        }]))
        .expect_err("summary");
        assert!(err.contains("summary is required"), "{err}");
    }

    #[test]
    fn parse_call_tool_ok_and_proposals_metadata() {
        let actions = parse_chat_actions(&json!([{
            "type": "call_tool",
            "plugin": "social",
            "tool": "post_tweet",
            "args": { "text": "hi" },
            "summary": "Post launch tweet",
        }]))
        .expect("parse");
        match &actions[0] {
            ChatAction::CallTool {
                plugin,
                tool,
                args,
                summary,
            } => {
                assert_eq!(plugin, "social");
                assert_eq!(tool, "post_tweet");
                assert_eq!(args["text"], "hi");
                assert_eq!(summary, "Post launch tweet");
            }
            other => panic!("expected call_tool, got {other:?}"),
        }
        let meta = proposals_metadata(&actions).expect("meta");
        assert_eq!(meta["proposals"][0]["type"], "call_tool");
        assert_eq!(meta["proposals"][0]["status"], "pending");
        assert_eq!(meta["proposals"][0]["args"]["text"], "hi");
    }

    #[test]
    fn call_tool_lookup_rejects_unknown_readonly_and_missing_required() {
        let missing = validate_call_tool_against_lookup(
            0,
            "social",
            "post",
            &json!({}),
            &CallToolLookup::Missing,
        )
        .unwrap_err();
        assert!(missing.contains("not granted"), "{missing}");
        assert!(missing.contains("Agent → Skills"), "{missing}");
        assert!(missing.contains("social/post"), "{missing}");

        let err = validate_call_tool_against_lookup(
            0,
            "mail",
            "list",
            &json!({}),
            &CallToolLookup::Found {
                read_only: true,
                input_schema: json!({ "type": "object" }),
            },
        )
        .unwrap_err();
        assert!(err.contains("read-only"), "{err}");
        assert!(err.contains("call it directly via MCP"), "{err}");
        assert!(err.contains("mail/list"), "{err}");

        let err = validate_call_tool_against_lookup(
            0,
            "mail",
            "send",
            &json!({ "other": 1 }),
            &CallToolLookup::Found {
                read_only: false,
                input_schema: json!({
                    "type": "object",
                    "required": ["text", "to"],
                }),
            },
        )
        .unwrap_err();
        assert!(err.contains("text") && err.contains("to"), "{err}");

        validate_call_tool_against_lookup(
            0,
            "mail",
            "send",
            &json!({ "text": "hi", "to": "a@b.c" }),
            &CallToolLookup::Found {
                read_only: false,
                input_schema: json!({
                    "type": "object",
                    "required": ["text", "to"],
                }),
            },
        )
        .expect("ok");
    }

    #[test]
    fn parse_rejects_non_array_and_too_many() {
        assert!(parse_chat_actions(&json!({ "type": "create_ticket" })).is_err());
        let one = json!({ "type": "create_ticket", "title": "T" });
        let six = json!([one, one, one, one, one, one]);
        assert!(parse_chat_actions(&six)
            .expect_err("cap")
            .contains("at most 5"));
    }

    #[test]
    fn parse_rejects_too_many_children() {
        let children: Vec<_> = (0..9)
            .map(|n| json!({ "title": format!("Child {n}"), "description": "" }))
            .collect();
        let err = parse_chat_actions(&json!([{
            "type": "create_ticket",
            "title": "Parent",
            "children": children,
        }]))
        .expect_err("cap");
        assert!(err.contains("at most 8"), "{err}");
    }

    #[test]
    fn parse_accepts_children_and_design_set_id() {
        let actions = parse_chat_actions(&json!([{
            "type": "create_ticket",
            "title": "Parent",
            "children": [
                { "title": "A", "description": "one" },
                { "title": "B" }
            ],
            "designSetId": "11111111-1111-1111-1111-111111111111"
        }]))
        .expect("parse");
        match &actions[0] {
            ChatAction::CreateTicket {
                children,
                design_set_id,
                ..
            } => {
                assert_eq!(children.len(), 2);
                assert_eq!(children[0].title, "A");
                assert!(design_set_id.is_some());
            }
            other => panic!("expected create_ticket, got {other:?}"),
        }
    }

    #[test]
    fn parse_rejects_unknown_knowledge_type_or_scope() {
        let bad_type = json!([{
            "type": "create_knowledge", "title": "T", "content": "C", "knowledgeType": "convention"
        }]);
        let err = parse_chat_actions(&bad_type).expect_err("bad type");
        assert!(
            err.contains("index 0") && err.contains("coding_convention"),
            "{err}"
        );

        let bad_scope = json!([{
            "type": "create_knowledge", "title": "T", "content": "C", "scope": "team"
        }]);
        let err = parse_chat_actions(&bad_scope).expect_err("bad scope");
        assert!(
            err.contains("scope must be one of workspace, board, agent"),
            "{err}"
        );
    }

    #[test]
    fn knowledge_value_lists_match_domain_parsers() {
        assert!(KNOWLEDGE_TYPES.iter().all(|t| type_from_str(t).is_some()));
        assert!(KNOWLEDGE_SCOPES.iter().all(|s| scope_from_str(s).is_some()));
    }

    #[test]
    fn compact_transcript_truncates() {
        let long = "a".repeat(100);
        let out = compact_transcript(&long, 20);
        assert_eq!(out.chars().count(), 20);
        assert!(out.ends_with('…'));
    }

    #[test]
    fn draft_ticket_title_from_last_human() {
        let transcript =
            "### Human\n\nFirst\n\n### Agent\n\nOk\n\n### Human\n\nShip the feature please\n\n";
        assert_eq!(draft_ticket_title(transcript), "Ship the feature please");
    }

    #[test]
    fn merge_questions_keeps_proposals_and_marks_pending() {
        use crate::providers::PlanQuestion;
        let proposals = proposals_metadata(&[ChatAction::CreateTicket {
            title: "T".into(),
            description: String::new(),
            repo_id: None,
            board_id: None,
            children: vec![],
            design_set_id: None,
        }]);
        let merged = merge_questions_metadata(
            proposals,
            &[PlanQuestion {
                question: "Which?".into(),
                choices: vec!["A".into()],
                recommended: None,
            }],
        )
        .expect("merged");
        assert!(merged["proposals"].as_array().unwrap().len() == 1);
        assert_eq!(merged["questionsStatus"], QUESTIONS_STATUS_PENDING);
        assert_eq!(merged["questions"][0]["question"], "Which?");
        assert!(has_pending_questions(&merged));
    }
}
