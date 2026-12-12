use crate::domain::chat_action::{KNOWLEDGE_SCOPES, KNOWLEDGE_TYPES};
use crate::domain::context_profile::ContextProfile;
use crate::mcp::protocol::ToolDefinition;
use serde_json::{json, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoreTool {
    BoardList,
    BoardAgents,
    TicketGet,
    TicketComments,
    TicketRuns,
    TicketSearch,
    KnowledgeSearch,
    KnowledgeGet,
    KnowledgeFlag,
    KnowledgePropose,
    WikiRequired,
    WikiList,
    WikiGet,
    CommentPost,
    ResultSubmit,
    OpenRepo,
}

impl CoreTool {
    const ALL: [Self; 16] = [
        Self::BoardList,
        Self::BoardAgents,
        Self::TicketGet,
        Self::TicketComments,
        Self::TicketRuns,
        Self::TicketSearch,
        Self::KnowledgeSearch,
        Self::KnowledgeGet,
        Self::KnowledgeFlag,
        Self::KnowledgePropose,
        Self::WikiRequired,
        Self::WikiList,
        Self::WikiGet,
        Self::CommentPost,
        Self::ResultSubmit,
        Self::OpenRepo,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::BoardList => "board_list",
            Self::BoardAgents => "board_agents",
            Self::TicketGet => "ticket_get",
            Self::TicketComments => "ticket_comments",
            Self::TicketRuns => "ticket_runs",
            Self::TicketSearch => "ticket_search",
            Self::KnowledgeSearch => "knowledge_search",
            Self::KnowledgeGet => "knowledge_get",
            Self::KnowledgeFlag => "knowledge_flag",
            Self::KnowledgePropose => "knowledge_propose",
            Self::WikiRequired => "wiki_required",
            Self::WikiList => "wiki_list",
            Self::WikiGet => "wiki_get",
            Self::CommentPost => "comment_post",
            Self::ResultSubmit => "result_submit",
            Self::OpenRepo => "open_repo",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.name() == name)
    }

    pub fn definition(self) -> ToolDefinition {
        let (description, input_schema, read_only) = match self {
            Self::BoardList => (
                "List every board by id and name.",
                object(json!({}), &[]),
                true,
            ),
            Self::BoardAgents => (
                "List enabled agents (key, name, role). Use a key to hand work to an agent.",
                object(json!({}), &[]),
                true,
            ),
            Self::TicketGet => (
                "Get a ticket: title, description, acceptance criteria, status, assignee, repository, branch. Defaults to the current ticket.",
                object(json!({ "ticketId": ticket_id_prop() }), &[]),
                true,
            ),
            Self::TicketComments => (
                "List ticket comments, newest first. Pass the returned nextBefore as `before` for older comments.",
                object(
                    json!({
                        "ticketId": ticket_id_prop(),
                        "limit": { "type": "integer", "minimum": 1, "maximum": 50, "description": "Default 20." },
                        "before": { "type": "string", "description": "Comment id to page from." },
                    }),
                    &[],
                ),
                true,
            ),
            Self::TicketRuns => (
                "List past agent run summaries for a ticket, newest first.",
                object(
                    json!({
                        "ticketId": ticket_id_prop(),
                        "limit": { "type": "integer", "minimum": 1, "maximum": 30, "description": "Default 10." },
                    }),
                    &[],
                ),
                true,
            ),
            Self::TicketSearch => (
                "Search tickets on the current board by text and optional status. Matches titles, descriptions, plans, comments, and run summaries. Each result includes matchedIn and a snippet.",
                object(
                    json!({
                        "query": { "type": "string" },
                        "status": { "type": "string" },
                        "includeArchived": { "type": "boolean", "description": "Include archived tickets. Off by default. Done tickets are included either way." },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 50, "description": "Default 20." },
                    }),
                    &[],
                ),
                true,
            ),
            Self::KnowledgeSearch => (
                "Search approved project knowledge relevant to this work. Returns short rows (id, title, type, snippet, tokens, freshness); read the ones you need in full with knowledge_get.",
                object(
                    json!({
                        "query": { "type": "string" },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 20, "description": "Default 5." },
                    }),
                    &["query"],
                ),
                true,
            ),
            Self::KnowledgeGet => (
                concat!(
                    "Read approved knowledge in full by id (from knowledge_search). Up to 5 ids per call. ",
                    crate::services::context_budget::knowledge_data_note!()
                ),
                object(
                    json!({
                        "ids": {
                            "type": "array",
                            "items": { "type": "string" },
                            "minItems": 1,
                            "maxItems": 5,
                            "description": "Knowledge item ids from knowledge_search.",
                        },
                    }),
                    &["ids"],
                ),
                true,
            ),
            Self::KnowledgeFlag => (
                "Report what you found when you checked a knowledge entry against the code. Use outdated or wrong (with a reason) when it no longer matches; confirmed when it still holds. Flags are shown to reviewers. They do not remove the entry.",
                object(
                    json!({
                        "itemId": { "type": "string", "description": "Knowledge item id from knowledge_search." },
                        "verdict": { "type": "string", "enum": ["outdated", "wrong", "confirmed"] },
                        "reason": { "type": "string", "maxLength": 1000, "description": "Required for outdated and wrong: what differs and where." },
                    }),
                    &["itemId", "verdict"],
                ),
                false,
            ),
            Self::KnowledgePropose => (
                "Propose a durable rule or fact that a different ticket would need. A reviewer approves it before anyone can search it. Do not propose what this ticket did or decided; that stays in the ticket. At most 3 per run. Creates nothing when a close match is on the board: returns that item with status `existing`, or `rejected` when a reviewer already turned it down. Do not propose a rejected rule again.",
                object(
                    json!({
                        "type": { "type": "string", "enum": KNOWLEDGE_TYPES },
                        "title": { "type": "string", "description": "Short, specific title." },
                        "content": { "type": "string", "description": "The rule or fact, with the reason it holds." },
                        "confidence": { "type": "string", "enum": ["low", "medium", "high"], "description": "Defaults to medium." },
                        "citations": {
                            "type": "array",
                            "items": { "type": "string" },
                            "maxItems": 10,
                            "description": "Repo-relative paths and/or https URLs this rests on. Paths tell reviewers when code changes; https URLs store a retrieval time and set a default expiry.",
                        },
                        "expiresInDays": {
                            "type": "integer",
                            "minimum": 1,
                            "description": "When any citation is an https URL, days until the item expires. Defaults to knowledge.web_citation_expiry_days (90). Ignored for path-only proposals.",
                        },
                    }),
                    &["type", "title", "content"],
                ),
                false,
            ),
            Self::WikiRequired => (
                "Read the wiki pages marked Must follow for this run (global plus the ticket's repo; repo pages win at the same path). Returns full titles and bodies.",
                object(json!({}), &[]),
                true,
            ),
            Self::WikiList => (
                "List optional wiki pages for this run (path, title, description). Global plus the ticket's repo; repo pages win at the same path. Fetch one with wiki_get.",
                object(json!({}), &[]),
                true,
            ),
            Self::WikiGet => (
                "Read one wiki page by path from the merged global + ticket-repo view (repo wins at the same path).",
                object(
                    json!({
                        "path": {
                            "type": "string",
                            "description": "Wiki-relative path ending in .md (e.g. rules/style.md).",
                        },
                    }),
                    &["path"],
                ),
                true,
            ),
            Self::CommentPost => (
                "Post a markdown note on the current ticket as this agent. Limited per run.",
                object(json!({ "body": { "type": "string" } }), &["body"]),
                false,
            ),
            Self::ResultSubmit => (
                "Submit the final result for this run. Returns validation errors and warnings; fix and resubmit if it reports errors.",
                object(result_submit_properties(), &["status", "summary"]),
                false,
            ),
            Self::OpenRepo => (
                "Check out a linked repository into this chat folder. Pass the slug from REPOS.md, not a path. Reuses a copy that is already here.",
                object(
                    json!({
                        "slug": { "type": "string", "description": "Repository slug from REPOS.md." }
                    }),
                    &["slug"],
                ),
                true,
            ),
        };
        ToolDefinition {
            name: self.name().to_string(),
            description: description.to_string(),
            input_schema,
            read_only,
        }
    }

    /// Conversation chat searches every board. Other profiles keep the
    /// board-scoped description.
    pub fn definition_for(self, scope: &crate::mcp::token::RunToolScope) -> ToolDefinition {
        let mut def = self.definition();
        if scope.workspace_chat() {
            match self {
                Self::TicketSearch => {
                    def.description = "Search tickets on every board by text and optional status. Matches titles, descriptions, plans, comments, and run summaries. Each result includes the board name, matchedIn, and a snippet.".into();
                }
                Self::KnowledgeSearch => {
                    def.description = "Search approved knowledge on every board. Each row includes the board name; read the ones you need in full with knowledge_get.".into();
                }
                _ => {}
            }
        }
        def
    }
}

