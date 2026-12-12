//! Copy for planning and Plan Review.
//!
//! Replace these strings word for word. The API sends them to the web app,
//! and planning runs store the plan from [`format_plan`] on `ticket_plans`.

/// Refused drag or status write into In Progress.
pub const PLAN_REQUIRED: &str =
    "Approve the plan, or turn on Skip planning, before moving this ticket to In Progress.";

/// Refused move into Ready without an approved plan or Skip planning.
pub const READY_REQUIRES_PLAN: &str =
    "Approve the plan before moving this ticket to Ready, or turn on Skip planning.";

/// Posted when no enabled PM can write the plan.
pub const NO_PM: &str =
    "No PM agent is available to write the plan. Add one in Agents, or turn on Skip planning.";

/// Posted when Ready has no Tech Lead to start. The ticket is not blocked.
pub const NO_TECH_LEAD: &str =
    "No Technical Lead agent is available, so this ticket stays in Ready without an assignee. Assign an agent to start work.";

/// Starting a plan from a column that is not Backlog or Ready.
pub const PLAN_START_WRONG_COLUMN: &str =
    "You can start a plan only from Backlog, or from Ready if the ticket has no plan yet.";

/// Posted when Ready has nobody to write the plan.
pub const NO_PLANNER: &str = "Assign an agent to this ticket to write the plan.";

/// Ask for changes while a planning run is still active.
pub const PLAN_ALREADY_RUNNING: &str =
    "The plan is still being written. Ask for changes once it's done.";

pub const APPROVE_ONLY_FROM_PLAN_REVIEW: &str =
    "You can approve a plan only while the ticket is in Plan Review.";

pub const NO_PLAN_YET: &str = "There's no plan to approve yet.";

pub const PLAN_STALE: &str =
    "The ticket changed after this plan was written. Ask for changes to get a new plan.";

pub const ASK_ONLY_FROM_PLAN_REVIEW: &str =
    "You can ask for plan changes only while the ticket is in Plan Review.";

pub const ASK_COMMENT_REQUIRED: &str = "Write what should change in the plan.";

/// System comment recorded when a human approves the plan.
pub const PLAN_APPROVED_NOTE: &str = "Plan approved.";

pub const IMPLEMENTATION_NOT_STARTED: &str =
    "The plan is approved, but work couldn't start. Check that the ticket has an assignee and its repository is ready.";

/// Posted when Skip planning cannot start work.
pub const WORK_NOT_STARTED: &str =
    "Work couldn't start. Check that the ticket has an assignee and its repository is ready.";

/// Posted when a plan run leaves files in its scratch worktree.
pub const PLAN_CHANGES_DISCARDED: &str =
    "The plan run changed some files. Coppice discarded them, and your ticket's code is unchanged.";

/// Choosing a design after the plan was approved.
pub const PLAN_DESIGN_FINAL: &str =
    "The plan is approved, so this design is final. To change it, add a comment on the ticket.";

/// Choosing from a set that newer options replaced.
pub const DESIGN_SUPERSEDED: &str =
    "Newer design options replaced these. Open the latest ones to choose.";

/// Change request recorded when a different design is chosen in Plan Review.
pub fn plan_design_change_note(label: &str, display_title: &str) -> String {
    format!("Update the plan to use design option {label}: {display_title}.")
}

pub const PLAN_HEADING: &str = "## Plan";
pub const APPROACH_HEADING: &str = "### Approach";
pub const STEPS_HEADING: &str = "### Steps";
pub const ACCEPTANCE_CRITERIA_HEADING: &str = "### Acceptance criteria";
pub const RISKS_HEADING: &str = "### Risks";
pub const OUT_OF_SCOPE_HEADING: &str = "### Out of scope";
pub const NONE: &str = "None.";
pub const FOLLOW_APPROACH_STEP: &str = "Follow the approach above.";
pub const EMPTY_APPROACH: &str = "No approach was written.";

pub const PLAN_TASK: &str =
    "Write a plan for this ticket. Do not edit files, commit, push, or create or change a branch.";

pub const PLAN_MUST_DO_HEADING: &str = "## Must do";

/// Ordered finish contract for every planning connector. Launch prompts point here.
pub const PLAN_MUST_DO: &str = "1. Read this file, then call `ticket_get` and `skill_load` for any skills you need before you draft.\n2. Write the plan in the format below. Do not edit files, commit, push, or create or change a branch.\n3. **Finish only with `result_submit`:** `status` `done`, full plan markdown in `summary`. Chat text, printed JSON, or a connector's native plan tool does not count — Coppice saves the plan only from `result_submit`.\n4. If `result_submit` returns errors, fix the payload and call it again before you stop.";

pub const PLAN_FORMAT_INSTRUCTION: &str = "Put the plan in `summary` when you call `result_submit` with status `done`. Use exactly this markdown:";

/// Criteria are the contract Human Review checks the finished change against.
pub const PLAN_CRITERIA_INSTRUCTION: &str = "Under Acceptance criteria, write each line as behavior a person can check, then how it's verified: a test, a command, or a manual check. If the ticket description has `## Acceptance criteria`, start from those.";

/// Diagrams support the written plan. They are not a substitute for it.
pub const PLAN_DIAGRAM_INSTRUCTION: &str = "When the ticket needs a flow, architecture, or data model, add one or two small diagrams as fenced mermaid code blocks. Skip diagrams otherwise. The written plan always stays.";

