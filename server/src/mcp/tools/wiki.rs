use crate::domain::Id;
use crate::mcp::tools::{ToolCtx, ToolError};
use crate::services::wiki_service::WikiService;
use serde_json::{json, Value};
use std::path::PathBuf;

async fn ticket_repo_local_path(ctx: &ToolCtx<'_>) -> Result<Option<PathBuf>, ToolError> {
    let Some(ticket_id) = ctx.scope.ticket_id else {
        return Ok(None);
    };
    let row: Option<(Option<Id>, Option<String>)> = sqlx::query_as(
        r#"
        SELECT t.repo_id, r.local_path
        FROM tickets t
        LEFT JOIN repos r ON r.id = t.repo_id
        WHERE t.id = $1
        "#,
    )
    .bind(ticket_id)
    .fetch_optional(ctx.pool)
    .await?;
    Ok(row.and_then(|(_, path)| path.map(PathBuf::from)))
}

fn service(ctx: &ToolCtx<'_>) -> WikiService {
    WikiService::new(&ctx.state.config.storage.wiki_dir)
}

fn wiki_err(err: crate::services::wiki_service::WikiError) -> ToolError {
    match err {
        crate::services::wiki_service::WikiError::NotFound => {
            ToolError::NotFound("wiki page not found".into())
        }
        crate::services::wiki_service::WikiError::Validation(message) => {
            ToolError::InvalidArgs(message)
        }
        crate::services::wiki_service::WikiError::Unreachable(message) => {
            ToolError::InvalidArgs(message)
        }
        crate::services::wiki_service::WikiError::Io(err) => ToolError::Internal(err.into()),
    }
}

/// Full bodies of must-follow pages in the merged global+repo view.
pub async fn call_wiki_required(ctx: &ToolCtx<'_>, _args: Value) -> Result<Value, ToolError> {
    let repo_path = ticket_repo_local_path(ctx).await?;
    let pages = service(ctx)
        .required_pages(repo_path.as_deref())
        .map_err(wiki_err)?;
    Ok(json!({ "pages": pages }))
}

/// Optional pages (path, title, description) in the merged view.
pub async fn call_wiki_list(ctx: &ToolCtx<'_>, _args: Value) -> Result<Value, ToolError> {
    let repo_path = ticket_repo_local_path(ctx).await?;
    let pages = service(ctx)
        .list_optional(repo_path.as_deref())
        .map_err(wiki_err)?;
    Ok(json!({ "pages": pages }))
}

/// One merged page by path.
pub async fn call_wiki_get(ctx: &ToolCtx<'_>, args: Value) -> Result<Value, ToolError> {
    let path = args
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .ok_or_else(|| ToolError::InvalidArgs("path is required".into()))?;
    let repo_path = ticket_repo_local_path(ctx).await?;
    let page = service(ctx)
        .get_merged(path, repo_path.as_deref())
        .map_err(wiki_err)?;
    Ok(json!({ "page": page }))
}

#[cfg(test)]
mod tests {
    use crate::services::wiki_service::{WikiScopeRef, WikiService};
    use tempfile::tempdir;

    #[test]
    fn merge_prefers_repo_over_global() {
        let dir = tempdir().unwrap();
        let global = dir.path().join("wiki");
        let repo = dir.path().join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        let svc = WikiService::new(&global);
        svc.upsert_page(
            &WikiScopeRef::global(),
            "shared.md",
            &crate::services::wiki_service::WikiPageWrite {
                title: "G".into(),
                must_follow: true,
                description: String::new(),
                body: "global".into(),
            },
            &[],
        )
        .unwrap();
        let wiki = repo.join(".coppice/wiki");
        std::fs::create_dir_all(&wiki).unwrap();
        std::fs::write(
            wiki.join("shared.md"),
            "---\ntitle: \"R\"\nmustFollow: true\ndescription: \"\"\n---\n\nrepo\n",
        )
        .unwrap();
        let required = svc.required_pages(Some(repo.as_path())).unwrap();
        assert_eq!(required.len(), 1);
        assert_eq!(required[0].body.trim_end(), "repo");
    }
}
