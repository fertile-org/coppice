//! Code and web citations on knowledge candidates: path validation, URL
//! sorting, anchoring to the default branch head, and storage. Nothing here
//! fails a compaction batch.
use crate::domain::Id;

use sqlx::{PgPool, Postgres, Transaction};
use std::path::Path;
use std::time::Duration;
use time::OffsetDateTime;
use crate::services::git_cmd;

pub const MAX_CITATIONS_PER_CANDIDATE: usize = 10;
const MAX_PATH_BYTES: usize = 512;
const MAX_URL_BYTES: usize = 512;
pub(crate) const GIT_TIMEOUT: Duration = Duration::from_secs(5);

/// A repo-relative path, safe to hand to git as part of a `<rev>:<path>` argument.
pub fn validate_citation_path(raw: &str) -> Result<String, String> {
    let path = raw.trim();
    if path.is_empty() {
        return Err("path is empty".into());
    }
    if path.len() > MAX_PATH_BYTES {
        return Err(format!("path is longer than {MAX_PATH_BYTES} bytes"));
    }
    if path.chars().any(char::is_control) {
        return Err("path contains a control character".into());
    }
    if path.starts_with('/') {
        return Err("path must be relative to the repository".into());
    }
    if path.starts_with('-') {
        return Err("path must not start with `-`".into());
    }
    if path.split('/').any(|part| part == "..") {
        return Err("path must not contain `..`".into());
    }
    Ok(path.to_string())
}

/// Leading RFC3986 scheme (`ALPHA *(ALPHA / DIGIT / "+" / "-" / ".") ":"`).
pub fn leading_scheme(raw: &str) -> Option<&str> {
    let bytes = raw.as_bytes();
    let first = *bytes.first()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    let mut i = 1;
    while i < bytes.len()
        && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'+' | b'-' | b'.'))
    {
        i += 1;
    }
    if i < bytes.len() && bytes[i] == b':' {
        Some(&raw[..i])
    } else {
        None
    }
}