/// Added when the agent has the design skill. Guidance only: Plan Review does
/// not wait for a choice, and a person can ask for plan changes after picking.
pub const PLAN_DESIGN_INSTRUCTION: &str = "If this ticket changes what people see, load `design:design-ui-options` and publish 2–3 design options before you submit the plan, marking the one you recommend, then write the plan around it and say which one it is. Put a `{{design:<setId>}}` marker under the plan section that choice decides (for example under `## UI design`), so Plan Review shows the picker there. If this is not a revision and `design__list` already shows a selected option, write the plan around that one and don't publish new options. On a revision, the newest change request alone decides whether to republish: if it alters what people see, republish 2–3 options and write the plan around the new set's recommended option; if it only picks an option (\"Update the plan to use design option …\") or does not touch what people see, keep the current set and write the plan around `selectedDesign` in `ticket_get`. When the plan has no visible change, including after a change request drops the UI work, call `result_submit` with `noVisibleChange` set to true and do not publish options.";

/// Added when the agent has the technical design skill (planning only).
pub const PLAN_TECHNICAL_DESIGN_INSTRUCTION: &str = "If this plan makes a costly architecture, module-boundary, or dependency decision, load `design:design-technical-options` and follow its gate. When the gate passes, publish 2–3 structured options (kinds `architecture`, `module`, or `dependency`) with `recommendedReason` and an optional mermaid flowchart sketch, put a `{{design:<setId>}}` marker under the section that choice decides, and write the plan around the recommended option. At most two technical sets per plan. When the gate fails, pick one approach and list rejected alternatives one line each — do not publish a set.";

/// Planner hint. A human still decides at plan approval.
pub const PLAN_SKIP_REVIEW_INSTRUCTION: &str = "Set suggestSkipHumanReview to true only when the change is trivial: a small, low-risk edit such as copy, config, or a one-file fix with no behavior change. Leave it false when unsure.";

/// Added to work runs when the agent has the design skill.
pub const WORK_DESIGN_INSTRUCTION: &str = "If `ticket_get` returns `selectedDesign`, build that option. Read the HTML at its `path` for the layout when you can; otherwise follow its title and the plan.";

/// A person reviews the plan at Plan Review, so it has to fit on one screen.
/// Detail belongs to the Tech Lead and the implementer, not the plan.
pub const PLAN_LENGTH_INSTRUCTION: &str = "Keep the whole plan to about one screen for a human to review. Approach: at most 3 sentences. Steps: at most 8, each one line. Acceptance criteria: at most 6, each one line. Risks and Out of scope: one line each. Name a file, function, or test only where it decides the work; when you name a file, use its full repo-relative path. Leave implementation detail to the implementer.";

/// When and how a planning run may research, and how citations appear in the plan.
/// Planning runs only — verification must not include this.
pub const PLAN_RESEARCH_INSTRUCTION: &str = "Research only when the ticket touches an external API or service, adds a dependency, or is in an unfamiliar domain, or when there is a real \"which approach\" question. Routine tickets: no research. Order: `ticket_search` (history) → `knowledge_search` → web. At most 8 web fetches per planning run. Cite only sources you actually fetched in this run — never from memory. When a finding changes a decision, put a small `[n]` after that sentence (not inside fenced or inline code). Do not add a Research or Findings section. End the plan with one trailing block whose first line is `Sources · N web · M past tickets · checked <date>` (use `past ticket` when M is 1), then numbered lines `n. <url or ticket id> — <one-line finding>`.";

/// Above these, `result_submit` warns a planning run. The plan still saves.
pub const PLAN_MAX_STEPS: usize = 8;
pub const PLAN_MAX_CRITERIA: usize = 8;
pub const PLAN_MAX_WORDS: usize = 400;

pub fn plan_too_many_steps(count: usize) -> String {
    format!("The plan has {count} steps; keep it to {PLAN_MAX_STEPS} or fewer. Merge small steps and leave implementation detail to the implementer, or propose sub-tickets in `splitTickets`. Resubmit to replace this plan.")
}

pub fn plan_too_many_criteria(count: usize) -> String {
    format!("The plan has {count} acceptance criteria; keep it to {PLAN_MAX_CRITERIA} or fewer. Keep the ones a person checks at Human Review, or propose sub-tickets in `splitTickets`. Resubmit to replace this plan.")
}

pub fn plan_too_long(words: usize) -> String {
    format!("The plan is about {words} words; keep it under {PLAN_MAX_WORDS} so it fits on one screen. Drop signatures, line numbers, SQL, and code, and leave that detail to the implementer. Resubmit to replace this plan.")
}

pub const CHANGES_REQUESTED_HEADING: &str = "## Changes requested";

pub const PLAN_CHANGED_FILES_REJECTED: &str = "changedFiles is not allowed on a planning run.";

pub const NO_VISIBLE_CHANGE_PLAN_ONLY: &str = "noVisibleChange is only for planning runs.";
pub const PLAN_DESCRIPTION_REJECTED: &str = "updatedDescription is not allowed on a planning run.";
pub const PLAN_ASSIGN_REJECTED: &str = "assignTo is not allowed on a planning run.";
pub const PLAN_SPLIT_REJECTED: &str = "splitTickets is not allowed on a planning run.";
pub const PLAN_SPLIT_TOO_SMALL: &str =
    "A split needs at least 2 sub-tickets. Plan one ticket without splitTickets instead.";
pub const PLAN_MUST_FINISH: &str =
    "A planning run finishes with status `done` and the plan in `summary`.";

pub const PLAN_SPLIT_INSTRUCTION: &str = "If the work is too big for one ticket, you may also propose 2 or more sub-tickets in `splitTickets`, each with a title, a description, acceptance criteria, and short one-line `steps`. Optional `dependsOn` is a list of 1-based indices of earlier children (omit to chain on the previous child; `[]` for independent). They are created only when the plan is approved, each with its own approved plan. Then write this plan as the umbrella plan for the whole ticket.";

