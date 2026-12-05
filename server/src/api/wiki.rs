use crate::api::auth::{pool_from_state, AuthUser};
use crate::domain::Id;
use crate::middleware::admin::AdminUser;
use crate::services::repo_service::RepoService;
use crate::services::wiki_service::{
    RepoWikiRoot, WikiError, WikiPageWrite, WikiScopeKind, WikiScopeRef, WikiService,
};
use crate::AppState;
use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/wiki/tree", get(wiki_tree))
        .route(
            "/api/wiki/page",
            get(get_page).put(upsert_page).delete(delete_page),
        )
        .route("/api/wiki/reorder", post(reorder_pages))
}

#[derive(Debug)]
struct WikiApiError {
    status: StatusCode,
    message: String,
}

impl WikiApiError {
    fn from_wiki(error: WikiError) -> Self {
        match error {
            WikiError::NotFound => Self {
                status: StatusCode::NOT_FOUND,
                message: error.to_string(),
            },
            WikiError::Validation(message) => Self {
                status: StatusCode::BAD_REQUEST,
                message,
            },
            WikiError::Unreachable(message) => Self {
                status: StatusCode::BAD_REQUEST,
                message,
            },
            WikiError::Io(err) => {
                tracing::error!(error = %err, "wiki io error");
                Self {
                    status: StatusCode::INTERNAL_SERVER_ERROR,
                    message: "Wiki operation failed.".into(),
                }
            }
        }
    }
}

impl IntoResponse for WikiApiError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(serde_json::json!({ "message": self.message })),
        )
            .into_response()
    }
}

async fn load_repos(state: &AppState) -> Result<Vec<RepoWikiRoot>, WikiApiError> {
    let pool = pool_from_state(state).map_err(|status| WikiApiError {
        status,
        message: "Database unavailable.".into(),
    })?;
    let repos = RepoService::new(pool)
        .list_all()
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "wiki list repos");
            WikiApiError {
                status: StatusCode::INTERNAL_SERVER_ERROR,
                message: "Wiki operation failed.".into(),
            }
        })?;
    Ok(repos
        .into_iter()
        .map(|r| RepoWikiRoot {
            id: r.id,
            name: r.name,
            local_path: PathBuf::from(r.local_path),
        })
        .collect())
}

fn wiki_service(state: &AppState) -> WikiService {
    WikiService::new(&state.config.storage.wiki_dir)
}

async fn wiki_tree(
    State(state): State<Arc<AppState>>,
    _user: AuthUser,
) -> Result<impl IntoResponse, WikiApiError> {
    let repos = load_repos(&state).await?;
    Ok(Json(wiki_service(&state).tree(&repos)))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageQuery {
    scope: WikiScopeKind,
    #[serde(default)]
    repo_id: Option<Id>,
    path: String,
}

fn scope_from_query(q: &PageQuery) -> Result<WikiScopeRef, WikiApiError> {
    match q.scope {
        WikiScopeKind::Global => Ok(WikiScopeRef::global()),
        WikiScopeKind::Repo => {
            let repo_id = q.repo_id.ok_or_else(|| WikiApiError {
                status: StatusCode::BAD_REQUEST,
                message: "repoId is required for repo scope".into(),
            })?;
            Ok(WikiScopeRef::repo(repo_id))
        }
    }
}

async fn get_page(
    State(state): State<Arc<AppState>>,
    _user: AuthUser,
    Query(query): Query<PageQuery>,
) -> Result<impl IntoResponse, WikiApiError> {
    let scope = scope_from_query(&query)?;
    let repos = load_repos(&state).await?;
    let page = wiki_service(&state)
        .get_page(&scope, &query.path, &repos)
        .map_err(WikiApiError::from_wiki)?;
    Ok(Json(page))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpsertBody {
    scope: WikiScopeKind,
    #[serde(default)]
    repo_id: Option<Id>,
    path: String,
    title: String,
    #[serde(default)]
    must_follow: bool,
    #[serde(default)]
    description: String,
    #[serde(default)]
    body: String,
}

async fn upsert_page(
    State(state): State<Arc<AppState>>,
    _admin: AdminUser,
    Json(body): Json<UpsertBody>,
) -> Result<impl IntoResponse, WikiApiError> {
    let scope = match body.scope {
        WikiScopeKind::Global => WikiScopeRef::global(),
        WikiScopeKind::Repo => {
            let repo_id = body.repo_id.ok_or_else(|| WikiApiError {
                status: StatusCode::BAD_REQUEST,
                message: "repoId is required for repo scope".into(),
            })?;
            WikiScopeRef::repo(repo_id)
        }
    };
    let repos = load_repos(&state).await?;
    let page = wiki_service(&state)
        .upsert_page(
            &scope,
            &body.path,
            &WikiPageWrite {
                title: body.title,
                must_follow: body.must_follow,
                description: body.description,
                body: body.body,
            },
            &repos,
        )
        .map_err(WikiApiError::from_wiki)?;
    Ok(Json(page))
}

async fn delete_page(
    State(state): State<Arc<AppState>>,
    _admin: AdminUser,
    Query(query): Query<PageQuery>,
) -> Result<impl IntoResponse, WikiApiError> {
    let scope = scope_from_query(&query)?;
    let repos = load_repos(&state).await?;
    wiki_service(&state)
        .delete_page(&scope, &query.path, &repos)
        .map_err(WikiApiError::from_wiki)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReorderBody {
    scope: WikiScopeKind,
    #[serde(default)]
    repo_id: Option<Id>,
    /// Empty string = wiki root; otherwise one folder name.
    #[serde(default)]
    parent: String,
    ordered_names: Vec<String>,
}

#[derive(Debug, Serialize)]
struct OkBody {
    ok: bool,
}

async fn reorder_pages(
    State(state): State<Arc<AppState>>,
    _admin: AdminUser,
    Json(body): Json<ReorderBody>,
) -> Result<impl IntoResponse, WikiApiError> {
    let scope = match body.scope {
        WikiScopeKind::Global => WikiScopeRef::global(),
        WikiScopeKind::Repo => {
            let repo_id = body.repo_id.ok_or_else(|| WikiApiError {
                status: StatusCode::BAD_REQUEST,
                message: "repoId is required for repo scope".into(),
            })?;
            WikiScopeRef::repo(repo_id)
        }
    };
    let repos = load_repos(&state).await?;
    wiki_service(&state)
        .reorder(&scope, &body.parent, &body.ordered_names, &repos)
        .map_err(WikiApiError::from_wiki)?;
    Ok(Json(OkBody { ok: true }))
}