/// Only `https` with a host and no userinfo. Other schemes return an error that
/// names the scheme so callers can reject the whole propose.
pub fn validate_citation_url(raw: &str) -> Result<String, String> {
    let url = raw.trim();
    if url.is_empty() {
        return Err("url is empty".into());
    }
    if url.len() > MAX_URL_BYTES {
        return Err(format!("url is longer than {MAX_URL_BYTES} bytes"));
    }
    if url.chars().any(char::is_control) {
        return Err("url contains a control character".into());
    }
    let Some(scheme) = leading_scheme(url) else {
        return Err("url must include a scheme".into());
    };
    let scheme_lower = scheme.to_ascii_lowercase();
    if scheme_lower != "https" {
        return Err(format!(
            "citation scheme \"{scheme_lower}\" is not allowed; only https URLs and repo-relative paths are accepted"
        ));
    }
    let after_scheme = &url[scheme.len() + 1..];
    if !after_scheme.starts_with("//") {
        return Err("https URL must include a host".into());
    }
    let authority_and_rest = &after_scheme[2..];
    if authority_and_rest.contains('@') {
        return Err("https URL must not include userinfo".into());
    }
    let host_end = authority_and_rest
        .find(['/', '?', '#'])
        .unwrap_or(authority_and_rest.len());
    let host = &authority_and_rest[..host_end];
    let hostname = host.split(':').next().unwrap_or("");
    if hostname.is_empty() {
        return Err("https URL must include a host".into());
    }
    Ok(url.to_string())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SortedCitation {
    Path(String),
    Url(String),
}

/// Sort one citation string as a URL (leading scheme) or a repo path.
/// Disallowed / invalid URL schemes fail; invalid paths return the path error.
pub fn sort_citation(raw: &str) -> Result<SortedCitation, String> {
    let trimmed = raw.trim();
    if leading_scheme(trimmed).is_some() {
        validate_citation_url(trimmed).map(SortedCitation::Url)
    } else {
        validate_citation_path(trimmed).map(SortedCitation::Path)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedCitation {
    pub path: String,
    pub commit_sha: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebCitation {
    pub url: String,
    pub retrieved_at: OffsetDateTime,
}

/// Anchor each path to the head of the repo's default branch. `commit_sha` is
/// that head when the path exists there, otherwise `None`. Never fails: a
/// missing repo, a missing branch, or a git error leaves every sha `None`.
pub async fn resolve_anchors(
    pool: &PgPool,
    repo_id: Option<Id>,
    paths: &[String],
) -> Vec<ResolvedCitation> {
    let unanchored = || {
        paths
            .iter()
            .map(|path| ResolvedCitation {
                path: path.clone(),
                commit_sha: None,
            })
            .collect::<Vec<_>>()
    };
    let (Some(repo_id), false) = (repo_id, paths.is_empty()) else {
        return unanchored();
    };
    let repo: Option<(String, String)> =
        sqlx::query_as("SELECT local_path, default_branch FROM repos WHERE id = $1")
            .bind(repo_id)
            .fetch_optional(pool)
            .await
            .unwrap_or_else(|error| {
                tracing::warn!(%error, "citation anchoring could not read the repo");
                None
            });
    let Some((local_path, branch)) = repo else {
        return unanchored();
    };
    let cwd = Path::new(&local_path);
    let Some(head) = head_sha(cwd, &branch).await else {
        return unanchored();
    };
    let mut resolved = Vec::with_capacity(paths.len());
    for path in paths {
        let exists = git_cmd::output_within(
            Some(cwd),
            &["cat-file", "-e", &format!("{head}:{path}")],
            GIT_TIMEOUT,
        )
        .await
        .is_ok_and(|output| output.status.success());
        resolved.push(ResolvedCitation {
            path: path.clone(),
            commit_sha: exists.then(|| head.clone()),
        });
    }
    resolved
}

pub(crate) async fn head_sha(cwd: &Path, branch: &str) -> Option<String> {
    let rev = format!("{branch}^{{commit}}");
    let output = git_cmd::output_within(
        Some(cwd),
        &["rev-parse", "--verify", "--quiet", "--end-of-options", &rev],
        GIT_TIMEOUT,
    )
    .await
    .ok()?;
    if !output.status.success() {
        return None;
    }
    let sha = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (sha.len() >= 40 && sha.chars().all(|c| c.is_ascii_hexdigit())).then_some(sha)
}

pub async fn insert_citations(
    tx: &mut Transaction<'_, Postgres>,
    revision_id: Id,
    repo_id: Option<Id>,
    citations: &[ResolvedCitation],
) -> Result<(), sqlx::Error> {
    for citation in citations {
        sqlx::query(
            r#"
            INSERT INTO knowledge_citations (id, revision_id, repo_id, path, commit_sha)
            VALUES ($1, $2, $3, $4, $5)
            ON CONFLICT DO NOTHING
            "#,
        )
        .bind(Id::new())
        .bind(revision_id)
        .bind(repo_id)
        .bind(&citation.path)
        .bind(&citation.commit_sha)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

/// Give a new revision the same citations, anchors included, as an earlier one.
pub async fn copy_citations(
    tx: &mut Transaction<'_, Postgres>,
    from_revision_id: Id,
    to_revision_id: Id,
) -> Result<(), sqlx::Error> {
    let rows: Vec<(Option<Id>, String, Option<String>)> = sqlx::query_as(
        r#"
        SELECT repo_id, path, commit_sha
        FROM knowledge_citations
        WHERE revision_id = $1
        "#,
    )
    .bind(from_revision_id)
    .fetch_all(&mut **tx)
    .await?;
    for (repo_id, path, commit_sha) in rows {
        sqlx::query(
            r#"
            INSERT INTO knowledge_citations (id, revision_id, repo_id, path, commit_sha)
            VALUES ($1, $2, $3, $4, $5)
            ON CONFLICT DO NOTHING
            "#,
        )
        .bind(Id::new())
        .bind(to_revision_id)
        .bind(repo_id)
        .bind(path)
        .bind(commit_sha)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

pub async fn insert_web_citations(
    tx: &mut Transaction<'_, Postgres>,
    revision_id: Id,
    citations: &[WebCitation],
) -> Result<(), sqlx::Error> {
    for citation in citations {
        sqlx::query(
            r#"
            INSERT INTO knowledge_web_citations (id, revision_id, url, retrieved_at)
            VALUES ($1, $2, $3, $4)
            ON CONFLICT DO NOTHING
            "#,
        )
        .bind(Id::new())
        .bind(revision_id)
        .bind(&citation.url)
        .bind(citation.retrieved_at)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

pub async fn copy_web_citations(
    tx: &mut Transaction<'_, Postgres>,
    from_revision_id: Id,
    to_revision_id: Id,
) -> Result<(), sqlx::Error> {
    let rows: Vec<(String, OffsetDateTime)> = sqlx::query_as(
        r#"
        SELECT url, retrieved_at
        FROM knowledge_web_citations
        WHERE revision_id = $1
        "#,
    )
    .bind(from_revision_id)
    .fetch_all(&mut **tx)
    .await?;
    for (url, retrieved_at) in rows {
        sqlx::query(
            r#"
            INSERT INTO knowledge_web_citations (id, revision_id, url, retrieved_at)
            VALUES ($1, $2, $3, $4)
            ON CONFLICT DO NOTHING
            "#,
        )
        .bind(Id::new())
        .bind(to_revision_id)
        .bind(url)
        .bind(retrieved_at)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

pub async fn list_web_citations(
    pool: &PgPool,
    revision_ids: &[Id],
) -> Result<Vec<(Id, String, OffsetDateTime)>, sqlx::Error> {
    if revision_ids.is_empty() {
        return Ok(Vec::new());
    }
    sqlx::query_as(
        r#"
        SELECT revision_id, url, retrieved_at
        FROM knowledge_web_citations
        WHERE revision_id = ANY($1)
        ORDER BY revision_id, created_at, url
        "#,
    )
    .bind(revision_ids)
    .fetch_all(pool)
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_a_plain_repo_path() {
        assert_eq!(
            validate_citation_path("server/src/lib.rs").unwrap(),
            "server/src/lib.rs"
        );
    }

    #[test]
    fn rejects_unsafe_paths() {
        for bad in [
            "../../etc/passwd",
            "a/../../b",
            "/etc/passwd",
            "--output=x",
            "",
            "   ",
            "a\0b",
        ] {
            assert!(validate_citation_path(bad).is_err(), "{bad:?} was accepted");
        }
        let long = "a".repeat(513);
        assert!(validate_citation_path(&long).is_err());
        assert!(validate_citation_path(&"a".repeat(512)).is_ok());
    }

    #[test]
    fn accepts_https_urls_with_host() {
        assert_eq!(
            validate_citation_url("https://example.com/docs").unwrap(),
            "https://example.com/docs"
        );
        assert_eq!(
            validate_citation_url("HTTPS://Example.COM/a?q=1#x").unwrap(),
            "HTTPS://Example.COM/a?q=1#x"
        );
    }

    #[test]
    fn rejects_non_https_schemes_by_name() {
        for (raw, scheme) in [
            ("javascript:alert(1)", "javascript"),
            ("file:///etc/passwd", "file"),
            ("http://example.com", "http"),
            ("data:text/plain,hi", "data"),
        ] {
            let err = validate_citation_url(raw).unwrap_err();
            assert!(err.contains(scheme), "{raw} → {err}");
            assert!(err.contains("not allowed"), "{raw} → {err}");
        }
    }

    #[test]
    fn rejects_https_without_host_or_with_userinfo() {
        assert!(validate_citation_url("https://").unwrap_err().contains("host"));
        assert!(validate_citation_url("https:///path")
            .unwrap_err()
            .contains("host"));
        assert!(validate_citation_url("https://user:pass@example.com/")
            .unwrap_err()
            .contains("userinfo"));
    }

    #[test]
    fn sort_citation_splits_urls_and_paths() {
        assert_eq!(
            sort_citation("server/src/lib.rs").unwrap(),
            SortedCitation::Path("server/src/lib.rs".into())
        );
        assert_eq!(
            sort_citation("https://docs.rs/sqlx").unwrap(),
            SortedCitation::Url("https://docs.rs/sqlx".into())
        );
        assert!(sort_citation("javascript:x")
            .unwrap_err()
            .contains("javascript"));
        assert!(sort_citation("../etc/passwd").is_err());
    }
}