pub const SPLIT_DEPENDS_ON_INVALID: &str =
    "splitTickets dependsOn must list earlier children only (1-based indices, no zero, self, duplicates, or forward refs).";

/// System note when approving a plan creates its sub-tickets.
pub fn split_approved_note(count: usize) -> String {
    format!("Plan approved. Coppice created {count} sub-tickets in Backlog, each with its approved plan. Work happens on the sub-tickets.")
}

/// Approach line of a sub-ticket's plan.
pub fn child_plan_approach(parent_title: &str, description: &str) -> String {
    let description = description.trim();
    if description.is_empty() {
        format!("Part of \"{}\".", parent_title.trim())
    } else {
        format!("Part of \"{}\". {description}", parent_title.trim())
    }
}

/// The approved plan attached to a sub-ticket created at Plan Review.
pub fn child_plan(
    parent_title: &str,
    description: &str,
    steps: &[String],
    acceptance_criteria: Option<&str>,
) -> String {
    let mut out = format!(
        "{PLAN_HEADING}\n\n{APPROACH_HEADING}\n{}\n\n{STEPS_HEADING}\n",
        child_plan_approach(parent_title, description)
    );
    let steps: Vec<&str> = steps
        .iter()
        .map(|step| step.trim())
        .filter(|s| !s.is_empty())
        .collect();
    if steps.is_empty() {
        out.push_str(&format!("- [ ] {FOLLOW_APPROACH_STEP}\n"));
    }
    for step in steps {
        out.push_str(&format!("- [ ] {step}\n"));
    }
    let criteria: Vec<String> = acceptance_criteria
        .unwrap_or("")
        .lines()
        .map(|line| {
            let line = line.trim();
            let line = line
                .strip_prefix("- [ ]")
                .or_else(|| line.strip_prefix("- [x]"))
                .or_else(|| line.strip_prefix("- "))
                .or_else(|| line.strip_prefix("* "))
                .unwrap_or(line);
            line.trim().to_string()
        })
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect();
    if !criteria.is_empty() {
        out.push_str(&format!("\n{ACCEPTANCE_CRITERIA_HEADING}\n"));
        for criterion in criteria {
            out.push_str(&format!("- [ ] {criterion}\n"));
        }
    }
    out.push_str(&format!(
        "\n{RISKS_HEADING}\n{NONE}\n\n{OUT_OF_SCOPE_HEADING}\n{NONE}\n"
    ));
    out
}

/// Refused work start on a split parent.
pub const UMBRELLA_NO_WORK: &str = "This ticket was split into sub-tickets, so work happens on them. Verify this ticket once they're all Done and merged.";

pub const VERIFY_NOT_READY: &str =
    "You can verify this ticket once every sub-ticket is Done and merged.";

pub const VERIFY_NOT_A_PARENT: &str = "Only a ticket split at Plan Review can be verified.";

pub const VERIFY_ALREADY_RUNNING: &str = "Verification is already running.";

pub const VERIFY_TASK: &str = "Verify this parent ticket. Its work was split into the sub-tickets below, and each one is Done and merged. Check the parent's acceptance criteria against the merged code on the default branch. Do not edit files, commit, push, or create or change a branch.";

pub const VERIFY_FORMAT_INSTRUCTION: &str = "Call `result_submit` with status `done`, a short `summary` of what you checked, and `criteriaResults`: one entry per acceptance criterion with `met`, `not_met`, or `not_checked`, and one line of evidence naming the sub-ticket, commit, test, or file.";

pub const VERIFICATION_COMMENT_TITLE: &str = "**Verification**";

pub const VERIFY_EXCLUDED_HEADING: &str = "Excluded (archived):";

/// Instructions for a verification run on a split parent.
pub fn verify_instructions(
    criteria: &[String],
    merged: &[(String, String)],
    excluded: &[String],
) -> String {
    let mut out = format!("{VERIFY_TASK}\n\n{ACCEPTANCE_CRITERIA_HEADING}\n");
    if criteria.is_empty() {
        out.push_str("The parent has no acceptance criteria. Check its description instead.\n");
    }
    for criterion in criteria {
        out.push_str(&format!("- [ ] {criterion}\n"));
    }
    out.push_str("\n### Sub-tickets (merged)\n");
    for (title, sha) in merged {
        let short = sha.get(..7).unwrap_or(sha);
        out.push_str(&format!("- {title} (`{short}`)\n"));
    }
    if !excluded.is_empty() {
        out.push_str(&format!("\n### {VERIFY_EXCLUDED_HEADING}\n"));
        for title in excluded {
            out.push_str(&format!("- {title}\n"));
        }
    }
    out.push_str(&format!("\n{VERIFY_FORMAT_INSTRUCTION}\n"));
    out
}

/// The comment a verification run posts on the parent.
pub fn verification_comment(
    summary: &str,
    results: &[crate::providers::CriterionResult],
    excluded: &[String],
) -> String {
    use crate::providers::CriterionStatus;
    let mut out = format!("{VERIFICATION_COMMENT_TITLE}\n\n{}\n", summary.trim());
    if !results.is_empty() {
        out.push('\n');
        for result in results {
            let mark = match result.status {
                CriterionStatus::Met => "Met",
                CriterionStatus::NotMet => "Not met",
                CriterionStatus::NotChecked => "Not checked",
            };
            out.push_str(&format!("- **{mark}:** {}", result.criterion.trim()));
            if let Some(evidence) = result.evidence.as_deref() {
                out.push_str(&format!(" ({})", evidence.trim()));
            }
            out.push('\n');
        }
    }
    if !excluded.is_empty() {
        out.push_str(&format!(
            "\n{VERIFY_EXCLUDED_HEADING} {}\n",
            excluded.join(", ")
        ));
    }
    out
}

