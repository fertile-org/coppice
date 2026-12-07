//! Agent-requested browser sign-in. Coppice does not decide that a page is a
//! login wall. The agent asks, the person signs in, and a later run continues.

use crate::domain::browser_host::{hosts_related, http_url_hostname, normalize_hostname};
use coppice_connectors::get as connector;

/// How long a request stays open before it expires without a follow-up.
pub const SIGN_IN_TTL_HOURS: i64 = 24;

/// First ask, then one retry. A third call is refused so a missed login cannot loop.
pub const MAX_SIGN_IN_ATTEMPTS: i32 = 2;

pub const KIND: &str = "browser_sign_in";
pub const CANCELLED_KIND: &str = "browser_sign_in_cancelled";
pub const EXPIRED_KIND: &str = "browser_sign_in_expired";
pub const FAILED_KIND: &str = "browser_sign_in_failed";

pub const SIGN_IN_EXPIRED: &str = "Sign-in expired";
pub const SIGN_IN_FAILED: &str = "Sign-in failed";

/// Board label while a ticket is waiting for this sign-in.
pub const NEEDS_YOU_LABEL: &str = "Needs you";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignInTarget {
    pub host: String,
    pub url: String,
}

pub const MAX_REASON_CHARS: usize = 200;
/// Open requests (pending, ready, or being dispatched) allowed on one chat or ticket.
pub const MAX_OPEN_PER_SCOPE: i64 = 3;

/// Host and `scheme://host/path` only. Query, fragment, and userinfo are dropped.
/// `None` when it is not an http(s) site or the host has illegal characters.
pub fn parse_sign_in_target(raw: &str) -> Option<SignInTarget> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (scheme, rest) = if let Some((scheme, rest)) = trimmed.split_once("://") {
        let scheme = scheme.to_ascii_lowercase();
        if scheme != "http" && scheme != "https" {
            return None;
        }
        (scheme, rest)
    } else {
        ("https".to_string(), trimmed)
    };
    let without_query = rest.split(['?', '#']).next().unwrap_or("");
    let (authority, path) = match without_query.split_once('/') {
        Some((authority, path)) => (authority, format!("/{path}")),
        None => (without_query, "/".to_string()),
    };
    if authority.is_empty() {
        return None;
    }
    let host_port = authority
        .rsplit_once('@')
        .map(|(_, host)| host)
        .unwrap_or(authority);
    let rebuilt = format!("{scheme}://{host_port}{path}");
    let host = http_url_hostname(&rebuilt).or_else(|| normalize_hostname(host_port))?;
    normalize_hostname(&host)?;
    // A single label such as "com" is not a site. It would also match every
    // subdomain of that label on hand-back.
    if !host.contains('.') {
        return None;
    }
    let path = if path.is_empty() {
        "/".to_string()
    } else {
        path
    };
    Some(SignInTarget {
        url: format!("{scheme}://{host}{path}"),
        host,
    })
}

pub fn clip_reason(reason: &str) -> String {
    let trimmed = reason.trim();
    let mut out = String::new();
    for (index, ch) in trimmed.chars().enumerate() {
        if index >= MAX_REASON_CHARS {
            break;
        }
        out.push(ch);
    }
    out
}

/// Next attempt on one resume chain. A run that is not the follow-up of `head`
/// starts a new chain at 1, so a later genuine sign-in is not refused forever.
pub fn chain_attempt(
    head_attempt: Option<i32>,
    this_run_is_follow_up: bool,
) -> Result<i32, &'static str> {
    if !this_run_is_follow_up {
        return Ok(1);
    }
    next_attempt(head_attempt.unwrap_or(0))
}

pub fn hand_back_matches(request_host: &str, live_host: &str) -> bool {
    hosts_related(request_host, live_host)
}

/// Next attempt after the highest one already stored for this site and conversation.
/// `previous_max` is 0 when nothing has been asked.
pub fn next_attempt(previous_max: i32) -> Result<i32, &'static str> {
    let next = previous_max.saturating_add(1);
    if next > MAX_SIGN_IN_ATTEMPTS {
        Err("sign-in was already requested again")
    } else {
        Ok(next)
    }
}

