//! Read and save the user's config file without rewriting comments or layout.
//!
//! Validation uses the same figment load and [`crate::KnowledgeConfig::validate`]
//! path as startup. The bytes written are the editor text, not a reserialization.

use std::io;
use std::path::{Path, PathBuf};

use figment::providers::{Format, Toml};
use sha2::{Digest, Sha256};
use toml_edit::Item;

use crate::connector_file::write_toml_atomic;
use crate::AppConfig;

/// A config file the editor can show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigDocument {
    pub text: String,
    pub revision: String,
    pub backup_available: bool,
}

/// Result of a verbatim save.
#[derive(Debug, Clone, PartialEq)]
pub struct SaveOutcome {
    pub revision: String,
    pub restart_required: bool,
    pub backup_available: bool,
    pub parsed: AppConfig,
}

/// Parse or schema failure. `line` and `column` are 1-based.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigTextError {
    pub line: u32,
    pub column: u32,
    pub message: String,
}

#[derive(Debug)]
pub enum SaveError {
    Invalid(ConfigTextError),
    Conflict { text: String, revision: String },
    Io(io::Error),
}

impl From<io::Error> for SaveError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// `config.toml` → `config.toml.bak` in the same directory.
pub fn backup_path(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .unwrap_or_else(|| std::ffi::OsStr::new("config.toml"))
        .to_os_string();
    name.push(".bak");
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(name),
        _ => PathBuf::from(name),
    }
}

