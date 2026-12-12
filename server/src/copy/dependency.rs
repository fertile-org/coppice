//! Dependency link and start-guard copy.

pub const SELF_LINK: &str = "A ticket cannot depend on itself.";
pub const CROSS_BOARD: &str = "Dependencies must be on the same board.";
pub const CYCLE: &str = "That dependency would create a cycle.";
pub const DEP_NOT_FOUND: &str = "Dependency ticket not found.";
pub const LINK_NOT_FOUND: &str = "Dependency link not found.";

pub fn waiting_blocks_status(labels: &[String]) -> String {
    format!(
        "This ticket is waiting on {}.",
        join_labels(labels)
    )
}

pub fn waiting_blocks_run(labels: &[String]) -> String {
    format!(
        "Cannot start work while waiting on {}.",
        join_labels(labels)
    )
}

pub fn force_warning(labels: &[String]) -> String {
    format!(
        "Forced past unmet dependencies (waiting on {}).",
        join_labels(labels)
    )
}

fn join_labels(labels: &[String]) -> String {
    match labels {
        [] => "dependencies".to_string(),
        [one] => one.clone(),
        [a, b] => format!("{a} and {b}"),
        many => {
            let (last, rest) = many.split_last().expect("non-empty");
            format!("{} and {last}", rest.join(", "))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn join_two_and_many() {
        assert_eq!(
            waiting_blocks_status(&["A".into(), "B".into()]),
            "This ticket is waiting on A and B."
        );
        assert_eq!(
            force_warning(&["A".into(), "B".into(), "C".into()]),
            "Forced past unmet dependencies (waiting on A, B and C)."
        );
    }
}