/// Shape of the run result. Deliberately permissive: the server-side
/// deserializer and profile rules are the real validator, and report errors.
fn chat_actions_schema() -> Value {
    json!({
        "type": "array",
        "description": "Agent chat only (chat turns). Ticket, knowledge, or write-tool drafts for the human to confirm with Create/Approve or Reject. Nothing runs until they click. Max 5.",
        "items": {
            "type": "object",
            "properties": {
                "type": { "type": "string", "enum": ["create_ticket", "create_knowledge", "call_tool"] },
                "title": { "type": "string" },
                "description": { "type": "string", "description": "create_ticket body (markdown)." },
                "content": { "type": "string", "description": "create_knowledge body (markdown)." },
                "knowledgeType": { "type": "string", "enum": KNOWLEDGE_TYPES },
                "scope": { "type": "string", "enum": KNOWLEDGE_SCOPES },
                "boardId": { "type": "string" },
                "repoId": { "type": "string" },
                "children": {
                    "type": "array",
                    "description": "create_ticket only. Nested Backlog children (title + description each). Max 8. Created with the parent when the human clicks Create.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "title": { "type": "string" },
                            "description": { "type": "string" },
                        },
                        "required": ["title"],
                    },
                },
                "designSetId": {
                    "type": "string",
                    "description": "create_ticket only. Published design set from this chat to copy onto the parent ticket.",
                },
                "plugin": {
                    "type": "string",
                    "description": "call_tool only. Plugin name of a granted non-read-only tool.",
                },
                "tool": {
                    "type": "string",
                    "description": "call_tool only. Remote tool name (not the gateway exposed name).",
                },
                "args": {
                    "type": "object",
                    "description": "call_tool only. Arguments object for the tool.",
                    "additionalProperties": true,
                },
                "summary": {
                    "type": "string",
                    "description": "call_tool only. Short human-readable description of what the tool will do.",
                },
            },
            "required": ["type"],
        },
    })
}

