//! Commit-action classifier for agent browser act tools.
//! Word-list + form-submit / Enter-in-form heuristics. Bias to refuse.

/// Default commit words (and close synonyms). Keep this a named constant so
/// product can tune without hunting call sites.
pub const COMMIT_WORDS: &[&str] = &[
    "post",
    "send",
    "delete",
    "publish",
    "buy",
    "purchase",
    "submit",
    "confirm",
    "pay",
    "remove",
    "destroy",
    "checkout",
    "order",
    "subscribe",
    "unsubscribe",
    "transfer",
    "approve",
    "reject",
    "sign",
    "login",
    "log in",
    "sign in",
    "sign up",
    "register",
    "tweet",
    "reply",
    "retweet",
    "like",
    "share",
];

/// Element metadata from the desktop bridge `/describe` response.
#[derive(Debug, Clone, Default)]
pub struct ElementDescribe {
    pub role: String,
    pub name: String,
    pub value: String,
    pub aria_label: String,
    pub tag: String,
    pub input_type: String,
    pub in_form: bool,
    pub is_submit: bool,
}

/// Why an act was classified as a commit (for error text / audit).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommitReason {
    WordMatch { word: String },
    FormSubmit,
    EnterInForm,
}

impl CommitReason {
    pub fn as_message(&self) -> String {
        match self {
            Self::WordMatch { word } => {
                format!("needs approval: label matches \"{word}\"")
            }
            Self::FormSubmit => "needs approval: form submit control".into(),
            Self::EnterInForm => "needs approval: Enter in a form".into(),
        }
    }
}

/// Classify whether performing `action` on `element` (with optional key) is a commit.
/// `action` is one of click / type / select / press.
pub fn classify_commit(
    action: &str,
    element: &ElementDescribe,
    key: Option<&str>,
) -> Option<CommitReason> {
    if element.is_submit {
        return Some(CommitReason::FormSubmit);
    }

    if action == "press" && element.in_form {
        let k = key.unwrap_or("").to_ascii_lowercase();
        if k == "enter" || k == "return" {
            return Some(CommitReason::EnterInForm);
        }
    }

    if action == "click" || action == "press" {
        if let Some(word) = word_list_match(element) {
            return Some(CommitReason::WordMatch { word });
        }
    }

    None
}

fn word_list_match(element: &ElementDescribe) -> Option<String> {
    let haystacks = [
        element.role.as_str(),
        element.name.as_str(),
        element.aria_label.as_str(),
        element.value.as_str(),
        element.tag.as_str(),
        element.input_type.as_str(),
    ];
    for word in COMMIT_WORDS {
        let needle = word.to_ascii_lowercase();
        for hay in &haystacks {
            if text_contains_word(hay, &needle) {
                return Some((*word).to_string());
            }
        }
    }
    None
}

/// Whole-word / phrase match (case-insensitive), allowing punctuation boundaries.
fn text_contains_word(haystack: &str, word: &str) -> bool {
    let hay = haystack.to_ascii_lowercase();
    if word.contains(' ') {
        return hay.contains(word);
    }
    // Split on non-alphanumeric so "Post!" and "re-post" match "post".
    hay.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|tok| tok == word)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(name: &str) -> ElementDescribe {
        ElementDescribe {
            role: "button".into(),
            name: name.into(),
            ..Default::default()
        }
    }

    #[test]
    fn refuses_post_send_delete_labels() {
        for label in ["Post", "Send message", "Delete", "Publish now"] {
            let reason = classify_commit("click", &el(label), None).expect(label);
            assert!(
                matches!(reason, CommitReason::WordMatch { .. }),
                "{label}: {reason:?}"
            );
            assert!(reason.as_message().contains("needs approval"));
        }
    }

    #[test]
    fn refuses_form_submit_control() {
        let mut e = el("Save draft");
        e.is_submit = true;
        let reason = classify_commit("click", &e, None).unwrap();
        assert_eq!(reason, CommitReason::FormSubmit);
        assert!(reason.as_message().contains("needs approval"));
    }

    #[test]
    fn refuses_enter_in_form() {
        let mut e = el("Comment");
        e.role = "textbox".into();
        e.in_form = true;
        let reason = classify_commit("press", &e, Some("Enter")).unwrap();
        assert_eq!(reason, CommitReason::EnterInForm);
        assert!(reason.as_message().contains("needs approval"));
    }

    #[test]
    fn allows_preview_and_plain_type() {
        assert!(classify_commit("click", &el("Preview"), None).is_none());
        assert!(classify_commit("type", &el("Title"), None).is_none());
        let mut e = el("Search");
        e.in_form = true;
        assert!(classify_commit("press", &e, Some("Tab")).is_none());
    }

    #[test]
    fn aria_label_and_value_count() {
        let e = ElementDescribe {
            role: "button".into(),
            aria_label: "Buy now".into(),
            ..Default::default()
        };
        assert!(classify_commit("click", &e, None).is_some());
        let e2 = ElementDescribe {
            role: "button".into(),
            value: "Confirm".into(),
            ..Default::default()
        };
        assert!(classify_commit("click", &e2, None).is_some());
    }
}