/// Most questions in one round.
pub const MAX_PLAN_QUESTIONS: usize = 3;

/// Most rounds before the first plan.
pub const MAX_PLAN_ROUNDS: i16 = 3;

pub const PLAN_QUESTIONS_INSTRUCTION: &str = "Look up facts in the repository yourself (files, names, current behavior). Ask only about a decision or a preference that would change the plan, and only when the code does not already answer it. If nothing like that is unclear, write the plan and do not ask. You may ask up to 3 short rounds, 1 to 3 questions each. To ask, call `result_submit` with status `done`, an empty `summary`, and `planQuestions`. Every question needs `recommended`: the answer you would pick, in plain language. Add `choices` when a few answers are enough, and make `recommended` one of them.";

pub const PLAN_QUESTIONS_TOO_MANY: &str =
    "Ask at most 3 questions in this round. If more is unclear, write the plan and list it under Risks.";

pub const PLAN_QUESTIONS_NEED_RECOMMENDED: &str =
    "Each question needs `recommended`: the answer you would pick.";

pub const PLAN_QUESTIONS_STILL_WAITING: &str =
    "Questions are still waiting for answers. Don't ask another round until they're answered.";

pub const PLAN_QUESTIONS_ALREADY_ASKED: &str = "You already asked 3 rounds, or a plan already exists. Write the plan now and list anything still unclear under Risks.";

pub const ANSWERS_HEADING: &str = "## Your questions and the answers";

pub const ANSWERS_INSTRUCTION: &str =
    "Use these answers. Don't ask more questions. Write the plan now and list anything still unclear under Risks.";

pub const MORE_QUESTIONS_INSTRUCTION: &str = "Use these answers. Look up any remaining facts in the repository. Ask another short round only if a decision or a preference is still open. Otherwise write the plan.";

/// Shown under a question in the ticket comment.
pub const SUGGESTED_ANSWER: &str = "Suggested answer:";

/// Ticket comment that holds the questions.
pub const QUESTIONS_COMMENT_TITLE: &str = "**Questions before the plan**";

/// Ticket comment that holds the human's answers.
pub const ANSWERS_COMMENT_TITLE: &str = "**Answers**";

/// Shown when an answer is not given.
pub const NO_ANSWER: &str = "No answer.";

pub const SEND_ANSWERS_REQUIRED: &str = "Answer at least one question.";

pub const NO_QUESTIONS_WAITING: &str = "There are no questions waiting for answers.";

pub const APPROVE_WAITING_FOR_ANSWERS: &str =
    "Answer the questions first. There's no plan to approve yet.";

/// Markdown for the questions comment.
pub fn questions_comment(questions: &[crate::providers::PlanQuestion]) -> String {
    let mut out = format!("{QUESTIONS_COMMENT_TITLE}\n");
    for (index, question) in questions.iter().enumerate() {
        out.push_str(&format!("\n{}. {}", index + 1, question.question.trim()));
        if let Some(recommended) = question
            .recommended
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
        {
            out.push_str(&format!("\n   {SUGGESTED_ANSWER} {recommended}"));
        }
        for choice in &question.choices {
            out.push_str(&format!("\n   - {}", choice.trim()));
        }
    }
    out
}

/// Markdown for the answers comment and the next planning prompt.
pub fn answered_questions(
    questions: &[crate::providers::PlanQuestion],
    answers: &[String],
) -> String {
    let mut out = String::new();
    for (index, question) in questions.iter().enumerate() {
        let answer = answers
            .get(index)
            .map(|answer| answer.trim())
            .filter(|answer| !answer.is_empty())
            .unwrap_or(NO_ANSWER);
        out.push_str(&format!(
            "{}. {}\n   {}\n",
            index + 1,
            question.question.trim(),
            answer.lines().collect::<Vec<_>>().join("\n   ")
        ));
    }
    out
}

fn checkbox_text(line: &str) -> Option<String> {
    let trimmed = line.trim();
    let rest = trimmed
        .strip_prefix("- [ ]")
        .or_else(|| trimmed.strip_prefix("- [x]"))
        .or_else(|| trimmed.strip_prefix("- [X]"))?;
    let text = rest.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// The lines under `heading`, up to the next markdown heading.
fn section<'a>(markdown: &'a str, heading: &str) -> Option<Vec<&'a str>> {
    let mut lines = markdown.lines();
    lines.by_ref().find(|line| line.trim() == heading)?;
    Some(
        lines
            .take_while(|line| !line.trim_start().starts_with('#'))
            .collect(),
    )
}

/// Checkbox lines under Steps, in order, without the marker. A plan with no
/// Steps heading uses every checkbox line.
pub fn checklist_steps(markdown: &str) -> Vec<String> {
    match section(markdown, STEPS_HEADING) {
        Some(lines) => lines.into_iter().filter_map(checkbox_text).collect(),
        None => markdown.lines().filter_map(checkbox_text).collect(),
    }
}

/// Checkbox lines under Acceptance criteria. Empty for plans without them.
pub fn plan_criteria(markdown: &str) -> Vec<String> {
    section(markdown, ACCEPTANCE_CRITERIA_HEADING)
        .unwrap_or_default()
        .into_iter()
        .filter_map(checkbox_text)
        .collect()
}

fn is_canonical_plan(text: &str) -> bool {
    text.contains(PLAN_HEADING)
        && text.contains(STEPS_HEADING)
        && checklist_steps(text).iter().any(|step| !step.is_empty())
}