fn result_submit_properties() -> Value {
    let strings = |description: &str| json!({ "type": "array", "items": { "type": "string" }, "description": description });
    let mut props = json!({
        "status": {
            "type": "string",
            "enum": ["done", "blocked", "continued"],
            "description": "done = work finished; blocked = cannot proceed (needs blockerType and mentionAgents); continued = partial progress, more to do (tickets only).",
        },
        "summary": { "type": "string", "description": "Markdown summary of what happened." },
        "changedFiles": strings("Paths changed (done/continued)."),
        "testsRun": strings("Tests or checks run (done/continued)."),
        "blockers": strings("Open blockers or caveats (done/continued)."),
        "nextStatus": { "type": "string", "description": "Suggested next ticket status (advisory)." },
        "assignTo": { "type": "string", "description": "Agent key to recommend for the next run (tickets only; see board_agents)." },
        "updatedDescription": { "type": "string", "description": "Replacement ticket description (tickets only)." },
        "acceptanceCriteria": { "type": "string", "description": "Acceptance criteria markdown (tickets only)." },
        "mentionAgents": strings("Agent keys to ask for input. At most 2 per run. Required (may be empty) for blocked."),
        "agentRequests": {
            "type": "array",
            "description": "Structured asks to other agents (done only).",
            "items": {
                "type": "object",
                "properties": {
                    "agentKey": { "type": "string" },
                    "intent": { "type": "string" },
                    "request": { "type": "string" },
                },
            },
        },
        "splitTickets": {
            "type": "array",
            "description": "Follow-up tickets to propose (done, tickets only).",
            "items": {
                "type": "object",
                "properties": {
                    "title": { "type": "string" },
                    "description": { "type": "string" },
                    "acceptanceCriteria": { "type": "string" },
                    "assignTo": { "type": "string" },
                    "dependsOn": {
                        "type": "array",
                        "items": { "type": "integer", "minimum": 1 },
                        "description": "1-based indices of earlier children. Omit to chain on the previous child; [] for independent.",
                    },
                },
                "required": ["title", "description"],
            },
        },
        "knowledgeCandidates": {
            "type": "array",
            "description": "Proposed knowledge items (knowledge compaction, done). Each may include `citations`: up to 10 repo-relative code paths the item rests on.",
            "items": { "type": "object", "additionalProperties": true },
        },
        "blockerType": {
            "type": "string",
            "description": "Required for blocked: missing_capability, missing_secret, permission or error.",
        },
        "requiredCapabilities": strings("Capabilities needed (blocked)."),
        "requiredSecrets": strings("Secret keys needed (blocked)."),
        "progressNote": { "type": "string", "description": "What remains to do (continued)." },
        "howItWorks": {
            "type": "string",
            "description": "Optional. Short note for Human Review: how the change works. Omit to report no brief.",
        },
        "changesFromPlan": {
            "type": "string",
            "description": "Optional. Short note for Human Review: what changed from the approved plan. Omit or leave empty when nothing changed.",
        },
        "lookHereFirst": {
            "type": "string",
            "description": "Optional. Short note for Human Review: where to look first. Omit to report no brief.",
        },
        "criteriaResults": {
            "type": "array",
            "description": "Optional (done). One entry per acceptance criterion in the approved plan: whether this change meets it and one line of evidence (test name, command output, or file). QC may add screenshots (worktree paths under .agent/qa-evidence/, png/jpeg/gif/webp) and steps (captions).",
            "items": {
                "type": "object",
                "properties": {
                    "criterion": { "type": "string", "description": "The criterion text from the plan." },
                    "status": { "type": "string", "enum": ["met", "not_met", "not_checked"] },
                    "evidence": { "type": "string" },
                    "screenshots": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Worktree-relative image paths under .agent/qa-evidence/ only.",
                    },
                    "steps": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Captions paired with screenshots by index when lengths match.",
                    },
                },
                "required": ["criterion", "status"],
            },
        },
        "noVisibleChange": {
            "type": "boolean",
            "description": "Planning runs only. Set true when the plan has no visible change, including after a change request drops the UI work. Retires the ticket's live plan-run design options.",
        },
        "suggestSkipHumanReview": {
            "type": "boolean",
            "description": "Planning runs only. Set true only when the change is trivial: a small, low-risk edit such as copy, config, or a one-file fix with no behavior change. Leave false when unsure.",
        },
        "planQuestions": {
            "type": "array",
            "description": "Planning runs only. 1 to 3 short questions, up to 3 rounds, before the first plan. Look up facts in the repo; ask only about a decision or preference. Leave summary empty when you ask. Ticket planning requires `recommended` on every question.",
            "items": {
                "type": "object",
                "properties": {
                    "question": { "type": "string" },
                    "choices": strings("Optional short answers to pick from."),
                    "recommended": { "type": "string", "description": "The answer you would pick. Required on ticket planning. Use one of `choices` when you set them." },
                },
                "required": ["question"],
            },
        },
        "questions": {
            "type": "array",
            "description": "Agent chat only. 1 to 3 short questions with optional choices. Unlike planQuestions, you may also include a normal reply body.",
            "items": {
                "type": "object",
                "properties": {
                    "question": { "type": "string" },
                    "choices": strings("Optional short answers to pick from."),
                },
                "required": ["question"],
            },
        },
        "advanced": {
            "type": "object",
            "description": "plan_plugin_build only. Structured Advanced data (pluginName, version, description, files, skills, servers, settings, permissions, manifestPreview).",
            "additionalProperties": true,
        },
    });
    props
        .as_object_mut()
        .expect("result props object")
        .insert("actions".into(), chat_actions_schema());
    props
}

