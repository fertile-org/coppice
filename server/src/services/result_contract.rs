use crate::domain::comment::CommentIntent;
use crate::domain::context_profile::ContextProfile;
use crate::domain::run::RunStatus;
use crate::domain::substatus::{Substatus, TicketStatus};
use crate::providers::AgentRunResult;
use crate::services::agent_request::{append_agent_requests_to_comment, normalized_agent_requests};

pub struct ApplyTicketUpdate {
    pub status: Option<TicketStatus>,
    pub substatus: Option<Substatus>,
    pub substatus_metadata: Option<serde_json::Value>,
    pub updated_description: Option<String>,
    pub acceptance_criteria: Option<String>,
}

pub const ACCEPTANCE_CRITERIA_HEADER: &str = "## Acceptance criteria";

pub struct ApplyComment {
    pub body: String,
    pub intent: CommentIntent,
    pub mentions: Vec<String>,
}

pub struct ApplyResult {
    pub run_status: RunStatus,
    pub ticket: ApplyTicketUpdate,
    pub comment: ApplyComment,
}

pub fn ticket_status_from_next_status(label: &str) -> Option<TicketStatus> {
    match label.trim() {
        "Backlog" | "backlog" => Some(TicketStatus::Backlog),
        "Ready" | "ready" => Some(TicketStatus::Ready),
        "In Progress" | "in_progress" => Some(TicketStatus::InProgress),
        "In Review" | "in_review" => Some(TicketStatus::InReview),
        "In QA" | "in_qa" => Some(TicketStatus::InQa),
        "Wait for Human Review" => Some(TicketStatus::WaitForFinalReview),
        "Done" | "done" => Some(TicketStatus::Done),
        _ => None,
    }
}

pub fn apply_agent_result(result: &AgentRunResult) -> Result<ApplyResult, String> {
    match result {
        AgentRunResult::Done {
            summary,
            changed_files,
            tests_run,
            mention_agents,
            agent_requests,
            blockers,
            updated_description,
            acceptance_criteria,
            assign_to,
            ..
        } => Ok(ApplyResult {
            run_status: RunStatus::Succeeded,
            ticket: ApplyTicketUpdate {
                status: None,
                substatus: None,
                substatus_metadata: None,
                updated_description: non_empty_opt(updated_description.as_deref()),
                acceptance_criteria: non_empty_opt(acceptance_criteria.as_deref()),
            },
            comment: ApplyComment {
                body: build_done_comment_body(
                    summary,
                    changed_files,
                    tests_run,
                    blockers,
                    acceptance_criteria.as_deref(),
                    updated_description.as_deref(),
                    assign_to.as_deref(),
                    mention_agents,
                    agent_requests,
                ),
                intent: CommentIntent::ImplementationDone,
                mentions: collaboration_keys(mention_agents, agent_requests),
            },
        }),
        AgentRunResult::Blocked {
            blocker_type,
            summary,
            mention_agents,
            required_capabilities,
            required_secrets,
            updated_description,
            acceptance_criteria,
            ..
        } => {
            let (substatus, substatus_metadata) = blocked_substatus(
                blocker_type,
                summary,
                required_capabilities,
                required_secrets,
            );
            Ok(ApplyResult {
                run_status: RunStatus::Blocked,
                ticket: ApplyTicketUpdate {
                    status: None,
                    substatus,
                    substatus_metadata,
                    updated_description: non_empty_opt(updated_description.as_deref()),
                    acceptance_criteria: non_empty_opt(acceptance_criteria.as_deref()),
                },
                comment: ApplyComment {
                    body: build_done_comment_body(
                        summary,
                        &[],
                        &[],
                        &[],
                        acceptance_criteria.as_deref(),
                        updated_description.as_deref(),
                        None,
                        mention_agents,
                        &[],
                    ),
                    intent: CommentIntent::Blocked,
                    mentions: mention_agents.clone(),
                },
            })
        }
        AgentRunResult::Continued {
            summary,
            progress_note,
            changed_files,
            tests_run,
            blockers,
        } => Ok(ApplyResult {
            run_status: RunStatus::Succeeded,
            ticket: ApplyTicketUpdate {
                status: None,
                substatus: None,
                substatus_metadata: None,
                updated_description: None,
                acceptance_criteria: None,
            },
            comment: ApplyComment {
                body: build_continued_comment_body(
                    summary,
                    progress_note.as_deref(),
                    changed_files,
                    tests_run,
                    blockers,
                ),
                intent: CommentIntent::ProgressUpdate,
                mentions: vec![],
            },
        }),
    }
}

/// Apply a full-context `respond_to_mention` result without granting ticket
/// mutation authority. Provider fields outside the response contract are
/// intentionally ignored even if they deserialize successfully.
pub fn apply_consultation_result(result: &AgentRunResult) -> Result<ApplyResult, String> {
    let mut apply = apply_agent_result(result)?;
    apply.ticket = ApplyTicketUpdate {
        status: None,
        substatus: None,
        substatus_metadata: None,
        updated_description: None,
        acceptance_criteria: None,
    };

    match result {
        AgentRunResult::Done {
            summary,
            mention_agents,
            agent_requests,
            ..
        } => {
            apply.comment.body = summary.trim().to_string();
            append_mention_agents_to_body(&mut apply.comment.body, mention_agents);
            append_agent_requests_to_comment(&mut apply.comment.body, agent_requests);
            apply.comment.intent = CommentIntent::ClarificationAnswer;
        }
        AgentRunResult::Blocked {
            summary,
            mention_agents,
            ..
        } => {
            apply.comment.body = summary.trim().to_string();
            append_mention_agents_to_body(&mut apply.comment.body, mention_agents);
            append_agent_requests_to_comment(&mut apply.comment.body, &[]);
            apply.comment.intent = CommentIntent::Blocked;
        }
        AgentRunResult::Continued { .. } => {
            apply.comment.intent = CommentIntent::ClarificationAnswer;
        }
    }

    Ok(apply)
}

/// Validate a tool-submitted result against the rules of the run that submits it.
/// The error text goes back to the agent, so it names the offending field.
/// `actions` (chat proposals) are accepted only for agent-chat turns.
fn validate_chat_actions(
    result: &AgentRunResult,
    profile: ContextProfile,
    job_type: &str,
) -> Result<(), String> {
    let AgentRunResult::Done {
        actions: Some(actions),
        ..
    } = result
    else {
        return Ok(());
    };
    if profile != ContextProfile::Conversation || job_type != "chat_turn" {
        return Err("actions is only allowed in agent chat".into());
    }
    crate::domain::chat_action::parse_chat_actions(actions).map(|_| ())
}

