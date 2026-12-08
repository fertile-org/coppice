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

/// Short board-card text. The full reason stays in the tooltip and the drawer.
pub const BOARD_SIGN_IN_LABEL: &str = "Needs you · Sign in";

/// Run Agent, assign, and a status change must not start another run.
pub const SIGN_IN_BLOCKS_RUN: &str = "Waiting for you to sign in. Use the sign-in card.";

pub const SIGN_IN_EXPIRED_NOTICE: &str =
    "Sign-in expired. Open the ticket and ask the agent to request the sign-in again.";

pub const SIGN_IN_FAILED_NOTICE: &str =
    "The agent could not continue after the sign-in. Open the ticket to see what happened, then ask the agent to request the sign-in again.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignInTarget {
    pub host: String,
    pub url: String,
}

pub const MAX_REASON_CHARS: usize = 200;
/// Open requests (pending, ready, or being dispatched) allowed on one chat or ticket.
pub const MAX_OPEN_PER_SCOPE: i64 = 3;

/// Host and `scheme://host/path` only. Query, fragment, and userinfo are dropped.
/// A non-default port stays, and it is part of the host that hand-back compares.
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
    let (hostname, port) = split_host_port(host_port)?;
    let rebuilt = format!("{scheme}://{hostname}/");
    let host = http_url_hostname(&rebuilt).or_else(|| normalize_hostname(&hostname))?;
    normalize_hostname(&host)?;
    // A single label such as "com" is not a site. It would also match every
    // subdomain of that label on hand-back.
    if !host.contains('.') {
        return None;
    }
    let port = port.filter(|value| *value != default_port(&scheme));
    let origin = match port {
        Some(port) => format!("{host}:{port}"),
        None => host.clone(),
    };
    let path = redact_path(if path.is_empty() { "/" } else { &path });
    Some(SignInTarget {
        url: format!("{scheme}://{origin}{path}"),
        host: origin,
    })
}

fn default_port(scheme: &str) -> u16 {
    if scheme == "http" {
        80
    } else {
        443
    }
}

/// Hostname plus an explicit port. A missing or empty port is `None`.
fn split_host_port(host_port: &str) -> Option<(String, Option<u16>)> {
    if host_port.is_empty() {
        return None;
    }
    if let Some(rest) = host_port.strip_prefix('[') {
        let end = rest.find(']')?;
        let host = rest[..end].to_string();
        let after = &rest[end + 1..];
        let port = if after.is_empty() {
            None
        } else {
            Some(parse_port(after.strip_prefix(':')?)?)
        };
        return Some((host, port));
    }
    if let Some((host, port)) = host_port.rsplit_once(':') {
        if !port.is_empty() && port.chars().all(|ch| ch.is_ascii_digit()) {
            return Some((host.to_string(), Some(parse_port(port)?)));
        }
    }
    Some((host_port.to_string(), None))
}

fn parse_port(raw: &str) -> Option<u16> {
    if raw.is_empty() {
        return None;
    }
    raw.parse().ok()
}

/// Host and optional non-default port, as stored on a sign-in request.
fn origin_parts(stored: &str) -> (String, Option<u16>) {
    split_host_port(stored).unwrap_or_else(|| (stored.to_string(), None))
}

/// Drop tokens, UUIDs, and other long opaque segments. Short paths such as `/login` stay.
fn redact_path(path: &str) -> String {
    if path == "/" || path.is_empty() {
        return "/".to_string();
    }
    let mut out = String::new();
    for segment in path.split('/') {
        if segment.is_empty() {
            continue;
        }
        out.push('/');
        if opaque_segment(segment) {
            out.push_str("redacted");
        } else {
            out.push_str(segment);
        }
    }
    if out.is_empty() {
        "/".to_string()
    } else {
        out
    }
}

fn opaque_segment(segment: &str) -> bool {
    let bytes = segment.as_bytes();
    let uuid = bytes.len() == 36
        && bytes.get(8) == Some(&b'-')
        && bytes.get(13) == Some(&b'-')
        && bytes.get(18) == Some(&b'-')
        && bytes.get(23) == Some(&b'-')
        && segment
            .chars()
            .all(|ch| ch.is_ascii_hexdigit() || ch == '-');
    if uuid {
        return true;
    }
    segment.len() >= 24
        && segment
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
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
    let (left_host, left_port) = origin_parts(request_host);
    let (right_host, right_port) = origin_parts(live_host);
    left_port == right_port && hosts_related(&left_host, &right_host)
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

/// What a person sees when the follow-up starts. The longer brief is run input only.
pub fn continued_notice(host: &str) -> String {
    format!("Signed in to {host}. The agent is continuing.")
}

/// Ticket comment when a sign-in expires or the follow-up cannot start.
/// The board pill keeps the short title.
pub fn ended_comment(title: &str) -> String {
    format!("{title}. Ask the agent in a comment to request the sign-in again.")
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
        let token = parse_sign_in_target(
            "https://example.com/login/aaaaaaaaaaaaaaaaaaaaaaaa/550e8400-e29b-41d4-a716-446655440000",
        )
        .unwrap();
        assert_eq!(token.url, "https://example.com/login/redacted/redacted");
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
    fn a_non_default_port_stays_on_the_origin() {
        let target = parse_sign_in_target("http://leaflet.test:8099/dashboard").unwrap();
        assert_eq!(target.host, "leaflet.test:8099");
        assert_eq!(target.url, "http://leaflet.test:8099/dashboard");
        let https_default = parse_sign_in_target("https://leaflet.test:443/dashboard").unwrap();
        assert_eq!(https_default.host, "leaflet.test");
        assert_eq!(https_default.url, "https://leaflet.test/dashboard");
        let http_default = parse_sign_in_target("http://leaflet.test:80/dashboard").unwrap();
        assert_eq!(http_default.url, "http://leaflet.test/dashboard");
        assert!(hand_back_matches(
            "leaflet.test:8099",
            "login.leaflet.test:8099"
        ));
        assert!(!hand_back_matches("leaflet.test:8099", "leaflet.test"));
        assert!(!hand_back_matches("leaflet.test:8099", "leaflet.test:8100"));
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