/// One markdown shape for every plan comment, native plan mode or not.
pub fn format_plan(summary: &str) -> String {
    let summary = summary.trim();
    if is_canonical_plan(summary) {
        return summary.to_string();
    }
    let approach = if summary.is_empty() {
        EMPTY_APPROACH
    } else {
        summary
    };
    format!(
        "{PLAN_HEADING}\n\n{APPROACH_HEADING}\n{approach}\n\n{STEPS_HEADING}\n- [ ] {FOLLOW_APPROACH_STEP}\n\n{RISKS_HEADING}\n{NONE}\n\n{OUT_OF_SCOPE_HEADING}\n{NONE}"
    )
}

const TEMPLATE_APPROACH: &str = "One to three sentences: what changes and why.";
const TEMPLATE_STEP: &str = "One line: an outcome, not code.";
const TEMPLATE_CRITERION: &str =
    "One line a person can check (verified by a test, command, or manual check)";

pub fn plan_template() -> String {
    format!(
        "{PLAN_HEADING}\n\n{APPROACH_HEADING}\n{TEMPLATE_APPROACH}\n\n{STEPS_HEADING}\n- [ ] {TEMPLATE_STEP}\n\n{ACCEPTANCE_CRITERIA_HEADING}\n- [ ] {TEMPLATE_CRITERION}\n\n{RISKS_HEADING}\n{NONE}\n\n{OUT_OF_SCOPE_HEADING}\n{NONE}\n"
    )
}

pub const PREVIOUS_PLAN_HEADING: &str = "## Previous plan";

/// Description section an approved plan is written into. The text above it is
/// the original description; the Tech Lead may revise only this section.
pub const APPROVED_PLAN_SECTION: &str = "## Approved plan";

/// The plan as it goes under [`APPROVED_PLAN_SECTION`]: the text after
/// `## Plan`, so a revision's `### Changes requested` preamble is left out.
pub fn approved_plan_section_body(plan_comment: &str) -> String {
    let body = plan_comment.trim();
    match body.find(PLAN_HEADING) {
        Some(start) => body[start + PLAN_HEADING.len()..].trim().to_string(),
        None => body.to_string(),
    }
}

/// The criteria agents work to and QC reports against. After approval the Tech
/// Lead may revise the description's `## Approved plan` section, so its
/// criteria win over the stored plan's. Without that section, or without
/// criteria in it, the stored plan's apply.
pub fn current_plan_criteria(description: &str, plan_markdown: &str) -> Vec<String> {
    let refined = description.find(APPROVED_PLAN_SECTION).map(|start| {
        let rest = &description[start + APPROVED_PLAN_SECTION.len()..];
        plan_criteria(&rest[..rest.find("\n## ").unwrap_or(rest.len())])
    });
    match refined {
        Some(criteria) if !criteria.is_empty() => criteria,
        _ => plan_criteria(plan_markdown),
    }
}

/// Heading a revised plan opens with, one line per change request.
pub const REVISED_CHANGES_HEADING: &str = "### Changes requested";

pub const REVISION_INSTRUCTION: &str = "Revise the previous plan. Start the revised plan with `### Changes requested`: one line per request above, in the same order, saying how you addressed it or why you didn't, and whether you republished design options or kept them. If requests conflict, the later one wins; say so on the earlier one's line. Only the last numbered request decides whether to republish — earlier requests were already answered by the current options. If that newest request alters what people see, republish 2–3 options and set `recommendedOptionId` to the option the revised plan follows; if it only picks an option or does not touch what people see, keep the current set — the design to use is `selectedDesign` in `ticket_get`, whichever option the requests name. Keep each live set's `{{design:<setId>}}` marker under the section that choice decides. Then write the full plan in the format above.";

/// A revision run: the plan it replaces and every change request on this
/// ticket's plans, oldest first. The last one is the newest.
pub struct PlanRevision<'a> {
    pub previous_plan: &'a str,
    pub requests: Vec<&'a str>,
}

/// Instructions appended to a planning run.
pub fn plan_instructions(revision: Option<&PlanRevision<'_>>) -> String {
    let mut out = format!(
        "{PLAN_TASK}\n\n{PLAN_MUST_DO_HEADING}\n\n{PLAN_MUST_DO}\n\n{PLAN_FORMAT_INSTRUCTION}\n\n{}\n{PLAN_CRITERIA_INSTRUCTION}\n{PLAN_DIAGRAM_INSTRUCTION}\n{PLAN_LENGTH_INSTRUCTION}\n",
        plan_template()
    );
    let Some(revision) = revision else {
        return out;
    };
    let requests: Vec<&str> = revision
        .requests
        .iter()
        .map(|text| text.trim())
        .filter(|text| !text.is_empty())
        .collect();
    if requests.is_empty() {
        return out;
    }
    let previous = revision.previous_plan.trim();
    if !previous.is_empty() {
        out.push_str(&format!("\n{PREVIOUS_PLAN_HEADING}\n\n{previous}\n"));
    }
    out.push_str(&format!("\n{CHANGES_REQUESTED_HEADING}\n\n"));
    for (index, request) in requests.iter().enumerate() {
        // Keep multi-line requests inside their numbered item.
        let body = request.lines().collect::<Vec<_>>().join("\n   ");
        out.push_str(&format!("{}. {body}\n", index + 1));
    }
    out.push_str(&format!("\n{REVISION_INSTRUCTION}\n"));
    out
}

pub fn citation_missing_source(n: u32) -> String {
    format!(
        "Citation [{n}] has no matching Sources entry. The plan still saved; add the source or remove the marker."
    )
}