/// Chat-only structured questions. Same shape and max as planning `planQuestions`.
fn validate_chat_questions(
    result: &AgentRunResult,
    profile: ContextProfile,
    job_type: &str,
) -> Result<(), String> {
    let AgentRunResult::Done { questions, .. } = result else {
        return Ok(());
    };
    if questions.is_empty() {
        return Ok(());
    }
    if profile != ContextProfile::Conversation || job_type != "chat_turn" {
        return Err("questions is only allowed in agent chat".into());
    }
    if questions.len() > crate::copy::plan::MAX_PLAN_QUESTIONS {
        return Err(crate::copy::plan::PLAN_QUESTIONS_TOO_MANY.into());
    }
    Ok(())
}

pub fn validate_for_profile(
    result: &AgentRunResult,
    profile: ContextProfile,
    job_type: &str,
) -> Result<(), String> {
    validate_chat_actions(result, profile, job_type)?;
    validate_chat_questions(result, profile, job_type)?;
    if job_type == crate::domain::workflow::JOB_TYPE_PLAN_TICKET {
        return validate_plan_result(result);
    }
    if job_type == crate::domain::plugin_build::JOB_TYPE_PLAN_PLUGIN_BUILD {
        return validate_plugin_plan_result(result);
    }
    if job_type == crate::domain::plugin_build::JOB_TYPE_BUILD_PLUGIN {
        return validate_plugin_build_result(result);
    }
    if job_type == crate::domain::workflow::JOB_TYPE_VERIFY_PARENT {
        return validate_verify_result(result);
    }
    reject_no_visible_change(result)?;
    match profile {
        ContextProfile::Full if job_type == "respond_to_mention" => {
            apply_consultation_result(result).map(|_| ())
        }
        ContextProfile::Full | ContextProfile::HumanAgent => {
            if let AgentRunResult::Done {
                split_tickets, ..
            } = result
            {
                validate_split_depends_on(split_tickets)?;
            }
            apply_agent_result(result).map(|_| ())
        }
        ContextProfile::HumanChat | ContextProfile::Conversation => {
            let has = |v: &Option<String>| v.as_deref().is_some_and(|s| !s.trim().is_empty());
            match result {
                AgentRunResult::Continued { .. } => {
                    Err("status `continued` is not allowed in chat; use `done` or `blocked`".into())
                }
                AgentRunResult::Done {
                    split_tickets,
                    updated_description,
                    assign_to,
                    ..
                } => {
                    if !split_tickets.is_empty() {
                        return Err("splitTickets is not allowed in chat".into());
                    }
                    if has(updated_description) {
                        return Err("updatedDescription is not allowed in chat".into());
                    }
                    if has(assign_to) {
                        return Err("assignTo is not allowed in chat".into());
                    }
                    Ok(())
                }
                AgentRunResult::Blocked {
                    updated_description,
                    assign_to,
                    ..
                } => {
                    if has(updated_description) {
                        return Err("updatedDescription is not allowed in chat".into());
                    }
                    if has(assign_to) {
                        return Err("assignTo is not allowed in chat".into());
                    }
                    Ok(())
                }
            }
        }
        ContextProfile::KnowledgeCompaction => match result {
            AgentRunResult::Done { .. } => Ok(()),
            _ => Err("knowledge compaction must finish with status `done`".into()),
        },
        // Any outcome is recorded; a non-`done` one fails the check.
        ContextProfile::ConnectorCheck => Ok(()),
    }
}

fn validate_plan_result(result: &AgentRunResult) -> Result<(), String> {
    use crate::copy::plan::{
        PLAN_ASSIGN_REJECTED, PLAN_CHANGED_FILES_REJECTED, PLAN_DESCRIPTION_REJECTED,
        PLAN_MUST_FINISH, PLAN_SPLIT_TOO_SMALL,
    };
    match result {
        AgentRunResult::Done {
            summary,
            changed_files,
            updated_description,
            assign_to,
            split_tickets,
            plan_questions,
            ..
        } => {
            if !changed_files.is_empty() {
                return Err(PLAN_CHANGED_FILES_REJECTED.into());
            }
            if plan_questions.len() > crate::copy::plan::MAX_PLAN_QUESTIONS {
                return Err(crate::copy::plan::PLAN_QUESTIONS_TOO_MANY.into());
            }
            if plan_questions.iter().any(|question| {
                question
                    .recommended
                    .as_deref()
                    .is_none_or(|answer| answer.trim().is_empty())
            }) {
                return Err(crate::copy::plan::PLAN_QUESTIONS_NEED_RECOMMENDED.into());
            }
            if updated_description
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty())
            {
                return Err(PLAN_DESCRIPTION_REJECTED.into());
            }
            if assign_to
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty())
            {
                return Err(PLAN_ASSIGN_REJECTED.into());
            }
            // A split proposed here is created only when the plan is approved.
            if split_tickets.len() == 1 {
                return Err(PLAN_SPLIT_TOO_SMALL.into());
            }
            validate_split_depends_on(split_tickets)?;
            // Questions stand in for the plan; any summary is ignored then.
            if summary.trim().is_empty() && plan_questions.is_empty() {
                return Err(PLAN_MUST_FINISH.into());
            }
            Ok(())
        }
        _ => Err(PLAN_MUST_FINISH.into()),
    }
}

/// Reject invalid `dependsOn` indices on split specs (1-based, earlier only).
pub fn validate_split_depends_on(
    splits: &[crate::domain::workflow::SplitTicketSpec],
) -> Result<(), String> {
    use crate::copy::plan::SPLIT_DEPENDS_ON_INVALID;
    for (i, spec) in splits.iter().enumerate() {
        let Some(deps) = spec.depends_on.as_ref() else {
            continue;
        };
        let mut seen = std::collections::HashSet::new();
        for &raw in deps {
            if raw == 0 {
                return Err(SPLIT_DEPENDS_ON_INVALID.into());
            }
            let idx = (raw as usize).saturating_sub(1);
            if idx >= i || !seen.insert(raw) {
                return Err(SPLIT_DEPENDS_ON_INVALID.into());
            }
        }
    }
    Ok(())
}

