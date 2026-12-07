//! Agent-requested browser sign-in. Coppice does not decide that a page is a
//! login wall. The agent asks, the person signs in, and a later run continues.

use crate::domain::browser_host::{http_url_hostname, normalize_hostname};
use coppice_connectors::get as connector;

/// How long a request stays open before it expires without a follow-up.
pub const SIGN_IN_TTL_HOURS: i64 = 24;

/// First ask, then one retry. A third call is refused so a missed login cannot loop.
pub const MAX_SIGN_IN_ATTEMPTS: i32 = 2;

pub const KIND: &str = "browser_sign_in";

/// Board label while a ticket is waiting for this sign-in.
pub const NEEDS_YOU_LABEL: &str = "Needs you";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignInTarget {
    pub host: String,
    pub url: String,
}

/// Host and a URL with any userinfo removed. `None` when it is not an http(s) site.
pub fn parse_sign_in_target(raw: &str) -> Option<SignInTarget> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.contains("://") {
        let host = http_url_hostname(trimmed)?;
        let url = strip_userinfo(trimmed)?;
        return Some(SignInTarget { host, url });
    }
    let host = normalize_hostname(trimmed)?;
    Some(SignInTarget {
        url: format!("https://{host}/"),
        host,
    })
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

fn strip_userinfo(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let (authority, path) = match rest.split_once(['/', '?', '#']) {
        Some((authority, _)) => {
            let path = &rest[authority.len()..];
            (authority, path)
        }
        None => (rest, ""),
    };
    let host = authority
        .rsplit_once('@')
        .map(|(_, host)| host)
        .unwrap_or(authority);
    if host.is_empty() {
        return None;
    }
    Some(format!("{scheme}://{}{path}", host.to_ascii_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_url_and_drops_userinfo() {
        let target = parse_sign_in_target("https://user:secret@Substack.com/inbox").unwrap();
        assert_eq!(target.host, "substack.com");
        assert_eq!(target.url, "https://substack.com/inbox");
        assert!(!target.url.contains("secret"));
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