/// Trailing `Sources · …` block, if present. Accepts `past ticket` or `past tickets`.
pub fn split_sources_block(markdown: &str) -> (&str, Option<&str>) {
    let bytes = markdown.as_bytes();
    for (idx, _) in markdown.match_indices("Sources ·") {
        if idx > 0 {
            let before = bytes[idx - 1];
            if before != b'\n' {
                continue;
            }
        }
        let header = markdown[idx..].lines().next().unwrap_or("");
        if !is_sources_header(header) {
            continue;
        }
        let body = markdown[..idx].trim_end();
        let sources = markdown[idx..].trim_end();
        return (body, Some(sources));
    }
    (markdown, None)
}

fn is_sources_header(line: &str) -> bool {
    let line = line.trim();
    let Some(rest) = line.strip_prefix("Sources ·") else {
        return false;
    };
    let rest = rest.trim();
    // N web · M past ticket(s) · checked <date>
    let parts: Vec<&str> = rest.split(" · ").map(str::trim).collect();
    if parts.len() != 3 {
        return false;
    }
    let web_ok = parts[0]
        .strip_suffix(" web")
        .is_some_and(|n| n.parse::<u32>().is_ok());
    let tickets_ok = parts[1] == "1 past ticket"
        || parts[1]
            .strip_suffix(" past tickets")
            .is_some_and(|n| n.parse::<u32>().is_ok());
    let checked_ok = parts[2].starts_with("checked ");
    web_ok && tickets_ok && checked_ok
}

/// Source numbers declared in a Sources block (`n. <ref> — <finding>`).
pub fn source_numbers(sources_block: &str) -> std::collections::BTreeSet<u32> {
    let mut out = std::collections::BTreeSet::new();
    for line in sources_block.lines().skip(1) {
        let line = line.trim();
        let line = line
            .strip_prefix("- ")
            .or_else(|| line.strip_prefix("* "))
            .unwrap_or(line);
        let Some((num, _)) = line.split_once('.') else {
            continue;
        };
        if let Ok(n) = num.trim().parse::<u32>() {
            out.insert(n);
        }
    }
    out
}

/// `[n]` markers outside fenced and inline code.
pub fn citation_markers(markdown: &str) -> Vec<u32> {
    let mut out = Vec::new();
    let mut in_fence = false;
    for line in markdown.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        out.extend(citation_markers_in_line(line));
    }
    out
}

fn citation_markers_in_line(line: &str) -> Vec<u32> {
    let mut out = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            i += 1;
            while i < bytes.len() && bytes[i] != b'`' {
                i += 1;
            }
            if i < bytes.len() {
                i += 1;
            }
            continue;
        }
        if bytes[i] == b'[' {
            let rest = &line[i + 1..];
            if let Some(end) = rest.find(']') {
                let inner = &rest[..end];
                if let Ok(n) = inner.parse::<u32>() {
                    out.push(n);
                    i += end + 2;
                    continue;
                }
            }
        }
        i += 1;
    }
    out
}

/// Advisory length checks on a submitted plan. Diagrams (fenced code blocks)
/// and a revision's `### Changes requested` preamble don't count. The trailing
/// Sources block is excluded from the word count. Unmatched `[n]` markers warn
/// without failing the save.
pub fn plan_length_warnings(summary: &str) -> Vec<String> {
    let plan = approved_plan_section_body(summary);
    let (body, sources) = split_sources_block(&plan);
    let mut warnings = Vec::new();
    let steps = checklist_steps(body).len();
    if steps > PLAN_MAX_STEPS {
        warnings.push(plan_too_many_steps(steps));
    }
    let criteria = plan_criteria(body).len();
    if criteria > PLAN_MAX_CRITERIA {
        warnings.push(plan_too_many_criteria(criteria));
    }
    let words = prose_word_count(body);
    if words > PLAN_MAX_WORDS {
        warnings.push(plan_too_long(words));
    }
    let declared = sources.map(source_numbers).unwrap_or_default();
    let mut seen_missing = std::collections::BTreeSet::new();
    for n in citation_markers(body) {
        if !declared.contains(&n) && seen_missing.insert(n) {
            warnings.push(citation_missing_source(n));
        }
    }
    warnings
}