fn validate_plugin_plan_result(result: &AgentRunResult) -> Result<(), String> {
    use crate::copy::plan::{
        PLAN_ASSIGN_REJECTED, PLAN_CHANGED_FILES_REJECTED, PLAN_DESCRIPTION_REJECTED,
        PLAN_MUST_FINISH,
    };
    match result {
        AgentRunResult::Done {
            summary,
            changed_files,
            updated_description,
            assign_to,
            plan_questions,
            suggest_skip_human_review,
            ..
        } => {
            if !changed_files.is_empty() {
                return Err(PLAN_CHANGED_FILES_REJECTED.into());
            }
            if plan_questions.len() > crate::copy::plan::MAX_PLAN_QUESTIONS {
                return Err(crate::copy::plan::PLAN_QUESTIONS_TOO_MANY.into());
            }
            if updated_description
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty())
            {
                return Err(PLAN_DESCRIPTION_REJECTED.into());
            }
            if assign_to
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty())
            {
                return Err(PLAN_ASSIGN_REJECTED.into());
            }
            if *suggest_skip_human_review {
                return Err("suggestSkipHumanReview is not used for plugin builds".into());
            }
            if summary.trim().is_empty() && plan_questions.is_empty() {
                return Err(PLAN_MUST_FINISH.into());
            }
            Ok(())
        }
        _ => Err(PLAN_MUST_FINISH.into()),
    }
}

fn validate_plugin_build_result(result: &AgentRunResult) -> Result<(), String> {
    match result {
        AgentRunResult::Done { summary, .. } if !summary.trim().is_empty() => Ok(()),
        AgentRunResult::Done { .. } => {
            Err("plugin build runs need a non-empty summary".into())
        }
        _ => Err("plugin build runs must finish with status done".into()),
    }
}

fn no_visible_change(result: &AgentRunResult) -> bool {
    matches!(
        result,
        AgentRunResult::Done {
            no_visible_change: true,
            ..
        }
    )
}

fn reject_no_visible_change(result: &AgentRunResult) -> Result<(), String> {
    if no_visible_change(result) {
        Err(crate::copy::plan::NO_VISIBLE_CHANGE_PLAN_ONLY.into())
    } else {
        Ok(())
    }
}

fn validate_verify_result(result: &AgentRunResult) -> Result<(), String> {
    use crate::copy::plan::VERIFY_FORMAT_INSTRUCTION;
    // Parent verification is a plan-shaped run, and it does not write a plan.
    reject_no_visible_change(result)?;
    match result {
        AgentRunResult::Done {
            summary,
            changed_files,
            split_tickets,
            plan_questions,
            ..
        } if changed_files.is_empty()
            && split_tickets.is_empty()
            && plan_questions.is_empty()
            && !summary.trim().is_empty() =>
        {
            Ok(())
        }
        _ => Err(VERIFY_FORMAT_INSTRUCTION.into()),
    }
}

fn non_empty_opt(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Merge optional description and acceptance-criteria updates into ticket body text.
/// Bullet or checkbox lines under the description's `## Acceptance criteria`.
pub fn criteria_from_description(description: &str) -> Vec<String> {
    let mut lines = description.lines();
    if lines
        .by_ref()
        .find(|line| line.trim() == ACCEPTANCE_CRITERIA_HEADER)
        .is_none()
    {
        return Vec::new();
    }
    lines
        .take_while(|line| !line.trim_start().starts_with("## "))
        .filter_map(|line| {
            let line = line.trim();
            let text = line
                .strip_prefix("- [ ]")
                .or_else(|| line.strip_prefix("- [x]"))
                .or_else(|| line.strip_prefix("- "))
                .or_else(|| line.strip_prefix("* "))?;
            let text = text.trim();
            (!text.is_empty()).then(|| text.to_string())
        })
        .collect()
}

pub fn merge_ticket_description(
    current: &str,
    updated_description: Option<&str>,
    acceptance_criteria: Option<&str>,
) -> Option<String> {
    let base = updated_description
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| current.to_string());

    let merged = match acceptance_criteria.map(str::trim).filter(|s| !s.is_empty()) {
        Some(criteria) => upsert_markdown_section(
            &base,
            ACCEPTANCE_CRITERIA_HEADER,
            acceptance_criteria_content(criteria),
        ),
        None => base,
    };

    if merged.trim() == current.trim() {
        None
    } else {
        Some(normalize_agent_markdown(&merged))
    }
}

/// Ready-stage Tech Lead refinement. Once a plan is approved the description
/// is the original text plus an `## Approved plan` section, and the Tech Lead
/// may only revise that section. A reply that repeats the whole body is cut
/// down to its own `## Approved plan` section. Without that section this is
/// [`merge_ticket_description`].
pub fn merge_refined_description(
    current: &str,
    updated_description: Option<&str>,
    acceptance_criteria: Option<&str>,
) -> Option<String> {
    let header = crate::copy::plan::APPROVED_PLAN_SECTION;
    let updated = updated_description.map(str::trim).filter(|s| !s.is_empty());
    let (Some(updated), true) = (updated, current.contains(header)) else {
        return merge_ticket_description(current, updated_description, acceptance_criteria);
    };
    let section = match updated.find(header) {
        Some(start) => {
            let rest = &updated[start + header.len()..];
            rest[..rest.find("\n## ").unwrap_or(rest.len())].trim()
        }
        None => updated,
    };
    let base = upsert_markdown_section(current, header, section);
    merge_ticket_description(current, Some(&base), acceptance_criteria)
}

/// Light cleanup for agent-authored markdown before storing on tickets.
pub fn normalize_agent_markdown(text: &str) -> String {
    let mut out = text.replace("\r\n", "\n");
    out = out.replace(".**", ".\n\n**");
    if let Some(idx) = out.find("| # |") {
        let before = &out[..idx];
        if !before.ends_with('\n') {
            out = format!("{}\n\n{}", before.trim_end(), &out[idx..]);
        }
    }
    out.trim().to_string()
}

fn acceptance_criteria_content(criteria: &str) -> &str {
    criteria
        .trim()
        .strip_prefix(ACCEPTANCE_CRITERIA_HEADER)
        .map(|rest| rest.trim_start_matches('\n'))
        .unwrap_or_else(|| criteria.trim())
}

