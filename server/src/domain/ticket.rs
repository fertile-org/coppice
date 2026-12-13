use crate::domain::Id;
use crate::domain::substatus::{Substatus, TicketStatus};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TicketPriority {
    Low,
    Medium,
    High,
    Critical,
}

#[derive(Debug, Clone)]
pub struct Ticket {
    pub id: Id,
    pub board_id: Id,
    pub repo_id: Option<Id>,
    pub title: String,
    pub description: String,
    pub attachment_ids: Vec<Id>,
    pub status: TicketStatus,
    pub substatus: Option<Substatus>,
    pub substatus_metadata: Option<Value>,
    pub priority: Option<TicketPriority>,
    pub assignee_agent_id: Option<Id>,
    pub owner_user_id: Option<Id>,
    pub branch_name: Option<String>,
    pub pending_assign_recommendation: Option<Value>,
    pub parent_ticket_id: Option<Id>,
    pub pending_split_recommendation: Option<Value>,
    pub clarification_round: i32,
    pub skip_planning: bool,
    pub skip_human_review: bool,
    pub auto_merge: bool,
    pub content_version: i32,
    pub approved_plan_id: Option<Id>,
    pub approved_plan_content_version: Option<i32>,
    pub created_by: String,
    pub created_by_id: Option<Id>,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
    pub archived_at: Option<OffsetDateTime>,
}

pub fn status_to_str(status: TicketStatus) -> &'static str {
    match status {
        TicketStatus::Backlog => "backlog",
        TicketStatus::Ready => "ready",
        TicketStatus::PlanReview => "plan_review",
        TicketStatus::InProgress => "in_progress",
        TicketStatus::InReview => "in_review",
        TicketStatus::InQa => "in_qa",
        TicketStatus::WaitForFinalReview => "wait_for_final_review",
        TicketStatus::Done => "done",
    }
}

pub fn status_from_str(s: &str) -> Option<TicketStatus> {
    match s {
        "backlog" => Some(TicketStatus::Backlog),
        "ready" => Some(TicketStatus::Ready),
        "plan_review" => Some(TicketStatus::PlanReview),
        "in_progress" => Some(TicketStatus::InProgress),
        "in_review" => Some(TicketStatus::InReview),
        "in_qa" => Some(TicketStatus::InQa),
        "wait_for_final_review" => Some(TicketStatus::WaitForFinalReview),
        "done" => Some(TicketStatus::Done),
        _ => None,
    }
}

pub fn substatus_to_str(substatus: Substatus) -> &'static str {
    match substatus {
        Substatus::WaitingForAgent => "waiting_for_agent",
        Substatus::WaitingForHuman => "waiting_for_human",
        Substatus::WaitingForOwner => "waiting_for_owner",
        Substatus::WaitingForCi => "waiting_for_ci",
        Substatus::BlockedByMissingCapability => "blocked_by_missing_capability",
        Substatus::BlockedByMissingSecret => "blocked_by_missing_secret",
        Substatus::BlockedByPermission => "blocked_by_permission",
        Substatus::BlockedByError => "blocked_by_error",
    }
}

pub fn substatus_from_str(s: &str) -> Option<Substatus> {
    match s {
        "waiting_for_agent" => Some(Substatus::WaitingForAgent),
        "waiting_for_human" => Some(Substatus::WaitingForHuman),
        "waiting_for_owner" => Some(Substatus::WaitingForOwner),
        "waiting_for_ci" => Some(Substatus::WaitingForCi),
        "blocked_by_missing_capability" => Some(Substatus::BlockedByMissingCapability),
        "blocked_by_missing_secret" => Some(Substatus::BlockedByMissingSecret),
        "blocked_by_permission" => Some(Substatus::BlockedByPermission),
        "blocked_by_error" => Some(Substatus::BlockedByError),
        _ => None,
    }
}

pub fn priority_to_str(priority: TicketPriority) -> &'static str {
    match priority {
        TicketPriority::Low => "low",
        TicketPriority::Medium => "medium",
        TicketPriority::High => "high",
        TicketPriority::Critical => "critical",
    }
}

pub fn priority_from_str(s: &str) -> Option<TicketPriority> {
    match s {
        "low" => Some(TicketPriority::Low),
        "medium" => Some(TicketPriority::Medium),
        "high" => Some(TicketPriority::High),
        "critical" => Some(TicketPriority::Critical),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocked_is_not_a_ticket_status() {
        assert!(status_from_str("blocked").is_none());
        for status in [
            TicketStatus::Backlog,
            TicketStatus::Ready,
            TicketStatus::PlanReview,
            TicketStatus::InProgress,
            TicketStatus::InReview,
            TicketStatus::InQa,
            TicketStatus::WaitForFinalReview,
            TicketStatus::Done,
        ] {
            assert_ne!(status_to_str(status), "blocked");
        }
    }
}