/// Words outside fenced code blocks, headings excluded.
fn prose_word_count(markdown: &str) -> usize {
    let mut in_fence = false;
    let mut words = 0;
    for line in markdown.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence || trimmed.starts_with('#') {
            continue;
        }
        words += line
            .split_whitespace()
            .filter(|word| !matches!(*word, "-" | "*" | "[" | "]" | "[x]" | "[X]"))
            .count();
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approved_plan_section_drops_the_heading_and_a_revision_preamble() {
        let plan = "### Changes requested\n1. Done.\n\n## Plan\n\n### Approach\nShip it.";
        assert_eq!(approved_plan_section_body(plan), "### Approach\nShip it.");
        assert_eq!(approved_plan_section_body("  Just text. "), "Just text.");
    }

    #[test]
    fn keeps_a_canonical_plan() {
        let raw = format_plan("ignored");
        let again = format_plan(&raw);
        assert_eq!(again, raw);
    }

    #[test]
    fn checklist_reads_open_and_done_boxes() {
        let markdown = "## Plan\n\n### Steps\n- [ ] Write the gate\n- [x] Cover the drag\n- [X] Cover the API\n";
        assert_eq!(
            checklist_steps(markdown),
            vec!["Write the gate", "Cover the drag", "Cover the API"]
        );
    }

    #[test]
    fn criteria_are_their_own_section_and_not_steps() {
        let markdown = "## Plan\n\n### Approach\nDo it.\n\n### Steps\n- [ ] Write the gate\n- [ ] Cover the API\n\n### Acceptance criteria\n- [ ] Dragging to In Progress without a plan is refused (verified by integration test)\n- [ ] The API returns 409 (verified by curl)\n\n### Risks\nNone.\n";
        assert_eq!(
            checklist_steps(markdown),
            vec!["Write the gate", "Cover the API"]
        );
        assert_eq!(
            plan_criteria(markdown),
            vec![
                "Dragging to In Progress without a plan is refused (verified by integration test)",
                "The API returns 409 (verified by curl)"
            ]
        );
        assert_eq!(format_plan(markdown), markdown.trim());
    }

    #[test]
    fn a_refined_description_section_overrides_the_stored_plan_criteria() {
        let stored = "## Plan\n\n### Acceptance criteria\n- [ ] One\n- [ ] Two\n";
        let description = "Original.\n\n## Approved plan\n\n### Approach\nX.\n\n### Acceptance criteria\n- [ ] One\n- [ ] Two, refined\n- [ ] Three\n\n### Risks\nNone.\n\n## Other\n- [ ] Not a criterion";
        assert_eq!(
            current_plan_criteria(description, stored),
            vec!["One", "Two, refined", "Three"]
        );
        assert_eq!(
            current_plan_criteria("No section.", stored),
            vec!["One", "Two"]
        );
        let no_criteria = "## Approved plan\n\n### Approach\nX.\n";
        assert_eq!(
            current_plan_criteria(no_criteria, stored),
            vec!["One", "Two"]
        );
    }

    #[test]
    fn a_plan_without_criteria_still_reads_its_steps() {
        let markdown = "## Plan\n\n### Steps\n- [ ] Only step\n\n### Risks\nNone.\n";
        assert_eq!(checklist_steps(markdown), vec!["Only step"]);
        assert!(plan_criteria(markdown).is_empty());
        assert!(plan_criteria(&format_plan("plain text")).is_empty());
    }

    #[test]
    fn questions_and_answers_read_in_order() {
        use crate::providers::PlanQuestion;
        let questions = vec![
            PlanQuestion {
                question: "Which database?".into(),
                choices: vec!["Postgres".into(), "SQLite".into()],
                recommended: Some("Postgres".into()),
            },
            PlanQuestion {
                question: "Keep the endpoint?".into(),
                choices: Vec::new(),
                recommended: None,
            },
        ];
        let asked = questions_comment(&questions);
        assert!(asked.starts_with(QUESTIONS_COMMENT_TITLE));
        assert!(asked.contains(
            "1. Which database?\n   Suggested answer: Postgres\n   - Postgres\n   - SQLite"
        ));
        assert!(asked.contains("2. Keep the endpoint?"));
        let answered = answered_questions(&questions, &["Postgres".into()]);
        assert_eq!(
            answered,
            "1. Which database?\n   Postgres\n2. Keep the endpoint?\n   No answer.\n"
        );
    }

    #[test]
    fn a_third_round_lists_every_request_in_order_with_the_previous_plan() {
        let revision = PlanRevision {
            previous_plan: "## Plan\n\n### Steps\n- [ ] Second version\n",
            requests: vec!["Use Postgres.", "Split the API change\ninto two steps."],
        };
        let text = plan_instructions(Some(&revision));
        let previous = text.find(PREVIOUS_PLAN_HEADING).unwrap();
        let first = text.find("1. Use Postgres.").unwrap();
        let second = text
            .find("2. Split the API change\n   into two steps.")
            .unwrap();
        assert!(previous < first && first < second, "{text}");
        assert!(text.contains("- [ ] Second version"));
        assert!(text.contains(REVISION_INSTRUCTION));
    }

    #[test]
    fn a_revision_says_the_later_request_wins_and_where_the_design_is() {
        let revision = PlanRevision {
            previous_plan: "## Plan\n",
            requests: vec![
                "Update the plan to use design option B: Wide.",
                "Update the plan to use design option A: Quiet.",
            ],
        };
        let text = plan_instructions(Some(&revision));
        assert!(
            text.contains("If requests conflict, the later one wins"),
            "{text}"
        );
        assert!(text.contains("`selectedDesign` in `ticket_get`"), "{text}");
        assert!(
            text.contains("Only the last numbered request decides whether to republish"),
            "{text}"
        );
        assert!(
            text.contains("whether you republished design options or kept them"),
            "{text}"
        );
    }

    #[test]
    fn design_guidance_republishes_when_the_newest_request_changes_what_people_see() {
        assert!(PLAN_DESIGN_INSTRUCTION.contains("design:design-ui-options"));
        assert!(PLAN_DESIGN_INSTRUCTION.contains("noVisibleChange"));
        assert!(
            PLAN_DESIGN_INSTRUCTION
                .contains("the newest change request alone decides whether to republish"),
            "{PLAN_DESIGN_INSTRUCTION}"
        );
        // A retried first plan, or a sub-ticket with an inherited design, keeps the set.
        assert!(
            PLAN_DESIGN_INSTRUCTION.contains(
                "If this is not a revision and `design__list` already shows a selected option"
            ),
            "{PLAN_DESIGN_INSTRUCTION}"
        );
        assert!(
            PLAN_DESIGN_INSTRUCTION.contains("republish 2–3 options"),
            "{PLAN_DESIGN_INSTRUCTION}"
        );
        assert!(
            PLAN_DESIGN_INSTRUCTION.contains("Update the plan to use design option"),
            "{PLAN_DESIGN_INSTRUCTION}"
        );
        assert!(
            PLAN_DESIGN_INSTRUCTION.contains("{{design:<setId>}}"),
            "{PLAN_DESIGN_INSTRUCTION}"
        );
        assert!(
            REVISION_INSTRUCTION.contains("recommendedOptionId"),
            "{REVISION_INSTRUCTION}"
        );
        assert!(
            REVISION_INSTRUCTION.contains("{{design:<setId>}}"),
            "{REVISION_INSTRUCTION}"
        );
    }

    #[test]
    fn a_revised_plan_keeps_its_changes_section_out_of_the_steps() {
        let revised = "### Changes requested\n- Use Postgres: switched the store to Postgres.\n- [ ] Split the API change: now two steps.\n\n## Plan\n\n### Approach\nPostgres.\n\n### Steps\n- [ ] Add the table\n- [ ] Change the API\n";
        assert_eq!(format_plan(revised), revised.trim());
        assert_eq!(
            checklist_steps(revised),
            vec!["Add the table", "Change the API"]
        );
    }
    fn plan_with(steps: usize, criteria: usize, approach: &str) -> String {
        let mut plan =
            format!("{PLAN_HEADING}\n\n{APPROACH_HEADING}\n{approach}\n\n{STEPS_HEADING}\n");
        for i in 0..steps {
            plan.push_str(&format!("- [ ] Step {i}\n"));
        }
        plan.push_str(&format!("\n{ACCEPTANCE_CRITERIA_HEADING}\n"));
        for i in 0..criteria {
            plan.push_str(&format!("- [ ] Criterion {i} (verified by test)\n"));
        }
        plan.push_str(&format!(
            "\n{RISKS_HEADING}\n{NONE}\n\n{OUT_OF_SCOPE_HEADING}\n{NONE}\n"
        ));
        plan
    }

    #[test]
    fn a_short_plan_has_no_length_warning() {
        assert!(plan_length_warnings(&plan_with(5, 4, "Add a check.")).is_empty());
    }

    #[test]
    fn a_long_plan_warns_on_steps_criteria_and_words() {
        let plan = plan_with(9, 9, &"word ".repeat(PLAN_MAX_WORDS));
        assert_eq!(
            plan_length_warnings(&plan),
            vec![
                plan_too_many_steps(9),
                plan_too_many_criteria(9),
                plan_too_long(prose_word_count(&approved_plan_section_body(&plan))),
            ]
        );
    }

    #[test]
    fn diagrams_do_not_count_toward_the_length() {
        let diagram = format!(
            "Short.\n\n```mermaid\n{}```",
            "A --> B\n".repeat(PLAN_MAX_WORDS)
        );
        assert!(plan_length_warnings(&plan_with(3, 3, &diagram)).is_empty());
    }

    #[test]
    fn a_revision_preamble_does_not_count_toward_the_length() {
        let preamble = format!(
            "{REVISED_CHANGES_HEADING}\n{}\n\n",
            "Done as asked. ".repeat(PLAN_MAX_WORDS)
        );
        let revised = format!("{preamble}{}", plan_with(3, 3, "Add a check."));
        assert!(plan_length_warnings(&revised).is_empty());
    }

    #[test]
    fn research_guidance_covers_triggers_order_budget_and_fetched_only() {
        assert!(PLAN_RESEARCH_INSTRUCTION.contains("external API"));
        assert!(PLAN_RESEARCH_INSTRUCTION.contains("ticket_search"));
        assert!(PLAN_RESEARCH_INSTRUCTION.contains("knowledge_search"));
        assert!(PLAN_RESEARCH_INSTRUCTION.contains("At most 8 web fetches"));
        assert!(PLAN_RESEARCH_INSTRUCTION.contains("never from memory"));
        assert!(PLAN_RESEARCH_INSTRUCTION.contains("Sources ·"));
        assert!(PLAN_RESEARCH_INSTRUCTION.contains("past ticket"));
        let verify = verify_instructions(&[], &[], &[]);
        assert!(
            !verify.contains(PLAN_RESEARCH_INSTRUCTION),
            "verification must not include research guidance"
        );
    }

    #[test]
    fn unmatched_citation_warns_but_code_citations_do_not() {
        let mut plan = plan_with(2, 2, "Use the Stripe default.[1]");
        plan.push_str("\nSources · 0 web · 0 past tickets · checked Dec 5, 2026\n");
        assert_eq!(
            plan_length_warnings(&plan),
            vec![citation_missing_source(1)]
        );

        let mut with_code = plan_with(2, 2, "Leave `[1]` alone and `code [2]` too.");
        with_code.push_str("\n```\n[3] in a fence\n```\n");
        with_code.push_str("\nSources · 0 web · 0 past tickets · checked Dec 5, 2026\n");
        assert!(
            plan_length_warnings(&with_code).is_empty(),
            "{:?}",
            plan_length_warnings(&with_code)
        );
    }

    #[test]
    fn sources_block_is_excluded_from_word_count_for_singular_and_plural() {
        let fluff = "word ".repeat(PLAN_MAX_WORDS);
        let mut plan = plan_with(3, 3, "Short approach.");
        plan.push_str(&format!(
            "\nSources · 1 web · 1 past ticket · checked Dec 5, 2026\n1. https://example.test — {fluff}\n"
        ));
        assert!(
            plan_length_warnings(&plan).is_empty(),
            "{:?}",
            plan_length_warnings(&plan)
        );

        let mut plural = plan_with(3, 3, "Short approach.");
        plural.push_str(&format!(
            "\nSources · 2 web · 2 past tickets · checked Dec 5, 2026\n1. https://a.test — {fluff}\n2. https://b.test — more {fluff}\n"
        ));
        assert!(
            plan_length_warnings(&plural).is_empty(),
            "{:?}",
            plan_length_warnings(&plural)
        );
    }
}