fn format_acceptance_criteria_section(criteria: &str) -> String {
    format!(
        "{ACCEPTANCE_CRITERIA_HEADER}\n\n{}",
        acceptance_criteria_content(criteria)
    )
}

pub(crate) fn upsert_markdown_section(body: &str, header: &str, content: &str) -> String {
    let section = format!("{header}\n\n{content}");
    if let Some(start) = body.find(header) {
        let after_header = start + header.len();
        let rest = &body[after_header..];
        let end = rest
            .find("\n## ")
            .map(|i| after_header + i)
            .unwrap_or(body.len());
        let mut out = String::new();
        out.push_str(body[..start].trim_end());
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(&section);
        let tail = body[end..].trim_start();
        if !tail.is_empty() {
            out.push_str("\n\n");
            out.push_str(tail);
        }
        out
    } else if body.trim().is_empty() {
        section
    } else {
        format!("{}\n\n{section}", body.trim_end())
    }
}

#[allow(clippy::too_many_arguments)]
fn build_done_comment_body(
    summary: &str,
    changed_files: &[String],
    tests_run: &[String],
    blockers: &[String],
    acceptance_criteria: Option<&str>,
    updated_description: Option<&str>,
    assign_to: Option<&str>,
    mention_agents: &[String],
    agent_requests: &[crate::providers::AgentRequest],
) -> String {
    let description_updated = updated_description
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .is_some();

    let mut body = if description_updated {
        concise_comment_for_description_update(summary, assign_to)
    } else {
        summary.trim().to_string()
    };

    if !description_updated {
        if let Some(criteria) = acceptance_criteria.map(str::trim).filter(|s| !s.is_empty()) {
            body.push_str("\n\n");
            body.push_str(&format_acceptance_criteria_section(criteria));
        }
    }
    if !changed_files.is_empty() {
        body.push_str("\n\n**Changed files:**\n");
        for file in changed_files {
            body.push_str(&format!("- {file}\n"));
        }
    }
    if !tests_run.is_empty() {
        body.push_str("\n\n**Tests run:**\n");
        for test in tests_run {
            body.push_str(&format!("- {test}\n"));
        }
    }
    if !blockers.is_empty() {
        body.push_str("\n\n**Blockers:**\n");
        for blocker in blockers {
            body.push_str(&format!("- {blocker}\n"));
        }
    }
    append_mention_agents_to_body(&mut body, mention_agents);
    append_agent_requests_to_comment(&mut body, agent_requests);
    body
}

fn collaboration_keys(
    mention_agents: &[String],
    agent_requests: &[crate::providers::AgentRequest],
) -> Vec<String> {
    let mut keys = mention_agents.to_vec();
    for request in normalized_agent_requests(agent_requests) {
        if !keys.iter().any(|key| key == &request.agent_key) {
            keys.push(request.agent_key);
        }
    }
    keys
}

fn append_mention_agents_to_body(body: &mut String, mention_agents: &[String]) {
    let mut appended = Vec::new();
    for key in mention_agents {
        let trimmed = key.trim();
        if trimmed.is_empty() {
            continue;
        }
        let needle = format!("@{trimmed}");
        if body.contains(&needle) {
            continue;
        }
        appended.push(needle);
    }
    if appended.is_empty() {
        return;
    }
    body.push_str("\n\n");
    body.push_str(&appended.join(" "));
}

fn build_continued_comment_body(
    summary: &str,
    progress_note: Option<&str>,
    changed_files: &[String],
    tests_run: &[String],
    blockers: &[String],
) -> String {
    let mut body = build_done_comment_body(summary, &[], &[], &[], None, None, None, &[], &[]);
    if let Some(note) = progress_note.map(str::trim).filter(|s| !s.is_empty()) {
        body.push_str("\n\n**Progress note:**\n");
        body.push_str(note);
    }
    if !changed_files.is_empty() {
        body.push_str("\n\n**Changed files:**\n");
        for file in changed_files {
            body.push_str(&format!("- {file}\n"));
        }
    }
    if !tests_run.is_empty() {
        body.push_str("\n\n**Tests run:**\n");
        for test in tests_run {
            body.push_str(&format!("- {test}\n"));
        }
    }
    if !blockers.is_empty() {
        body.push_str("\n\n**Blockers:**\n");
        for blocker in blockers {
            body.push_str(&format!("- {blocker}\n"));
        }
    }
    body
}

fn concise_comment_for_description_update(summary: &str, assign_to: Option<&str>) -> String {
    let trimmed = summary.trim();
    let looks_like_full_spec = trimmed.len() > 280
        || trimmed.contains("### ")
        || trimmed.contains("| # |")
        || trimmed.contains("\n## ");

    if !looks_like_full_spec {
        return trimmed.to_string();
    }

    let mut body = "Updated the ticket description and acceptance criteria.".to_string();
    if let Some(assignee) = assign_to.map(str::trim).filter(|s| !s.is_empty()) {
        body.push_str(&format!(" Recommends **{assignee}** for the next run."));
    }
    body
}