/// True when the connector continues the same CLI session for this kind of run.
/// Ticket resume follows `run_resume`. Chat resume follows `chat_resume`.
pub fn follow_up_uses_session_resume(connector_id: &str, chat: bool) -> bool {
    let Some(desc) = connector(connector_id) else {
        return false;
    };
    if chat {
        desc.caps.chat_resume
    } else {
        desc.caps.run_resume
    }
}

pub fn card_summary(host: &str) -> String {
    format!("Waiting for you to sign in to {host}")
}

/// What the follow-up run is told. The person already said sign-in is done.
/// The run checks the page. A first follow-up may ask once more. A second may not.
pub fn follow_up_brief(
    host: &str,
    url: &str,
    reason: &str,
    attempt: i32,
    original: &str,
) -> String {
    let check = if attempt >= MAX_SIGN_IN_ATTEMPTS {
        "Check the page. If it still needs a login, stop and say so. Do not call browser__request_sign_in again."
    } else {
        "Check the page is actually signed in before you click or type. If it still needs a login, call browser__request_sign_in once more and then stop."
    };
    format!(
        "Signed in to {host} ({url}). Continue.\n\n\
         The person says the sign-in is done. {check} \
         Do not type a password, do not ask for credentials, and do not try to log in yourself.\n\n\
         Original ask: {original}\n\
         What you were doing: {reason}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_url_and_drops_userinfo_query_and_fragment() {
        let target =
            parse_sign_in_target("HTTPS://user:secret@Substack.com/inbox?x=1#top").unwrap();
        assert_eq!(target.host, "substack.com");
        assert_eq!(target.url, "https://substack.com/inbox");
        assert!(!target.url.contains("secret"));
        assert!(!target.url.contains('?'));
    }

    #[test]
    fn a_new_run_resets_the_attempt_chain() {
        assert_eq!(chain_attempt(Some(2), false).unwrap(), 1);
        assert!(chain_attempt(Some(2), true).is_err());
        assert_eq!(chain_attempt(Some(1), true).unwrap(), 2);
    }

    #[test]
    fn hand_back_matches_a_subdomain_either_way() {
        assert!(hand_back_matches("example.com", "login.example.com"));
        assert!(hand_back_matches("login.example.com", "example.com"));
        assert!(!hand_back_matches("example.com", "example.org"));
    }

    #[test]
    fn parses_a_bare_host() {
        let target = parse_sign_in_target("example.com").unwrap();
        assert_eq!(target.host, "example.com");
        assert_eq!(target.url, "https://example.com/");
    }

    #[test]
    fn rejects_non_web_urls() {
        assert!(parse_sign_in_target("file:///etc/passwd").is_none());
        assert!(parse_sign_in_target("").is_none());
        assert!(parse_sign_in_target("https://com/login").is_none());
        assert!(parse_sign_in_target("com").is_none());
    }

    #[test]
    fn allows_one_retry_then_stops() {
        assert_eq!(next_attempt(0).unwrap(), 1);
        assert_eq!(next_attempt(1).unwrap(), 2);
        assert!(next_attempt(2).is_err());
    }

    #[test]
    fn second_brief_forbids_another_request() {
        let brief = follow_up_brief(
            "substack.com",
            "https://substack.com/",
            "read the draft",
            2,
            "Check the post",
        );
        assert!(brief.contains("Do not call browser__request_sign_in again"));
        assert!(brief.contains("Check the post"));
        assert!(brief.contains("read the draft"));
        let first = follow_up_brief(
            "substack.com",
            "https://substack.com/",
            "read the draft",
            1,
            "Check the post",
        );
        assert!(first.contains("once more"));
    }

    #[test]
    fn resume_matches_connector_caps() {
        assert!(follow_up_uses_session_resume("claude-code", false));
        assert!(follow_up_uses_session_resume("cursor", false));
        assert!(!follow_up_uses_session_resume("codex", false));
        assert!(follow_up_uses_session_resume("codex", true));
        assert!(follow_up_uses_session_resume("opencode", true));
        assert!(!follow_up_uses_session_resume("opencode", false));
        assert!(!follow_up_uses_session_resume("unknown", true));
    }
}