/// Stable identity of the file bytes, used to detect edits made outside the editor.
pub fn content_revision(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn read_config_document(path: &Path) -> io::Result<ConfigDocument> {
    let text = if path.is_file() {
        std::fs::read_to_string(path)?
    } else {
        String::new()
    };
    Ok(ConfigDocument {
        revision: content_revision(text.as_bytes()),
        backup_available: backup_path(path).is_file(),
        text,
    })
}

pub fn read_backup_text(path: &Path) -> io::Result<Option<String>> {
    let backup = backup_path(path);
    if !backup.is_file() {
        return Ok(None);
    }
    Ok(Some(std::fs::read_to_string(backup)?))
}

/// `text` with the key at `path` set to `value`, or removed when `value` is
/// `None`. Missing tables are added; comments and the rest of the file stay.
pub fn set_setting(
    text: &str,
    path: &[String],
    value: Option<&toml::Value>,
) -> Result<String, ConfigTextError> {
    let mut doc = text
        .parse::<toml_edit::DocumentMut>()
        .map_err(|error| error_from_toml_edit(text, &error))?;
    let Some((key, parents)) = path.split_last() else {
        return Ok(text.to_string());
    };
    let mut table = doc.as_table_mut();
    for (depth, segment) in parents.iter().enumerate() {
        if value.is_none() && !table.contains_key(segment) {
            return Ok(doc.to_string());
        }
        let item = table.entry(segment).or_insert_with(|| {
            let mut new = toml_edit::Table::new();
            // `[agent.connectors.x]` rather than an empty `[agent]` header.
            new.set_implicit(depth + 1 < parents.len());
            Item::Table(new)
        });
        let Some(next) = item.as_table_mut() else {
            return Err(ConfigTextError {
                line: 1,
                column: 1,
                message: format!(
                    "Settings can't edit {} here because the file doesn't use a [table] for it.",
                    parents[..=depth].join(".")
                ),
            });
        };
        table = next;
    }
    match value {
        Some(value) => {
            table.insert(key, Item::Value(edit_value(value)));
        }
        None => {
            table.remove(key);
        }
    }
    Ok(doc.to_string())
}

fn edit_value(value: &toml::Value) -> toml_edit::Value {
    match value {
        toml::Value::String(text) => text.as_str().into(),
        toml::Value::Integer(number) => (*number).into(),
        toml::Value::Float(number) => (*number).into(),
        toml::Value::Boolean(flag) => (*flag).into(),
        toml::Value::Datetime(datetime) => datetime.to_string().into(),
        toml::Value::Array(items) => {
            toml_edit::Value::Array(items.iter().map(edit_value).collect())
        }
        toml::Value::Table(table) => {
            let mut inline = toml_edit::InlineTable::new();
            for (key, item) in table {
                inline.insert(key, edit_value(item));
            }
            toml_edit::Value::InlineTable(inline)
        }
    }
}

fn error_from_toml_edit(text: &str, error: &toml_edit::TomlError) -> ConfigTextError {
    let (line, column) = error
        .span()
        .map(|span| offset_line_col(text, span.start))
        .unwrap_or((1, 1));
    ConfigTextError {
        line,
        column,
        message: single_line(error.message()),
    }
}

/// Same parser and checks as startup, and Save rejects a `retention_days` outside 3, 7, 14, and 30.
///
/// A `[keybindings]` line Coppice cannot use does not fail the file. It is
/// skipped and recorded on the parsed config.
pub fn validate_config_text(text: &str) -> Result<AppConfig, ConfigTextError> {
    let figment = AppConfig::defaults_figment().merge(Toml::string(text));
    let mut config = match AppConfig::load_figment(figment) {
        Ok(config) => config,
        Err(error) => return Err(error_from_figment(text, &error)),
    };
    check_logs_retention(text)?;
    config.keybindings = crate::keybindings::from_document(text);
    Ok(config)
}

/// Shown when Save rejects `[logs] retention_days`.
pub const RETENTION_DAYS_MESSAGE: &str = "Set logs.retention_days to 3, 7, 14, or 30.";

/// An explicit `retention_days` must be 3, 7, 14, or 30. A missing key stays the default.
fn check_logs_retention(text: &str) -> Result<(), ConfigTextError> {
    let Ok(doc) = toml_edit::ImDocument::<&str>::parse(text) else {
        return Ok(());
    };
    let Some(item) = doc.get("logs").and_then(|logs| logs.get("retention_days")) else {
        return Ok(());
    };
    if item.as_integer().is_some_and(|value| {
        u32::try_from(value).is_ok_and(|days| crate::LOG_RETENTION_DAYS.contains(&days))
    }) {
        return Ok(());
    }
    let start = item.span().map(|span| span.start).unwrap_or(0);
    let (line, column) = offset_line_col(text, start);
    Err(ConfigTextError {
        line,
        column,
        message: RETENTION_DAYS_MESSAGE.to_string(),
    })
}

/// True when applying `after` needs a process restart.
///
/// Live keys match [`crate::settings_catalog::setting_applies_live`]: connectors
/// (except OpenCode command / serve hostname), keybindings, log retention, and
/// worker count. Everything else needs a restart.
pub fn changes_need_restart(before: &AppConfig, after: &AppConfig) -> bool {
    let mut before = before.clone();
    let mut after = after.clone();
    mask_live_settings(&mut before);
    mask_live_settings(&mut after);
    // Only where a path points matters, not how it was spelled.
    before.written_paths.clear();
    after.written_paths.clear();
    before != after
}

/// Zero live-applied fields so equality ignores settings that do not need a restart.
fn mask_live_settings(config: &mut AppConfig) {
    let opencode_command = config.agent.connectors.opencode.command.clone();
    let opencode_hostname = config.agent.connectors.opencode.serve_hostname.clone();
    config.agent.connectors = crate::AgentConnectorsConfig::default();
    config.agent.connectors.opencode.command = opencode_command;
    config.agent.connectors.opencode.serve_hostname = opencode_hostname;
    config.keybindings = crate::keybindings::Keybindings::default();
    config.logs.retention_days = 0;
    config.agent.worker_count = 0;
}

/// Catalog settings in `changed_paths` that need a restart, with UI labels.
pub fn restart_settings_for_paths(
    changed_paths: &[Vec<String>],
    desktop: bool,
) -> Vec<crate::settings_catalog::RestartSetting> {
    crate::settings_catalog::catalog(desktop)
        .into_iter()
        .filter(|spec| {
            spec.restart && changed_paths.iter().any(|path| path == &spec.path)
        })
        .map(|spec| crate::settings_catalog::RestartSetting {
            key: spec.key(),
            label: crate::settings_catalog::setting_label(&spec.path),
        })
        .collect()
}

/// Validate `text`, then replace `path` with those exact bytes.
///
/// A stale `base_revision` writes nothing. A last-good backup is updated only
/// when the file currently on disk itself validates.
pub fn save_config_verbatim(
    path: &Path,
    text: &str,
    base_revision: &str,
) -> Result<SaveOutcome, SaveError> {
    let parsed = validate_config_text(text).map_err(SaveError::Invalid)?;
    let current_text = if path.is_file() {
        std::fs::read_to_string(path)?
    } else {
        String::new()
    };
    let current_revision = content_revision(current_text.as_bytes());
    if current_revision != base_revision {
        return Err(SaveError::Conflict {
            text: current_text,
            revision: current_revision,
        });
    }

    let restart_required = match validate_config_text(&current_text) {
        Ok(previous) => changes_need_restart(&previous, &parsed),
        Err(_) => true,
    };

    if path.is_file() && validate_config_text(&current_text).is_ok() {
        write_toml_atomic(&backup_path(path), &current_text)?;
    }
    write_toml_atomic(path, text)?;

    Ok(SaveOutcome {
        revision: content_revision(text.as_bytes()),
        restart_required,
        backup_available: backup_path(path).is_file(),
        parsed,
    })
}

fn error_from_figment(text: &str, error: &figment::Error) -> ConfigTextError {
    if let Err(syntax) = toml::from_str::<toml::Value>(text) {
        let (line, column) = syntax
            .span()
            .map(|span| offset_line_col(text, span.start))
            .unwrap_or((1, 1));
        return ConfigTextError {
            line,
            column,
            message: single_line(syntax.message()),
        };
    }
    let message = single_line(&error.kind.to_string());
    let key = if error.path.is_empty() {
        None
    } else {
        Some(error.path.join("."))
    };
    let (line, column) = key
        .as_deref()
        .and_then(|key| lookup_span(text, key))
        .or_else(|| line_col_for_message(text, &message))
        .unwrap_or((1, 1));
    ConfigTextError {
        line,
        column,
        message,
    }
}

fn single_line(message: &str) -> String {
    message.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn line_col_for_message(text: &str, message: &str) -> Option<(u32, u32)> {
    let mut best: Option<&str> = None;
    for candidate in dotted_candidates(message).chain(quoted_candidates(message)) {
        let candidate = candidate.strip_prefix("default.").unwrap_or(candidate);
        if lookup_span(text, candidate).is_none() {
            continue;
        }
        if best.is_none_or(|current| candidate.len() > current.len()) {
            best = Some(candidate);
        }
    }
    best.and_then(|key| lookup_span(text, key))
}

fn dotted_candidates(message: &str) -> impl Iterator<Item = &str> {
    let bytes = message.as_bytes();
    let mut found = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if is_key_start(bytes[index]) {
            let start = index;
            index += 1;
            let mut has_dot = false;
            while index < bytes.len() && is_key_char(bytes[index]) {
                if bytes[index] == b'.' {
                    has_dot = true;
                }
                index += 1;
            }
            if has_dot {
                let mut end = index;
                while end > start && bytes[end - 1] == b'.' {
                    end -= 1;
                }
                if end > start && message[start..end].contains('.') {
                    found.push(&message[start..end]);
                }
            }
        } else {
            index += 1;
        }
    }
    found.into_iter()
}

fn quoted_candidates(message: &str) -> impl Iterator<Item = &str> {
    let mut found = Vec::new();
    let mut rest = message;
    while let Some(start) = rest.find('"') {
        rest = &rest[start + 1..];
        let Some(end) = rest.find('"') else {
            break;
        };
        found.push(&rest[..end]);
        rest = &rest[end + 1..];
    }
    found.into_iter()
}

fn is_key_start(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || byte == b'_'
}

fn is_key_char(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-' || byte == b'.'
}

fn lookup_span(text: &str, dotted: &str) -> Option<(u32, u32)> {
    let dotted = dotted.strip_prefix("default.").unwrap_or(dotted);
    let doc = toml_edit::ImDocument::<&str>::parse(text).ok()?;
    let mut table = doc.as_table();
    let keys: Vec<&str> = dotted.split('.').filter(|key| !key.is_empty()).collect();
    if keys.is_empty() {
        return None;
    }
    for (index, key) in keys.iter().enumerate() {
        let child = table.get(key)?;
        if index + 1 == keys.len() {
            let start = item_span_start(child).or_else(|| key_span_start(table, key))?;
            return Some(offset_line_col(text, start));
        }
        table = child.as_table()?;
    }
    None
}

fn item_span_start(item: &Item) -> Option<usize> {
    item.span().map(|span| span.start)
}

fn key_span_start(table: &toml_edit::Table, key: &str) -> Option<usize> {
    table
        .key(key)
        .and_then(|key| key.span())
        .map(|span| span.start)
}

fn offset_line_col(text: &str, offset: usize) -> (u32, u32) {
    let mut line = 1u32;
    let mut column = 1u32;
    for (index, ch) in text.char_indices() {
        if index >= offset {
            break;
        }
        if ch == '\n' {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
    }
    (line, column)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn respelling_a_path_needs_no_restart() {
        let before =
            validate_config_text("[agent]\nworktrees_path = \"./data/worktrees\"\n").unwrap();
        let same = validate_config_text("[agent]\nworktrees_path = \"data/worktrees\"\n").unwrap();
        let moved = validate_config_text("[agent]\nworktrees_path = \"data/other\"\n").unwrap();
        assert!(!changes_need_restart(&before, &same));
        assert!(changes_need_restart(&before, &moved));
    }

    fn write(path: &Path, text: &str) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn commented_config_is_saved_exactly_and_backs_up_the_previous_text() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let original = "# keep me\n\n[server]\nport = 5000 # inline\n";
        write(&path, original);
        let next = "# keep me\n\n[server]\nport = 5001 # inline\n\n# tail\n";

        let outcome = save_config_verbatim(&path, next, &content_revision(original.as_bytes()))
            .expect("save");

        assert_eq!(std::fs::read_to_string(&path).unwrap(), next);
        assert_eq!(
            std::fs::read_to_string(backup_path(&path)).unwrap(),
            original
        );
        assert!(outcome.restart_required);
        assert!(outcome.backup_available);
        assert_eq!(outcome.parsed.server.port, 5001);
        let names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert!(
            names.iter().all(|name| !name.contains("writing")),
            "{names:?}"
        );
    }

    #[test]
    fn comment_only_edit_does_not_need_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let original = "# keep\n[server]\nport = 5000\n";
        write(&path, original);
        let next = "# keep\n# added\n[server]\nport = 5000\n";

        let outcome = save_config_verbatim(&path, next, &content_revision(original.as_bytes()))
            .expect("save");

        assert_eq!(std::fs::read_to_string(&path).unwrap(), next);
        assert!(!outcome.restart_required);
    }

    #[test]
    fn connector_flag_edit_does_not_need_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let original = "# note\n[agent.connectors.claude-code]\nenabled = false\n";
        write(&path, original);
        let next = "# note\n[agent.connectors.claude-code]\nenabled = true\n";

        let outcome = save_config_verbatim(&path, next, &content_revision(original.as_bytes()))
            .expect("save");

        assert!(
            !outcome.restart_required,
            "connector changes are applied live"
        );
        assert_eq!(
            outcome.parsed.agent.connectors.claude_code.enabled,
            Some(true)
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), next);
    }

    #[test]
    fn keybinding_edit_does_not_need_a_restart_and_keeps_the_section() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let original = "# keep\n[server]\nport = 5000\n";
        write(&path, original);
        let next = "\
# keep
[server]
port = 5000