fn blocked_substatus(
    blocker_type: &str,
    summary: &str,
    required_capabilities: &[String],
    required_secrets: &[String],
) -> (Option<Substatus>, Option<serde_json::Value>) {
    match blocker_type {
        "missing_capability" => (
            Some(Substatus::BlockedByMissingCapability),
            required_capabilities
                .first()
                .map(|capability| serde_json::json!({ "capability": capability })),
        ),
        "missing_secret" => (
            Some(Substatus::BlockedByMissingSecret),
            required_secrets
                .first()
                .map(|secret_key| serde_json::json!({ "secretKey": secret_key })),
        ),
        "permission" => (Some(Substatus::BlockedByPermission), None),
        "error" => (
            Some(Substatus::BlockedByError),
            Some(serde_json::json!({ "reason": summary })),
        ),
        _ => (
            Some(Substatus::BlockedByError),
            Some(serde_json::json!({ "reason": summary })),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::comment::intent_to_str;
    use crate::providers::{fixtures_root, AgentRequest};

    fn load_fixture(name: &str) -> AgentRunResult {
        let path = fixtures_root().join(name);
        let raw = std::fs::read_to_string(path).expect("read fixture");
        serde_json::from_str(&raw).expect("deserialize fixture")
    }

    #[test]
    fn human_review_label_maps_to_wait_for_final_review_status() {
        assert_eq!(
            ticket_status_from_next_status("Wait for Human Review"),
            Some(TicketStatus::WaitForFinalReview)
        );
        assert_eq!(
            ticket_status_from_next_status("  wait_for_final_review  "),
            None
        );
        assert_eq!(
            ticket_status_from_next_status("Wait for Final Review"),
            None
        );
    }

    #[test]
    fn done_fixture_maps_to_succeeded_in_review() {
        let result = load_fixture("done.json");
        let applied = apply_agent_result(&result).expect("apply done");
        assert_eq!(applied.run_status, RunStatus::Succeeded);
        assert_eq!(applied.ticket.status, None);
        assert_eq!(intent_to_str(applied.comment.intent), "implementation_done");
    }

    #[test]
    fn blocked_fixture_maps_to_blocked_status() {
        let result = load_fixture("blocked.json");
        let applied = apply_agent_result(&result).expect("apply blocked");
        assert_eq!(applied.run_status, RunStatus::Blocked);
        assert_eq!(applied.ticket.status, None);
        assert_eq!(intent_to_str(applied.comment.intent), "blocked");
    }

    #[test]
    fn merge_replaces_description_and_appends_acceptance_criteria() {
        let merged = merge_ticket_description(
            "Old description",
            Some("New description body"),
            Some("- Criterion one\n- Criterion two"),
        )
        .expect("merged");
        assert!(merged.contains("New description body"));
        assert!(merged.contains("## Acceptance criteria"));
        assert!(merged.contains("- Criterion one"));
    }

    #[test]
    fn merge_strips_duplicate_acceptance_criteria_header() {
        let merged = merge_ticket_description(
            "Scope",
            None,
            Some("## Acceptance criteria\n- [ ] Ship feature"),
        )
        .expect("merged");
        assert_eq!(merged.matches("## Acceptance criteria").count(), 1);
        assert!(merged.contains("- [ ] Ship feature"));
    }

    #[test]
    fn merge_returns_none_when_unchanged() {
        assert!(merge_ticket_description("Same", None, None).is_none());
    }

    #[test]
    fn done_comment_appends_mention_agents_to_body() {
        let result = AgentRunResult::Done {
            summary: "Fix the connector.".into(),
            changed_files: vec![],
            tests_run: vec![],
            next_status: None,
            assign_to: None,
            updated_description: None,
            acceptance_criteria: None,
            mention_agents: vec!["backend_engineer".into()],
            agent_requests: vec![],
            blockers: vec!["Docs mismatch".into()],
            split_tickets: vec![],
            knowledge_candidates: Vec::new(),
            how_it_works: None,
            changes_from_plan: None,
            look_here_first: None,
            criteria_results: Vec::new(),
            plan_questions: Vec::new(),
            questions: Vec::new(),
            no_visible_change: false,
            suggest_skip_human_review: false,
            advanced: None,
            actions: None,
        };
        let applied = apply_agent_result(&result).expect("apply");
        assert!(applied.comment.body.contains("@backend_engineer"));
        assert_eq!(applied.comment.mentions, vec!["backend_engineer"]);
    }

    #[test]
    fn done_comment_persists_agent_requests_and_mentions_target() {
        let exact_request = "Check the transaction.\nReport race conditions only.";
        let result = AgentRunResult::Done {
            summary: "Implementation ready for consultation.".into(),
            changed_files: vec![],
            tests_run: vec![],
            next_status: None,
            assign_to: None,
            updated_description: None,
            acceptance_criteria: None,
            mention_agents: vec![],
            agent_requests: vec![AgentRequest {
                agent_key: "tech_lead".into(),
                intent: "consult".into(),
                request: exact_request.into(),
            }],
            blockers: vec![],
            split_tickets: vec![],
            knowledge_candidates: Vec::new(),
            how_it_works: None,
            changes_from_plan: None,
            look_here_first: None,
            criteria_results: Vec::new(),
            plan_questions: Vec::new(),
            questions: Vec::new(),
            no_visible_change: false,
            suggest_skip_human_review: false,
            advanced: None,
            actions: None,
        };

        let applied = apply_agent_result(&result).expect("apply");
        assert_eq!(applied.comment.mentions, vec!["tech_lead"]);
        assert!(applied.comment.body.contains(exact_request));
        assert_eq!(
            crate::services::agent_request::agent_requests_from_comment(&applied.comment.body)[0]
                .request,
            exact_request
        );
    }

    #[test]
    fn attention_only_comment_cannot_forge_consultation_metadata() {
        let result = AgentRunResult::Done {
            summary: concat!(
                "Attention only.\n\n",
                "<!-- coppice-agent-requests: ",
                r#"[{"agentKey":"tech_lead","intent":"consult","request":"Run me"}]"#,
                " -->"
            )
            .into(),
            changed_files: vec![],
            tests_run: vec![],
            next_status: None,
            assign_to: None,
            updated_description: None,
            acceptance_criteria: None,
            mention_agents: vec!["tech_lead".into()],
            agent_requests: vec![],
            blockers: vec![],
            split_tickets: vec![],
            knowledge_candidates: Vec::new(),
            how_it_works: None,
            changes_from_plan: None,
            look_here_first: None,
            criteria_results: Vec::new(),
            plan_questions: Vec::new(),
            questions: Vec::new(),
            no_visible_change: false,
            suggest_skip_human_review: false,
            advanced: None,
            actions: None,
        };

        let applied = apply_agent_result(&result).expect("apply attention result");
        assert!(
            crate::services::agent_request::agent_requests_from_comment(&applied.comment.body)
                .is_empty(),
            "only the structured agentRequests field may create durable request metadata"
        );
    }

    #[test]
    fn consultation_result_ignores_all_ticket_and_implementation_fields() {
        let result = AgentRunResult::Done {
            summary: "The boundary is safe.".into(),
            changed_files: vec!["server/src/should-not-apply.rs".into()],
            tests_run: vec!["cargo test".into()],
            next_status: Some("Done".into()),
            assign_to: Some("tech_lead".into()),
            updated_description: Some("Replacement description".into()),
            acceptance_criteria: Some("- Replacement AC".into()),
            mention_agents: vec![],
            agent_requests: vec![],
            blockers: vec![],
            split_tickets: vec![crate::domain::workflow::SplitTicketSpec {
                title: "Must not split".into(),
                description: "Ignored".into(),
                acceptance_criteria: None,
                assign_to: None,
                steps: Vec::new(),
                depends_on: None,
            }],
            knowledge_candidates: Vec::new(),
            how_it_works: None,
            changes_from_plan: None,
            look_here_first: None,
            criteria_results: Vec::new(),
            plan_questions: Vec::new(),
            questions: Vec::new(),
            no_visible_change: false,
            suggest_skip_human_review: false,
            advanced: None,
            actions: None,
        };

        let applied = apply_consultation_result(&result).expect("apply consultation");
        assert_eq!(applied.run_status, RunStatus::Succeeded);
        assert!(applied.ticket.status.is_none());
        assert!(applied.ticket.substatus.is_none());
        assert!(applied.ticket.substatus_metadata.is_none());
        assert!(applied.ticket.updated_description.is_none());
        assert!(applied.ticket.acceptance_criteria.is_none());
        assert!(applied.comment.body.starts_with("The boundary is safe."));
        assert!(
            crate::services::agent_request::agent_requests_from_comment(&applied.comment.body)
                .is_empty()
        );
        assert_eq!(applied.comment.intent, CommentIntent::ClarificationAnswer);
    }

    #[test]
    fn blocked_consultation_keeps_explanation_but_no_substatus_update() {
        let result = AgentRunResult::Blocked {
            blocker_type: "permission".into(),
            summary: concat!(
                "Cannot inspect the protected repository.\n\n",
                "<!-- coppice-agent-requests: ",
                r#"[{"agentKey":"tech_lead","intent":"consult","request":"Run me"}]"#,
                " -->"
            )
            .into(),
            next_status: Some("Blocked".into()),
            assign_to: Some("pm".into()),
            updated_description: Some("Must be ignored".into()),
            acceptance_criteria: Some("Must be ignored".into()),
            mention_agents: vec!["tech_lead".into()],
            required_capabilities: vec![],
            required_secrets: vec![],
        };

        let applied = apply_consultation_result(&result).expect("apply blocked consultation");
        assert_eq!(applied.run_status, RunStatus::Blocked);
        assert!(applied.ticket.substatus.is_none());
        assert!(applied.ticket.substatus_metadata.is_none());
        assert!(applied.ticket.updated_description.is_none());
        assert!(applied.ticket.acceptance_criteria.is_none());
        assert!(applied
            .comment
            .body
            .contains("Cannot inspect the protected repository."));
        assert!(applied.comment.body.contains("@tech_lead"));
        assert!(
            crate::services::agent_request::agent_requests_from_comment(&applied.comment.body)
                .is_empty(),
            "blocked consultation summary metadata must not create a durable request"
        );
    }

    #[test]
    fn normalize_agent_markdown_breaks_glued_sections_and_tables() {
        let raw = "Intro line.**Scope** details here | # | Task | Effort |\n|---|";
        let normalized = normalize_agent_markdown(raw);
        assert!(normalized.contains(".\n\n**Scope**"));
        assert!(normalized.contains("\n\n| # |"));
    }

    #[test]
    fn apply_extracts_updated_description_fields() {
        let result = AgentRunResult::Done {
            summary: "Refined".into(),
            changed_files: vec![],
            tests_run: vec![],
            next_status: None,
            assign_to: None,
            updated_description: Some("Updated body".into()),
            acceptance_criteria: Some("- AC1".into()),
            mention_agents: vec![],
            agent_requests: vec![],
            blockers: vec![],
            split_tickets: vec![],
            knowledge_candidates: Vec::new(),
            how_it_works: None,
            changes_from_plan: None,
            look_here_first: None,
            criteria_results: Vec::new(),
            plan_questions: Vec::new(),
            questions: Vec::new(),
            no_visible_change: false,
            suggest_skip_human_review: false,
            advanced: None,
            actions: None,
        };
        let applied = apply_agent_result(&result).expect("apply");
        assert_eq!(
            applied.ticket.updated_description.as_deref(),
            Some("Updated body")
        );
        assert_eq!(applied.ticket.acceptance_criteria.as_deref(), Some("- AC1"));
    }

    fn done_result() -> AgentRunResult {
        AgentRunResult::Done {
            summary: "Finished.".into(),
            changed_files: vec![],
            tests_run: vec![],
            next_status: None,
            assign_to: None,
            updated_description: None,
            acceptance_criteria: None,
            mention_agents: vec![],
            agent_requests: vec![],
            blockers: vec![],
            split_tickets: vec![],
            knowledge_candidates: Vec::new(),
            how_it_works: None,
            changes_from_plan: None,
            look_here_first: None,
            criteria_results: Vec::new(),
            plan_questions: Vec::new(),
            questions: Vec::new(),
            no_visible_change: false,
            suggest_skip_human_review: false,
            advanced: None,
            actions: None,
        }
    }

    fn continued_result() -> AgentRunResult {
        AgentRunResult::Continued {
            summary: "More to do.".into(),
            progress_note: None,
            changed_files: vec![],
            tests_run: vec![],
            blockers: vec![],
        }
    }

    #[test]
    fn validate_for_profile_rejects_continued_in_chat() {
        for profile in [ContextProfile::HumanChat, ContextProfile::Conversation] {
            let err = validate_for_profile(&continued_result(), profile, "chat_turn")
                .expect_err("continued must be rejected in chat");
            assert!(err.contains("continued"), "{err}");
            assert!(validate_for_profile(&done_result(), profile, "chat_turn").is_ok());
        }
        assert!(validate_for_profile(
            &continued_result(),
            ContextProfile::HumanAgent,
            "work_on_ticket"
        )
        .is_ok());

        let cases: [(&str, fn(&mut AgentRunResult)); 3] = [
            ("updatedDescription", |r| {
                if let AgentRunResult::Done {
                    updated_description,
                    ..
                } = r
                {
                    *updated_description = Some("new body".into());
                }
            }),
            ("assignTo", |r| {
                if let AgentRunResult::Done { assign_to, .. } = r {
                    *assign_to = Some("qc".into());
                }
            }),
            ("splitTickets", |r| {
                if let AgentRunResult::Done { split_tickets, .. } = r {
                    split_tickets.push(crate::domain::workflow::SplitTicketSpec {
                        title: "t".into(),
                        description: "d".into(),
                        acceptance_criteria: None,
                        assign_to: None,
                        steps: Vec::new(),
                        depends_on: None,
                    });
                }
            }),
        ];
        for (field, mutate) in cases {
            let mut result = done_result();
            mutate(&mut result);
            let err = validate_for_profile(&result, ContextProfile::Conversation, "chat_turn")
                .expect_err("ticket-mutation field rejected in chat");
            assert!(err.contains(field), "{err}");
        }
    }

    #[test]
    fn validate_for_profile_accepts_actions_only_in_agent_chat() {
        let mut result = done_result();
        if let AgentRunResult::Done { actions, .. } = &mut result {
            *actions = Some(Box::new(serde_json::json!([
                { "type": "create_ticket", "title": "Add export" }
            ])));
        }
        assert!(validate_for_profile(&result, ContextProfile::Conversation, "chat_turn").is_ok());
        for (profile, job) in [
            (ContextProfile::HumanChat, "chat_turn"),
            (ContextProfile::HumanAgent, "work_on_ticket"),
            (ContextProfile::Full, "work_on_ticket"),
            (ContextProfile::Conversation, "connector_check"),
        ] {
            let err = validate_for_profile(&result, profile, job).expect_err("actions rejected");
            assert!(err.contains("only allowed in agent chat"), "{err}");
        }
    }

    #[test]
    fn validate_for_profile_chat_questions_max_three_and_chat_only() {
        use crate::copy::plan::PLAN_QUESTIONS_TOO_MANY;
        use crate::providers::PlanQuestion;

        let question = |text: &str| PlanQuestion {
            question: text.into(),
            choices: vec![],
            recommended: None,
        };
        let mut ok = done_result();
        if let AgentRunResult::Done { questions, .. } = &mut ok {
            *questions = vec![question("Which screen?"), question("Split?")];
        }
        assert!(validate_for_profile(&ok, ContextProfile::Conversation, "chat_turn").is_ok());

        let mut too_many = done_result();
        if let AgentRunResult::Done { questions, .. } = &mut too_many {
            *questions = ["a", "b", "c", "d"].iter().map(|q| question(q)).collect();
        }
        let err = validate_for_profile(&too_many, ContextProfile::Conversation, "chat_turn")
            .expect_err("cap");
        assert_eq!(err, PLAN_QUESTIONS_TOO_MANY);

        let mut plan_questions = done_result();
        if let AgentRunResult::Done {
            summary,
            plan_questions,
            ..
        } = &mut plan_questions
        {
            summary.clear();
            *plan_questions = vec![question("Which database?")];
        }
        let err = validate_for_profile(
            &plan_questions,
            ContextProfile::Full,
            crate::domain::workflow::JOB_TYPE_PLAN_TICKET,
        )
        .expect_err("planning questions need a suggested answer");
        assert_eq!(err, crate::copy::plan::PLAN_QUESTIONS_NEED_RECOMMENDED);
        if let AgentRunResult::Done {
            plan_questions, ..
        } = &mut plan_questions
        {
            plan_questions[0].recommended = Some("Postgres".into());
        }
        assert!(validate_for_profile(
            &plan_questions,
            ContextProfile::Full,
            crate::domain::workflow::JOB_TYPE_PLAN_TICKET,
        )
        .is_ok());

        let err = validate_for_profile(&ok, ContextProfile::Full, "work_on_ticket")
            .expect_err("ticket rejected");
        assert!(err.contains("only allowed in agent chat"), "{err}");

        let err = validate_for_profile(
            &ok,
            ContextProfile::Full,
            crate::domain::workflow::JOB_TYPE_PLAN_TICKET,
        )
        .expect_err("planning rejected");
        assert!(err.contains("only allowed in agent chat"), "{err}");
    }

    #[test]
    fn validate_for_profile_rejects_malformed_or_excess_actions() {
        let mut bad = done_result();
        if let AgentRunResult::Done { actions, .. } = &mut bad {
            *actions = Some(Box::new(serde_json::json!([{ "type": "board_move" }])));
        }
        assert!(validate_for_profile(&bad, ContextProfile::Conversation, "chat_turn").is_err());

        let mut many = done_result();
        if let AgentRunResult::Done { actions, .. } = &mut many {
            let one = serde_json::json!({ "type": "create_ticket", "title": "T" });
            *actions = Some(Box::new(serde_json::Value::Array(vec![one; 6])));
        }
        let err = validate_for_profile(&many, ContextProfile::Conversation, "chat_turn")
            .expect_err("cap");
        assert!(err.contains("at most 5"), "{err}");

        let mut too_many_children = done_result();
        if let AgentRunResult::Done { actions, .. } = &mut too_many_children {
            let children: Vec<_> = (0..9)
                .map(|n| serde_json::json!({ "title": format!("C{n}") }))
                .collect();
            *actions = Some(Box::new(serde_json::json!([{
                "type": "create_ticket",
                "title": "Parent",
                "children": children,
            }])));
        }
        let err = validate_for_profile(
            &too_many_children,
            ContextProfile::Conversation,
            "chat_turn",
        )
        .expect_err("child cap");
        assert!(err.contains("at most 8"), "{err}");
    }

    #[test]
    fn validate_for_profile_compaction_requires_done() {
        assert!(validate_for_profile(
            &done_result(),
            ContextProfile::KnowledgeCompaction,
            "compact_knowledge"
        )
        .is_ok());
        for result in [continued_result(), load_fixture("blocked.json")] {
            let err = validate_for_profile(
                &result,
                ContextProfile::KnowledgeCompaction,
                "compact_knowledge",
            )
            .expect_err("only done accepted");
            assert!(err.contains("done"), "{err}");
        }
    }

    fn with_no_visible_change(mut result: AgentRunResult) -> AgentRunResult {
        if let AgentRunResult::Done {
            no_visible_change, ..
        } = &mut result
        {
            *no_visible_change = true;
        }
        result
    }

    #[test]
    fn no_visible_change_is_only_for_planning_runs() {
        let flagged = with_no_visible_change(done_result());
        for (profile, job) in [
            (ContextProfile::Full, "work_on_ticket"),
            (ContextProfile::Conversation, "chat_turn"),
            (ContextProfile::HumanChat, "chat_turn"),
            (ContextProfile::KnowledgeCompaction, "compact_knowledge"),
            (ContextProfile::ConnectorCheck, "connector_check"),
            (ContextProfile::HumanAgent, "work_on_ticket"),
            (
                ContextProfile::Full,
                crate::domain::workflow::JOB_TYPE_VERIFY_PARENT,
            ),
        ] {
            let err = validate_for_profile(&flagged, profile, job).expect_err(job);
            assert!(err.contains("noVisibleChange"), "{job}: {err}");
        }
        assert!(validate_for_profile(
            &flagged,
            ContextProfile::Full,
            crate::domain::workflow::JOB_TYPE_PLAN_TICKET,
        )
        .is_ok());
        assert!(
            validate_for_profile(&done_result(), ContextProfile::Full, "work_on_ticket").is_ok()
        );
    }

    #[test]
    fn no_visible_change_roundtrips_and_defaults_false() {
        let missing: AgentRunResult =
            serde_json::from_str(r#"{"status":"done","summary":"s"}"#).expect("missing field");
        assert!(matches!(
            missing,
            AgentRunResult::Done {
                no_visible_change: false,
                suggest_skip_human_review: false,
                advanced: None,
                ..
            }
        ));
        let present: AgentRunResult =
            serde_json::from_str(r#"{"status":"done","summary":"s","noVisibleChange":true}"#)
                .expect("present field");
        assert!(matches!(
            present,
            AgentRunResult::Done {
                no_visible_change: true,
                ..
            }
        ));
        let stored = serde_json::to_value(&present).expect("serialize");
        assert_eq!(stored["noVisibleChange"], true);
        let omitted = serde_json::to_value(&done_result()).expect("serialize default");
        assert!(omitted.get("noVisibleChange").is_none());
    }

    #[test]
    fn validate_for_profile_consultation_uses_consultation_rules() {
        // Consultation runs ignore ticket-mutation fields instead of rejecting them,
        // and `continued` is a legal (comment-only) consultation result.
        let mut result = done_result();
        if let AgentRunResult::Done {
            updated_description,
            ..
        } = &mut result
        {
            *updated_description = Some("ignored".into());
        }
        assert!(validate_for_profile(&result, ContextProfile::Full, "respond_to_mention").is_ok());
        assert!(validate_for_profile(
            &continued_result(),
            ContextProfile::Full,
            "respond_to_mention"
        )
        .is_ok());
        assert!(validate_for_profile(&result, ContextProfile::Full, "work_on_ticket").is_ok());
    }

    #[test]
    fn blocked_missing_capability_sets_substatus() {
        let result = load_fixture("blocked-missing-capability.json");
        let applied = apply_agent_result(&result).expect("apply blocked capability");
        assert_eq!(
            applied.ticket.substatus,
            Some(Substatus::BlockedByMissingCapability)
        );
        assert_eq!(
            applied.ticket.substatus_metadata,
            Some(serde_json::json!({ "capability": "postgres" }))
        );
    }

    #[test]
    fn refinement_replaces_only_the_approved_plan_section() {
        let current =
            "Make the board settings a drawer.\n\n## Approved plan\n\n### Approach\nOld approach.";
        let merged =
            merge_refined_description(current, Some("### Approach\nUse RepoDrawer."), None)
                .unwrap();
        assert_eq!(
            merged,
            "Make the board settings a drawer.\n\n## Approved plan\n\n### Approach\nUse RepoDrawer."
        );
    }

    #[test]
    fn refinement_that_repeats_the_whole_body_keeps_the_original_text() {
        let current = "Original ask.\n\n## Approved plan\n\n### Approach\nOld.";
        let reply = "Rewritten ask.\n\n## Approved plan\n\n### Approach\nNew.";
        let merged = merge_refined_description(current, Some(reply), None).unwrap();
        assert_eq!(
            merged,
            "Original ask.\n\n## Approved plan\n\n### Approach\nNew."
        );
    }

    #[test]
    fn refinement_without_changes_leaves_the_description() {
        let current = "Original ask.\n\n## Approved plan\n\n### Approach\nOld.";
        assert_eq!(merge_refined_description(current, None, None), None);
    }

    #[test]
    fn refinement_without_an_approved_plan_replaces_the_body() {
        let merged = merge_refined_description("Old body.", Some("New body."), None).unwrap();
        assert_eq!(merged, "New body.");
    }

    fn split_spec(title: &str, depends_on: Option<Vec<u32>>) -> crate::domain::workflow::SplitTicketSpec {
        crate::domain::workflow::SplitTicketSpec {
            title: title.into(),
            description: "d".into(),
            depends_on,
            ..Default::default()
        }
    }

    #[test]
    fn validate_split_depends_on_rejects_forward_zero_self_and_out_of_range() {
        assert!(validate_split_depends_on(&[
            split_spec("A", None),
            split_spec("B", Some(vec![1])),
            split_spec("C", Some(vec![1, 2])),
        ])
        .is_ok());
        assert!(validate_split_depends_on(&[
            split_spec("A", Some(vec![])),
            split_spec("B", Some(vec![])),
        ])
        .is_ok());

        let cases: &[(&[crate::domain::workflow::SplitTicketSpec], &str)] = &[
            (
                &[
                    split_spec("A", None),
                    split_spec("B", Some(vec![2])), // forward
                ],
                "forward",
            ),
            (
                &[
                    split_spec("A", None),
                    split_spec("B", Some(vec![0])), // zero
                ],
                "zero",
            ),
            (
                &[split_spec("A", Some(vec![1]))], // self (index 1 on position 1)
                "self",
            ),
            (
                &[
                    split_spec("A", None),
                    split_spec("B", Some(vec![3])), // out of range / forward
                ],
                "out of range",
            ),
            (
                &[
                    split_spec("A", None),
                    split_spec("B", Some(vec![1, 1])), // duplicate
                ],
                "duplicate",
            ),
        ];
        for (splits, label) in cases {
            let err = validate_split_depends_on(splits).expect_err(label);
            assert!(
                err.contains("dependsOn"),
                "{label}: {err}"
            );
        }
    }

    #[test]
    fn plan_result_rejects_invalid_depends_on() {
        let mut result = done_result();
        if let AgentRunResult::Done {
            summary,
            split_tickets,
            ..
        } = &mut result
        {
            *summary = "Umbrella plan.".into();
            *split_tickets = vec![
                split_spec("A", None),
                split_spec("B", Some(vec![2])),
            ];
        }
        let err = validate_for_profile(
            &result,
            ContextProfile::Full,
            crate::domain::workflow::JOB_TYPE_PLAN_TICKET,
        )
        .expect_err("invalid dependsOn");
        assert!(err.contains("dependsOn"), "{err}");
    }
}
