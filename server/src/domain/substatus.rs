use crate::domain::Id;
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TicketStatus {
    Backlog,
    Ready,
    PlanReview,
    InProgress,
    InReview,
    InQa,
    WaitForFinalReview,
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Substatus {
    WaitingForAgent,
    WaitingForHuman,
    WaitingForOwner,
    WaitingForCi,
    BlockedByMissingCapability,
    BlockedByMissingSecret,
    BlockedByPermission,
    BlockedByError,
}

/// Shown when a Failed ticket has no recorded reason.
pub const FAILED_FALLBACK_REASON: &str = "The run stopped before it finished.";

impl Substatus {
    /// Waiting on a person or missing input — not a failed run.
    pub fn is_blocked(self) -> bool {
        matches!(
            self,
            Self::BlockedByMissingCapability
                | Self::BlockedByMissingSecret
                | Self::BlockedByPermission
        )
    }

    /// A run stopped with an error; display as Failed.
    pub fn is_failed(self) -> bool {
        matches!(self, Self::BlockedByError)
    }

    /// Split autopilot and similar: stop auto-advance until a person acts.
    pub fn needs_human(self) -> bool {
        self.is_blocked() || self.is_failed()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SubstatusTone {
    Waiting,
    Blocked,
    Failed,
}

pub fn substatus_label(s: Substatus) -> &'static str {
    match s {
        Substatus::WaitingForAgent => "Waiting for agent",
        Substatus::WaitingForHuman => "Waiting for you",
        Substatus::WaitingForOwner => "Waiting for owner",
        Substatus::WaitingForCi => "Waiting for CI",
        Substatus::BlockedByMissingCapability => "Blocked — capability",
        Substatus::BlockedByMissingSecret => "Blocked — secret",
        Substatus::BlockedByPermission => "Blocked — permission",
        Substatus::BlockedByError => "Failed",
    }
}

pub fn substatus_tone(s: Substatus) -> SubstatusTone {
    if s.is_failed() {
        SubstatusTone::Failed
    } else if s.is_blocked() {
        SubstatusTone::Blocked
    } else {
        SubstatusTone::Waiting
    }
}

pub fn validate_substatus(
    substatus: Option<Substatus>,
    metadata: &Option<Value>,
) -> Option<&'static str> {
    let s = substatus?;
    let empty = Value::Object(Default::default());
    let meta = metadata.as_ref().unwrap_or(&empty);
    match s {
        Substatus::WaitingForAgent => {
            let valid = meta
                .get("agentId")
                .and_then(|v| v.as_str())
                .and_then(|s| Id::parse_str(s).ok())
                .is_some();
            if !valid {
                return Some("agentId required");
            }
        }
        Substatus::BlockedByMissingCapability
            if meta.get("capability").and_then(|v| v.as_str()).is_none() =>
        {
            return Some("capability required");
        }
        Substatus::BlockedByMissingSecret
            if meta.get("secretKey").and_then(|v| v.as_str()).is_none() =>
        {
            return Some("secretKey required");
        }
        _ => {}
    }
    None
}

pub fn validate_status_substatus_combo(
    status: TicketStatus,
    substatus: Option<Substatus>,
    metadata: &Option<Value>,
) -> Option<&'static str> {
    if let Some(msg) = validate_substatus(substatus, metadata) {
        return Some(msg);
    }
    if status == TicketStatus::Done {
        if let Some(s) = substatus {
            return Some(match s {
                Substatus::WaitingForAgent
                | Substatus::WaitingForHuman
                | Substatus::WaitingForOwner
                | Substatus::WaitingForCi => "done not allowed with waiting substatus",
                Substatus::BlockedByMissingCapability
                | Substatus::BlockedByMissingSecret
                | Substatus::BlockedByPermission
                | Substatus::BlockedByError => "done not allowed with blocked substatus",
            });
        }
    }
    None
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubstatusDisplay {
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    pub tone: SubstatusTone,
}

pub fn build_substatus_display(
    substatus: Option<Substatus>,
    metadata: &Option<Value>,
    agent_name: Option<&str>,
) -> Option<SubstatusDisplay> {
    let s = substatus?;
    let kind = metadata
        .as_ref()
        .and_then(|m| m.get("kind"))
        .and_then(|v| v.as_str());
    let sign_in = kind == Some(crate::domain::browser_sign_in::KIND)
        || kind == Some(crate::domain::browser_sign_in::CANCELLED_KIND);
    let ended = kind == Some(crate::domain::browser_sign_in::EXPIRED_KIND)
        || kind == Some(crate::domain::browser_sign_in::FAILED_KIND);
    let label = if sign_in && s == Substatus::WaitingForHuman {
        crate::domain::browser_sign_in::NEEDS_YOU_LABEL.to_string()
    } else if ended && s == Substatus::WaitingForHuman {
        metadata
            .as_ref()
            .and_then(|m| m.get("reason"))
            .and_then(|v| v.as_str())
            .unwrap_or(crate::domain::browser_sign_in::SIGN_IN_FAILED)
            .to_string()
    } else {
        substatus_label(s).to_string()
    };
    let detail = match s {
        Substatus::WaitingForAgent => agent_name.map(String::from),
        Substatus::BlockedByMissingSecret => metadata
            .as_ref()
            .and_then(|m| m.get("secretKey"))
            .and_then(|v| v.as_str())
            .map(String::from),
        Substatus::BlockedByMissingCapability => metadata
            .as_ref()
            .and_then(|m| m.get("capability"))
            .and_then(|v| v.as_str())
            .map(String::from),
        Substatus::BlockedByError => Some(
            metadata
                .as_ref()
                .and_then(|m| m.get("reason"))
                .and_then(|v| v.as_str())
                .filter(|r| !r.is_empty())
                .unwrap_or(FAILED_FALLBACK_REASON)
                .to_string(),
        ),
        Substatus::WaitingForHuman | Substatus::WaitingForOwner => {
            if ended {
                None
            } else {
                metadata
                    .as_ref()
                    .and_then(|m| m.get("reason"))
                    .and_then(|v| v.as_str())
                    .map(String::from)
            }
        }
        _ => None,
    };
    Some(SubstatusDisplay {
        label,
        detail,
        tone: substatus_tone(s),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Id;

    #[test]
    fn waiting_for_agent_requires_agent_id() {
        let err = validate_substatus(
            Some(Substatus::WaitingForAgent),
            &Some(serde_json::json!({})),
        );
        assert!(err.is_some());
    }

    #[test]
    fn waiting_for_agent_accepts_valid_metadata() {
        let agent_id = Id::new();
        assert!(validate_substatus(
            Some(Substatus::WaitingForAgent),
            &Some(serde_json::json!({ "agentId": agent_id })),
        )
        .is_none());
    }

    #[test]
    fn done_rejects_waiting_substatus() {
        assert!(validate_status_substatus_combo(
            TicketStatus::Done,
            Some(Substatus::WaitingForHuman),
            &None,
        )
        .is_some());
    }

    #[test]
    fn display_waiting_for_agent_uses_generic_label() {
        let label = substatus_label(Substatus::WaitingForAgent);
        assert_eq!(label, "Waiting for agent");
    }

    #[test]
    fn browser_sign_in_displays_needs_you() {
        let display = build_substatus_display(
            Some(Substatus::WaitingForHuman),
            &Some(serde_json::json!({
                "kind": "browser_sign_in",
                "reason": "Sign in to substack.com"
            })),
            None,
        )
        .unwrap();
        assert_eq!(display.label, "Needs you");
        assert_eq!(display.detail.as_deref(), Some("Sign in to substack.com"));
    }

    #[test]
    fn sign_in_ended_displays_the_note() {
        let display = build_substatus_display(
            Some(Substatus::WaitingForHuman),
            &Some(serde_json::json!({
                "kind": "browser_sign_in_expired",
                "reason": "Sign-in expired"
            })),
            None,
        )
        .unwrap();
        assert_eq!(display.label, "Sign-in expired");
        assert!(display.detail.is_none());
        assert_eq!(display.tone, SubstatusTone::Waiting);
    }

    #[test]
    fn blocked_by_error_displays_as_failed_with_reason() {
        let display = build_substatus_display(
            Some(Substatus::BlockedByError),
            &Some(serde_json::json!({ "reason": "Tests failed: 3 of 41" })),
            None,
        )
        .unwrap();
        assert_eq!(display.label, "Failed");
        assert_eq!(display.detail.as_deref(), Some("Tests failed: 3 of 41"));
        assert_eq!(display.tone, SubstatusTone::Failed);
        assert!(!Substatus::BlockedByError.is_blocked());
        assert!(Substatus::BlockedByError.is_failed());
        assert!(Substatus::BlockedByError.needs_human());
    }

    #[test]
    fn blocked_by_error_falls_back_when_reason_missing() {
        let display = build_substatus_display(Some(Substatus::BlockedByError), &None, None).unwrap();
        assert_eq!(display.label, "Failed");
        assert_eq!(display.detail.as_deref(), Some(FAILED_FALLBACK_REASON));
        assert_eq!(display.tone, SubstatusTone::Failed);
    }

    #[test]
    fn secret_blocker_stays_blocked_amber() {
        let display = build_substatus_display(
            Some(Substatus::BlockedByMissingSecret),
            &Some(serde_json::json!({ "secretKey": "SLACK_TOKEN" })),
            None,
        )
        .unwrap();
        assert_eq!(display.label, "Blocked — secret");
        assert_eq!(display.detail.as_deref(), Some("SLACK_TOKEN"));
        assert_eq!(display.tone, SubstatusTone::Blocked);
        assert!(Substatus::BlockedByMissingSecret.is_blocked());
        assert!(!Substatus::BlockedByMissingSecret.is_failed());
    }
}