[keybindings]
\"palette.open\" = \"Mod+P\"
\"ticket.create\" = \"\"
";

        let outcome = save_config_verbatim(&path, next, &content_revision(original.as_bytes()))
            .expect("save");

        assert_eq!(std::fs::read_to_string(&path).unwrap(), next);
        assert!(
            !outcome.restart_required,
            "shortcut overrides apply without a restart"
        );
        let shown = outcome.parsed.keybindings.api();
        assert!(
            matches!(
                &shown.overrides["palette.open"][0],
                crate::keybindings::ParsedBinding::Chord { chord }
                    if chord.key == "p" && chord.mod_key
            ),
            "{:?}",
            shown.overrides.get("palette.open")
        );
        assert_eq!(shown.overrides.get("ticket.create").map(Vec::len), Some(0));
        assert!(shown.warnings.is_empty());
        let shown = read_config_document(&path).expect("read");
        assert!(
            shown.text.contains("[keybindings]"),
            "the settings document keeps the section:\n{}",
            shown.text
        );
    }

    #[test]
    fn skipped_keybinding_is_saved_and_a_sibling_still_applies() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let original = "# keep\n[server]\nport = 5000\n";
        write(&path, original);
        let next = "\
# keep
[server]
port = 5000

[keybindings]
\"nope\" = \"J\"
\"palette.open\" = \"Mod+P\"
\"ticket.create\" = \"Ctrl+K\"
";

        let outcome = save_config_verbatim(&path, next, &content_revision(original.as_bytes()))
            .expect("skipped shortcuts still save");

        assert_eq!(std::fs::read_to_string(&path).unwrap(), next);
        assert!(!outcome.restart_required);
        let shown = outcome.parsed.keybindings.api();
        assert!(matches!(
            &shown.overrides["palette.open"][0],
            crate::keybindings::ParsedBinding::Chord { chord }
                if chord.key == "p" && chord.mod_key
        ));
        assert!(!shown.overrides.contains_key("ticket.create"));
        assert!(!shown.overrides.contains_key("nope"));
        assert_eq!(
            shown.warnings,
            vec![
                "No command called \"nope\". No shortcut was changed.".to_string(),
                "Couldn't read \"Ctrl+K\". Write it like \"Mod+K\" or \"G then B\". Create ticket keeps its default.".to_string(),
            ]
        );
    }

    #[test]
    fn opencode_hostname_change_needs_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let original = "# note\n";
        write(&path, original);
        let next = "# note\n[agent.connectors.opencode]\nserve_hostname = \"localhost\"\n";

        let outcome = save_config_verbatim(&path, next, &content_revision(original.as_bytes()))
            .expect("save");

        assert!(outcome.restart_required);
    }

    #[test]
    fn invalid_text_does_not_write_or_replace_the_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let original = "# keep me\n[server]\nport = 5000\n";
        write(&path, original);
        let backup = "# last good\n[server]\nport = 1\n";
        write(&backup_path(&path), backup);
        let bad = "# keep me\n[server]\nport = [\n";

        let error = save_config_verbatim(&path, bad, &content_revision(original.as_bytes()))
            .expect_err("invalid");

        let SaveError::Invalid(detail) = error else {
            panic!("expected invalid");
        };
        assert_eq!(detail.line, 4, "{}", detail.message);
        assert_eq!(detail.message, "invalid array expected `]`");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        assert_eq!(std::fs::read_to_string(backup_path(&path)).unwrap(), backup);
    }

    #[test]
    fn retention_days_change_does_not_need_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let original = "[logs]\nretention_days = 14\n";
        write(&path, original);
        let next = "[logs]\nretention_days = 30\n";

        let outcome = save_config_verbatim(&path, next, &content_revision(original.as_bytes()))
            .expect("save");

        assert!(!outcome.restart_required);
        assert_eq!(outcome.parsed.logs.retention_days, 30);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), next);
    }

    #[test]
    fn worker_count_change_does_not_need_a_restart() {
        let before = validate_config_text("[agent]\nworker_count = 2\n").unwrap();
        let after = validate_config_text("[agent]\nworker_count = 4\n").unwrap();
        assert!(!changes_need_restart(&before, &after));
        assert_eq!(
            restart_settings_for_paths(
                &[vec!["agent".into(), "worker_count".into()]],
                false
            ),
            Vec::<crate::settings_catalog::RestartSetting>::new()
        );
        assert_eq!(
            restart_settings_for_paths(
                &[vec![
                    "storage".into(),
                    "run_artifacts_retention_days".into()
                ]],
                false
            ),
            vec![crate::settings_catalog::RestartSetting {
                key: "storage.run_artifacts_retention_days".into(),
                label: "Run artifacts retention days".into(),
            }]
        );
    }

    #[test]
    fn logs_dir_change_still_needs_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let original = "[logs]\ndir = \"./data/logs\"\n";
        write(&path, original);
        let next = "[logs]\ndir = \"/tmp/coppice-logs\"\n";

        let outcome = save_config_verbatim(&path, next, &content_revision(original.as_bytes()))
            .expect("save");

        assert!(outcome.restart_required);
        assert_eq!(outcome.parsed.logs.dir, "/tmp/coppice-logs");
    }

    #[test]
    fn retention_days_rejects_a_value_outside_the_list() {
        let text = "# head\n[logs]\nretention_days = 10\n";
        let error = validate_config_text(text).expect_err("days");
        assert_eq!(error.line, 3, "{}", error.message);
        assert_eq!(error.message, RETENTION_DAYS_MESSAGE);
    }

    #[test]
    fn missing_retention_days_stays_fourteen() {
        let config = validate_config_text("[logs]\ndir = \"./data/logs\"\n").expect("loads");
        assert_eq!(config.logs.retention_days, 14);
        assert_eq!(config.logs.effective_retention_days(), 14);
    }

    #[test]
    fn schema_error_points_at_the_key_and_uses_the_validator_message() {
        let text = "# head\n[knowledge.retrieval]\ntop_k = 0\n";
        let error = validate_config_text(text).expect_err("top_k");
        assert_eq!(error.line, 3, "{}", error.message);
        assert_eq!(
            error.message,
            "knowledge.retrieval.top_k must be between 1 and 20"
        );
    }

    #[test]
    fn type_error_points_at_the_value_line() {
        let text = "# head\n[server]\nport = \"nope\"\n";
        let error = validate_config_text(text).expect_err("type");
        assert_eq!(error.line, 3, "{}", error.message);
        assert_eq!(
            error.message,
            "invalid type: found string \"nope\", expected u16"
        );
    }

    #[test]
    fn stale_revision_does_not_clobber() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let original = "# disk\n[server]\nport = 5000\n";
        write(&path, original);

        let error = save_config_verbatim(&path, "# disk\n[server]\nport = 5002\n", "stale")
            .expect_err("conflict");

        let SaveError::Conflict { text, revision } = error else {
            panic!("expected conflict");
        };
        assert_eq!(text, original);
        assert_eq!(revision, content_revision(original.as_bytes()));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        assert!(!backup_path(&path).exists());
    }

    #[test]
    fn invalid_file_on_disk_does_not_become_the_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let good = "# good\n[server]\nport = 9\n";
        write(&backup_path(&path), good);
        let bad = "port = [\n";
        write(&path, bad);
        let next = "# fixed\n[server]\nport = 9\n";

        let outcome =
            save_config_verbatim(&path, next, &content_revision(bad.as_bytes())).expect("save");

        assert!(outcome.restart_required);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), next);
        assert_eq!(std::fs::read_to_string(backup_path(&path)).unwrap(), good);
    }

    #[test]
    fn set_setting_keeps_comments_and_adds_tables() {
        let path = |key: &str| -> Vec<String> { key.split('.').map(str::to_string).collect() };
        let text = "# my settings\n[git]\n# who commits\nauthor_name = \"Me\"\n";
        let next = set_setting(
            text,
            &path("git.push_enabled"),
            Some(&toml::Value::Boolean(true)),
        )
        .unwrap();
        assert_eq!(
            next,
            "# my settings\n[git]\n# who commits\nauthor_name = \"Me\"\npush_enabled = true\n"
        );

        let mut connector = path("agent.connectors.claude-code");
        connector.push("enabled".into());
        let added = set_setting(&next, &connector, Some(&toml::Value::Boolean(false))).unwrap();
        assert!(
            added.contains("[agent.connectors.claude-code]\nenabled = false"),
            "{added}"
        );
        assert!(!added.contains("[agent]\n"), "{added}");
        validate_config_text(&added).unwrap();

        let shortcut = vec!["keybindings".to_string(), "palette.open".to_string()];
        let keys = set_setting("", &shortcut, Some(&toml::Value::String("Mod+P".into()))).unwrap();
        assert_eq!(keys, "[keybindings]\n\"palette.open\" = \"Mod+P\"\n");

        let reset = set_setting(&next, &path("git.author_name"), None).unwrap();
        assert_eq!(reset, "# my settings\n[git]\npush_enabled = true\n");
        assert_eq!(
            set_setting(text, &path("mcp.call_timeout_secs"), None).unwrap(),
            text
        );
    }

    #[test]
    fn set_setting_refuses_a_key_where_the_file_has_a_value() {
        let path: Vec<String> = ["git", "push_enabled"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let err = set_setting("git = 1\n", &path, Some(&toml::Value::Boolean(true))).unwrap_err();
        assert!(err.message.contains("git"), "{err:?}");
        assert!(set_setting("[git\n", &path, None).is_err());
    }
}
