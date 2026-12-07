//! Host allowlist for agent browser act tools.

/// Normalize a site entry to a bare lowercase hostname (no scheme, path, port, or leading `www.` strip).
/// Returns `None` when the value is empty or still contains a path/scheme after parsing.
pub fn normalize_hostname(raw: &str) -> Option<String> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return None;
    }
    let without_scheme = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or(trimmed.as_str());
    let host_port = without_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .trim();
    if host_port.is_empty() || host_port.contains('/') {
        return None;
    }
    // Drop optional brackets around IPv6; reject empty after strip.
    let host = host_port
        .rsplit_once(':')
        .and_then(|(h, port)| {
            // Only treat as port when the suffix is all digits (not IPv6).
            if port.chars().all(|c| c.is_ascii_digit()) {
                Some(h)
            } else {
                None
            }
        })
        .unwrap_or(host_port)
        .trim_matches(|c| c == '[' || c == ']');
    if host.is_empty() || host.contains(':') {
        // Bare IPv6 without brackets is ambiguous with ports; reject for allowlist entries.
        return None;
    }
    if !host
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
    {
        return None;
    }
    if host.starts_with('.') || host.ends_with('.') || host.contains("..") {
        return None;
    }
    Some(host.to_string())
}

/// Normalize a list of site entries; drops invalids and de-duplicates (order preserved).
pub fn normalize_allowlist(entries: &[String]) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for entry in entries {
        let Some(host) = normalize_hostname(entry) else {
            return Err(format!("invalid site allowlist entry: {entry}"));
        };
        if !out.iter().any(|h| h == &host) {
            out.push(host);
        }
    }
    Ok(out)
}

/// True when `url` is http(s) and its hostname matches the allowlist.
/// An allowlisted `example.com` covers `example.com` and `*.example.com` (dot-boundary).
pub fn url_host_allowed(url: &str, allowlist: &[String]) -> bool {
    let Some(host) = http_url_hostname(url) else {
        return false;
    };
    allowlist.iter().any(|allowed| host_matches(&host, allowed))
}

/// Hostname from an http(s) URL, lowercased. Rejects other schemes.
pub fn http_url_hostname(url: &str) -> Option<String> {
    let trimmed = url.trim();
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() {
        return None;
    }
    // userinfo@host
    let host_port = authority.rsplit('@').next().unwrap_or(authority);
    let host = if host_port.starts_with('[') {
        let end = host_port.find(']')?;
        &host_port[1..end]
    } else {
        host_port
            .rsplit_once(':')
            .and_then(|(h, port)| {
                if port.chars().all(|c| c.is_ascii_digit()) {
                    Some(h)
                } else {
                    None
                }
            })
            .unwrap_or(host_port)
    };
    let host = host.trim().to_ascii_lowercase();
    if host.is_empty() {
        None
    } else {
        Some(host)
    }
}

/// `allowed` covers itself and any host under it (`example.com` covers `www.example.com`).
pub fn host_matches(host: &str, allowed: &str) -> bool {
    if host == allowed {
        return true;
    }
    host.strip_suffix(allowed)
        .is_some_and(|prefix| prefix.ends_with('.'))
}

/// True when either host is the other, or one is under the other.
pub fn hosts_related(left: &str, right: &str) -> bool {
    let left = left.trim().to_ascii_lowercase();
    let right = right.trim().to_ascii_lowercase();
    host_matches(&left, &right) || host_matches(&right, &left)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_host_only() {
        assert_eq!(
            normalize_hostname("https://Example.COM/path").as_deref(),
            Some("example.com")
        );
        assert_eq!(
            normalize_hostname("example.com:443").as_deref(),
            Some("example.com")
        );
        assert_eq!(normalize_hostname("  X.COM  ").as_deref(), Some("x.com"));
        assert!(normalize_hostname("").is_none());
        assert!(normalize_hostname("http://").is_none());
    }

    #[test]
    fn allowlist_covers_subdomains_with_dot_boundary() {
        let list = vec!["example.com".into()];
        assert!(url_host_allowed("https://example.com/a", &list));
        assert!(url_host_allowed("https://www.example.com/", &list));
        assert!(url_host_allowed("http://a.b.example.com", &list));
        assert!(!url_host_allowed("https://notexample.com", &list));
        assert!(!url_host_allowed("https://example.com.evil.test", &list));
        assert!(!url_host_allowed("file:///tmp", &list));
        assert!(!url_host_allowed("about:blank", &list));
    }

    #[test]
    fn empty_allowlist_refuses_all() {
        assert!(!url_host_allowed("https://example.com", &[]));
    }

    #[test]
    fn normalize_allowlist_dedupes() {
        let ok = normalize_allowlist(&["Example.com".into(), "example.com".into()]).unwrap();
        assert_eq!(ok, vec!["example.com"]);
        assert_eq!(
            normalize_allowlist(&["https://ok.test/foo".into()]).unwrap(),
            vec!["ok.test"]
        );
    }
}