fn ticket_id_prop() -> Value {
    json!({ "type": "string", "description": "Ticket id; defaults to the current ticket." })
}

pub(crate) fn object(properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": true,
    })
}

pub fn core_tools_for(profile: ContextProfile) -> Vec<CoreTool> {
    use CoreTool::*;
    match profile {
        ContextProfile::Full | ContextProfile::HumanAgent => vec![
            BoardAgents,
            TicketGet,
            TicketComments,
            TicketRuns,
            TicketSearch,
            KnowledgeSearch,
            KnowledgeGet,
            KnowledgeFlag,
            KnowledgePropose,
            WikiRequired,
            WikiList,
            WikiGet,
            CommentPost,
            ResultSubmit,
        ],
        ContextProfile::HumanChat => vec![
            BoardAgents,
            TicketGet,
            TicketComments,
            TicketRuns,
            TicketSearch,
            KnowledgeSearch,
            KnowledgeGet,
            WikiRequired,
            WikiList,
            WikiGet,
            ResultSubmit,
        ],
        ContextProfile::Conversation => vec![
            BoardAgents,
            TicketGet,
            TicketComments,
            TicketRuns,
            TicketSearch,
            KnowledgeSearch,
            KnowledgeGet,
            WikiRequired,
            WikiList,
            WikiGet,
            OpenRepo,
            ResultSubmit,
        ],
        ContextProfile::KnowledgeCompaction => vec![
            TicketGet,
            TicketComments,
            TicketRuns,
            KnowledgeSearch,
            KnowledgeGet,
            ResultSubmit,
        ],
        ContextProfile::ConnectorCheck => vec![TicketGet, ResultSubmit],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(profile: ContextProfile) -> Vec<&'static str> {
        core_tools_for(profile)
            .into_iter()
            .map(CoreTool::name)
            .collect()
    }

    #[test]
    fn catalog_matrix_matches_spec() {
        let all = vec![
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
        ];
        assert_eq!(names(ContextProfile::Full), all);
        assert_eq!(names(ContextProfile::HumanAgent), all);

        let no_comment: Vec<&str> = all
            .iter()
            .copied()
            .filter(|n| *n != "comment_post" && *n != "knowledge_flag" && *n != "knowledge_propose")
            .collect();
        assert_eq!(names(ContextProfile::HumanChat), no_comment);
        let mut conversation = no_comment.clone();
        conversation.insert(conversation.len() - 1, "open_repo");
        assert_eq!(names(ContextProfile::Conversation), conversation);
        assert!(CoreTool::OpenRepo.definition().read_only);

        assert_eq!(
            names(ContextProfile::KnowledgeCompaction),
            vec![
                "ticket_get",
                "ticket_comments",
                "ticket_runs",
                "knowledge_search",
                "knowledge_get",
                "result_submit",
            ]
        );
    }

    #[test]
    fn connector_check_profile_has_two_tools() {
        assert_eq!(
            names(ContextProfile::ConnectorCheck),
            vec!["ticket_get", "result_submit"]
        );
    }

    #[test]
    fn definitions_are_named_and_object_schemas() {
        for tool in core_tools_for(ContextProfile::Full) {
            let def = tool.definition();
            assert_eq!(def.name, tool.name());
            assert_eq!(def.input_schema["type"], "object");
            assert!(!def.description.is_empty());
        }
        assert!(!CoreTool::CommentPost.definition().read_only);
        assert!(CoreTool::TicketGet.definition().read_only);
    }

    #[test]
    fn result_submit_schema_includes_no_visible_change() {
        let schema = CoreTool::ResultSubmit.definition().input_schema;
        let prop = &schema["properties"]["noVisibleChange"];
        assert_eq!(prop["type"], "boolean");
        let required = schema["required"].as_array().expect("required");
        assert!(!required.iter().any(|item| item == "noVisibleChange"));
    }

    #[test]
    fn result_submit_brief_fields_are_optional() {
        let schema = CoreTool::ResultSubmit.definition().input_schema;
        let required = schema["required"].as_array().expect("required");
        for name in ["howItWorks", "changesFromPlan", "lookHereFirst"] {
            assert!(schema["properties"][name].is_object(), "{name}");
            assert!(!required.iter().any(|item| item == name), "{name}");
        }
    }

    #[test]
    fn from_name_roundtrips() {
        for tool in CoreTool::ALL {
            assert_eq!(CoreTool::from_name(tool.name()), Some(tool));
        }
        assert_eq!(CoreTool::from_name("skill_list"), None);
    }
}
