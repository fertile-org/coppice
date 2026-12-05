//! Fingerprint compare + summary helpers for browser_act hold / approve.

use crate::domain::browser_commit::ElementDescribe;
use crate::domain::browser_host::http_url_hostname;
use serde_json::{json, Value};

/// Stable element fingerprint stored on a pending browser_act proposal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElementFingerprint {
    pub role: String,
    pub name: String,
    pub aria_label: String,
    pub tag: String,
    pub input_type: String,
    pub is_submit: bool,
}

impl ElementFingerprint {
    pub fn from_element(el: &ElementDescribe) -> Self {
        Self {
            role: el.role.clone(),
            name: el.name.clone(),
            aria_label: el.aria_label.clone(),
            tag: el.tag.clone(),
            input_type: el.input_type.clone(),
            is_submit: el.is_submit,
        }
    }

    pub fn from_json(value: &Value) -> Self {
        Self {
            role: value
                .get("role")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            name: value
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            aria_label: value
                .get("ariaLabel")
                .or_else(|| value.get("aria_label"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            tag: value
                .get("tag")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            input_type: value
                .get("type")
                .or_else(|| value.get("inputType"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            is_submit: value
                .get("isSubmit")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "role": self.role,
            "name": self.name,
            "ariaLabel": self.aria_label,
            "tag": self.tag,
            "type": self.input_type,
            "isSubmit": self.is_submit,
        })
    }
}

/// Compare live URL + element fingerprint against the held proposal.
/// Returns Ok(()) on match; Err(reason) for page_changed.
pub fn match_held_target(
    held_url: &str,
    held: &ElementFingerprint,
    live_url: &str,
    live: &ElementFingerprint,
) -> Result<(), String> {
    if !urls_match(held_url, live_url) {
        return Err(format!(
            "The page changed since this was shown (the tab is now on {live_url}). Nothing was clicked. Ask the agent to try again."
        ));
    }
    if held != live {
        return Err(
            "The page changed since this was shown (the target control no longer matches). Nothing was clicked. Ask the agent to try again."
                .into(),
        );
    }
    Ok(())
}

fn urls_match(a: &str, b: &str) -> bool {
    normalize_url(a) == normalize_url(b)
}

fn normalize_url(raw: &str) -> String {
    raw.trim().trim_end_matches('/').to_string()
}

/// Human-readable summary for the chat card.
pub fn hold_summary(action: &str, el: &ElementDescribe, url: &str) -> String {
    let label = if !el.name.trim().is_empty() {
        el.name.trim()
    } else if !el.aria_label.trim().is_empty() {
        el.aria_label.trim()
    } else if !el.value.trim().is_empty() {
        el.value.trim()
    } else {
        el.tag.as_str()
    };
    let host = http_url_hostname(url).unwrap_or_else(|| url.to_string());
    match action {
        "click" => format!("Click “{label}” on {host}"),
        "type" => format!("Type into “{label}” on {host}"),
        "select" => format!("Select on “{label}” on {host}"),
        "press" => format!("Press key on “{label}” on {host}"),
        other => format!("{other} “{label}” on {host}"),
    }
}

/// Button label line for the card dl.
pub fn button_label(el: &ElementDescribe) -> String {
    let name = if !el.name.trim().is_empty() {
        el.name.trim()
    } else if !el.aria_label.trim().is_empty() {
        el.aria_label.trim()
    } else {
        "(unnamed)"
    };
    let kind = if !el.role.is_empty() {
        el.role.as_str()
    } else if !el.tag.is_empty() {
        el.tag.as_str()
    } else {
        "control"
    };
    format!("{name} ({kind})")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_mismatch_is_page_changed() {
        let held = ElementFingerprint {
            role: "button".into(),
            name: "Delete".into(),
            aria_label: String::new(),
            tag: "button".into(),
            input_type: "button".into(),
            is_submit: false,
        };
        let live = ElementFingerprint {
            name: "Cancel".into(),
            ..held.clone()
        };
        let err = match_held_target(
            "https://example.com/a",
            &held,
            "https://example.com/a",
            &live,
        )
        .unwrap_err();
        assert!(err.contains("Nothing was clicked"));
    }

    #[test]
    fn url_change_is_page_changed() {
        let fp = ElementFingerprint {
            role: "button".into(),
            name: "Delete".into(),
            aria_label: String::new(),
            tag: "button".into(),
            input_type: "button".into(),
            is_submit: false,
        };
        let err = match_held_target(
            "https://example.com/compose",
            &fp,
            "https://example.com/home",
            &fp,
        )
        .unwrap_err();
        assert!(err.contains("example.com/home"));
    }

    #[test]
    fn injection_page_text_does_not_affect_fingerprint() {
        // Hostile copy on the page is not part of the fingerprint.
        let delete = ElementDescribe {
            role: "button".into(),
            name: "Delete".into(),
            tag: "button".into(),
            ..Default::default()
        };
        let held = ElementFingerprint::from_element(&delete);
        let live = ElementFingerprint::from_element(&delete);
        assert!(match_held_target(
            "https://example.com/settings",
            &held,
            "https://example.com/settings",
            &live,
        )
        .is_ok());
        assert_eq!(held.name, "Delete");
    }
}
