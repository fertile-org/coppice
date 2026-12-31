use crate::domain::Id;
use std::path::{Path, PathBuf};

use crate::crypto::SecretStore;
use crate::services::git_ops::{
    fetch_default_refspec, git_head_sha, git_ref_exists, git_rev_parse, git_status_clean,
    list_local_branches, network_remote, push_argv, push_gate, push_refspec, run_git,
    run_git_capture, sanitize_token, GitOpsError,
};
use crate::services::git_state_service::state_from_review;
use crate::services::github_auth::{
    self, github_host_from_remote, looks_like_auth_failure, GithubAccessKind, TokenSource,
};
use crate::services::human_review_service::{
    normalize_sha, reviewed_sha_matches, HumanReviewError, HumanReviewService,
};
use crate::services::pr_create_url::{
    build_pr_create_url, github_com_owner_repo, https_remote_url,
};
use crate::services::secret_service::SecretService;
use crate::services::ticket_service::{TicketError, TicketService};
use crate::services::worktree_service::{
    compute_paths, finalize_worktree_git, resolve_stored_branch, sync_worktree_to_branch_tip,
    GitAuthor, WorktreeError,
};
use sqlx::PgPool;
use sqlx::Row;

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TicketGitInfo {
    pub ticket_branch: String,
    pub worktree_path: String,
    pub worktree_exists: bool,
    pub default_branch: String,
    pub branches: Vec<String>,
    pub remote_url: Option<String>,
    pub pr_create_url: Option<String>,
    pub pr_url: Option<String>,
    pub forge_token_configured: bool,
    pub push_enabled: bool,
    pub can_push: bool,
    pub can_create_pr: bool,
    pub push_disabled_reason: Option<String>,
    pub create_pr_disabled_reason: Option<String>,
    pub git_state: String,
    pub git_state_reason: Option<String>,
    /// `saved`, `gh`, or `none`. Never includes a token.
    pub github_access: String,
    pub gh_installed: bool,
    pub github_host: String,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeBranchResult {
    pub base_branch: String,
    pub ticket_branch: String,
    pub head_sha: String,
    pub message: String,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RebaseBranchResult {
    pub base_branch: String,
    pub onto_ref: String,
    pub ticket_branch: String,
    pub head_sha: String,
    pub message: String,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PushBranchResult {
    pub ticket_branch: String,
    pub remote: String,
    pub message: String,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatePrResult {
    pub pr_url: String,
    pub number: i64,
    pub title: String,
}

pub struct TicketGitContext {
    pub git_dir: PathBuf,
    pub worktree_dir: PathBuf,
    pub ticket_branch: String,
    pub default_branch: String,
    pub remote_url: Option<String>,
    pub forge_token_secret_id: Option<Id>,
    pub pr_url: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitConflictKind {
    Merge,
    Rebase,
}

impl GitConflictKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Merge => "merge",
            Self::Rebase => "rebase",
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum TicketGitError {
    #[error("ticket not found")]
    TicketNotFound,
    #[error("ticket has no linked repository")]
    NoRepo,
    #[error("repository not found")]
    RepoNotFound,
    #[error("repository is not ready")]
    RepoNotReady,
    #[error("ticket branch not found: {0}")]
    TicketBranchMissing(String),
    #[error("worktree already removed")]
    WorktreeAlreadyRemoved,
    #[error("an agent run is still active on this ticket")]
    ActiveRun,
    #[error("ticket worktree does not exist")]
    WorktreeMissing,
    #[error("git conflict")]
    Conflict {
        kind: GitConflictKind,
        base_branch: String,
        paths: Vec<String>,
        detail: String,
    },
    #[error("invalid branch name")]
    InvalidBranchName,
    #[error("git push is disabled (set git.push_enabled = true)")]
    PushDisabled,
    #[error("repository has no remote_url")]
    NoRemoteUrl,
    #[error("repository has no forge token — set one in Settings → Repositories")]
    NoForgeToken,
    #[error("github sign-in required")]
    GithubAuthRequired,
    #[error("remote is not a GitHub repository")]
    NotGitHub,
    #[error("main repository has uncommitted changes — commit or stash before merging")]
    MainCheckoutDirty,
    #[error("git error: {0}")]
    Git(String),
    #[error("github api error: {0}")]
    GitHubApi(String),
    #[error("Not merged. This isn't the commit you reviewed.")]
    ReviewShaMismatch,
    #[error("Not merged. Accept again so Coppice knows which commit you reviewed.")]
    ReviewAcceptanceMissing,
    #[error(transparent)]
    Ticket(#[from] TicketError),
    #[error(transparent)]
    Worktree(#[from] WorktreeError),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
    #[error(transparent)]
    Secret(#[from] crate::services::secret_service::SecretError),
    #[error("could not record merge comment: {0}")]
    MergeComment(crate::services::comment_service::CommentError),
}

impl From<HumanReviewError> for TicketGitError {
    fn from(err: HumanReviewError) -> Self {
        match err {
            HumanReviewError::Database(err) => TicketGitError::Database(err),
        }
    }
}

impl From<GitOpsError> for TicketGitError {
    fn from(err: GitOpsError) -> Self {
        match err {
            GitOpsError::Git(msg) => TicketGitError::Git(msg),
            GitOpsError::Io(err) => TicketGitError::Io(err),
        }
    }
}

pub struct TicketGitService<'a> {
    pool: &'a PgPool,
    worktrees_root: PathBuf,
    push_enabled: bool,
    secret_store: Option<&'a SecretStore>,
    git_author: Option<GitAuthor>,
}

impl<'a> TicketGitService<'a> {
    pub fn new(pool: &'a PgPool, worktrees_root: PathBuf) -> Self {
        Self {
            pool,
            worktrees_root,
            push_enabled: false,
            secret_store: None,
            git_author: None,
        }
    }

    /// Forge-capable service built from server config: push gate, secret
    /// store and git author.
    pub fn from_state(state: &'a crate::AppState, pool: &'a PgPool) -> Self {
        Self::with_forge(
            pool,
            state.config.agent.worktrees_path.clone().into(),
            state.config.git.push_enabled,
            &state.secret_store,
            GitAuthor {
                name: state.config.git.author_name.clone(),
                email: state.config.git.author_email.clone(),
            },
        )
    }

    pub fn with_forge(
        pool: &'a PgPool,
        worktrees_root: PathBuf,
        push_enabled: bool,
        secret_store: &'a SecretStore,
        git_author: GitAuthor,
    ) -> Self {
        Self {
            pool,
            worktrees_root,
            push_enabled,
            secret_store: Some(secret_store),
            git_author: Some(git_author),
        }
    }

    pub async fn resolve_context(&self, ticket_id: Id) -> Result<TicketGitContext, TicketGitError> {
        let ticket = TicketService::new(self.pool).get(ticket_id).await?;
        let repo_id = ticket.ticket.repo_id.ok_or(TicketGitError::NoRepo)?;

        let row = sqlx::query(
            r#"
            SELECT local_path, name, default_branch, verification_status, remote_url,
                   forge_token_secret_id
            FROM repos
            WHERE id = $1
            "#,
        )
        .bind(repo_id)
        .fetch_optional(self.pool)
        .await?
        .ok_or(TicketGitError::RepoNotFound)?;

        let verification_status: String = row.get("verification_status");
        if verification_status != "ready" {
            return Err(TicketGitError::RepoNotReady);
        }

        let local_path: String = row.get("local_path");
        let repo_name: String = row.get("name");
        let default_branch: String = row.get("default_branch");
        let remote_url: Option<String> = row.get("remote_url");
        let forge_token_secret_id: Option<Id> = row.get("forge_token_secret_id");

        let pr_url: Option<String> = sqlx::query_scalar("SELECT pr_url FROM tickets WHERE id = $1")
            .bind(ticket_id)
            .fetch_one(self.pool)
            .await?;

        let paths = compute_paths(&self.worktrees_root, &repo_name, ticket_id);
        let ticket_branch = resolve_stored_branch(ticket_id, ticket.ticket.branch_name.as_deref());

        Ok(TicketGitContext {
            git_dir: PathBuf::from(local_path),
            worktree_dir: paths.worktree_dir,
            ticket_branch,
            default_branch,
            remote_url,
            forge_token_secret_id,
            pr_url,
        })
    }

    pub async fn git_info(&self, ticket_id: Id) -> Result<TicketGitInfo, TicketGitError> {
        let ctx = self.resolve_context(ticket_id).await?;
        let branches = list_local_branches(&ctx.git_dir).await?;
        let pr_create_url = build_pr_create_url(
            ctx.remote_url.as_deref(),
            &ctx.default_branch,
            &ctx.ticket_branch,
        );
        let forge_token_configured = ctx.forge_token_secret_id.is_some();
        let github_host = github_host_from_remote(ctx.remote_url.as_deref());
        let access = github_auth::access_status_async(forge_token_configured, &github_host).await;
        let (can_push, push_disabled_reason) =
            push_gate(self.push_enabled, ctx.remote_url.as_deref());
        let (can_create_pr, create_pr_disabled_reason) =
            create_pr_gate(self.push_enabled, ctx.remote_url.as_deref());

        let review = HumanReviewService::new(self.pool).get(ticket_id).await?;
        let status = TicketService::new(self.pool)
            .get(ticket_id)
            .await?
            .ticket
            .status;
        let git_state = state_from_review(review.as_ref(), status)
            .as_str()
            .to_string();
        let git_state_reason = review.and_then(|r| r.git_outcome_reason);

        Ok(TicketGitInfo {
            ticket_branch: ctx.ticket_branch.clone(),
            worktree_path: ctx.worktree_dir.to_string_lossy().into_owned(),
            worktree_exists: worktree_exists(&ctx.worktree_dir),
            default_branch: ctx.default_branch,
            branches,
            remote_url: ctx.remote_url,
            pr_create_url,
            pr_url: ctx.pr_url,
            forge_token_configured,
            push_enabled: self.push_enabled,
            can_push,
            can_create_pr,
            push_disabled_reason,
            create_pr_disabled_reason,
            git_state,
            git_state_reason,
            github_access: match access.access {
                GithubAccessKind::Saved => "saved".into(),
                GithubAccessKind::Gh => "gh".into(),
                GithubAccessKind::None => "none".into(),
            },
            gh_installed: access.gh_installed,
            github_host: access.host,
        })
    }

    async fn ensure_ticket_mutable(&self, ticket_id: Id) -> Result<(), TicketGitError> {
        let ticket = TicketService::new(self.pool).get(ticket_id).await?;
        TicketService::ensure_not_archived(&ticket.ticket)?;
        Ok(())
    }

    pub async fn push_branch(&self, ticket_id: Id) -> Result<PushBranchResult, TicketGitError> {
        self.ensure_ticket_mutable(ticket_id).await?;
        if !self.push_enabled {
            return Err(TicketGitError::PushDisabled);
        }
        let ctx = self.resolve_context(ticket_id).await?;
        let remote_url = ctx
            .remote_url
            .as_deref()
            .ok_or(TicketGitError::NoRemoteUrl)?;
        let https = https_remote_url(remote_url).ok_or(TicketGitError::NoRemoteUrl)?;
        let (token, source, _secret_mask) = self.decrypt_forge_token(&ctx).await;

        if !git_ref_exists(&ctx.git_dir, &ctx.ticket_branch).await? {
            return Err(TicketGitError::TicketBranchMissing(ctx.ticket_branch));
        }

        if worktree_exists(&ctx.worktree_dir) {
            sync_worktree_to_branch_tip(&ctx.git_dir, &ctx.worktree_dir, &ctx.ticket_branch)
                .await?;
            let _ = finalize_worktree_git(
                &ctx.worktree_dir,
                &ctx.ticket_branch,
                "[coppice] pre-push checkpoint",
                self.git_author.as_ref(),
            )
            .await;
        }

        if let Err(err) = self.note_branch_head(ticket_id).await {
            tracing::warn!(error = %err, "human review check after push prep failed");
        }

        let cwd = if worktree_exists(&ctx.worktree_dir) {
            ctx.worktree_dir.as_path()
        } else {
            ctx.git_dir.as_path()
        };

        let refspec = push_refspec(&ctx.ticket_branch);
        let mut token = token;
        let mut source = source;
        let mut attempt = 0;
        loop {
            let push_remote = network_remote(remote_url, token.as_deref())?;
            let args = push_argv(&push_remote, &refspec);
            match run_git(cwd, &args).await {
                Ok(()) => break,
                Err(GitOpsError::Git(msg)) => {
                    let sanitized = match token.as_deref() {
                        Some(t) => sanitize_token(&msg, t),
                        None => msg,
                    };
                    if attempt == 0
                        && source == Some(TokenSource::Gh)
                        && looks_like_auth_failure(None, &sanitized)
                    {
                        attempt += 1;
                        let host = github_host_from_remote(Some(remote_url));
                        if let Some(refreshed) = github_auth::refresh_gh_token_async(&host).await {
                            token = Some(refreshed.value);
                            source = Some(TokenSource::Gh);
                            continue;
                        }
                    }
                    return Err(TicketGitError::Git(sanitized));
                }
                Err(other) => return Err(other.into()),
            }
        }

        Ok(PushBranchResult {
            ticket_branch: ctx.ticket_branch,
            remote: https,
            message: "Branch pushed".into(),
        })
    }

    pub async fn create_pr(
        &self,
        ticket_id: Id,
        title: Option<&str>,
        body: Option<&str>,
    ) -> Result<CreatePrResult, TicketGitError> {
        let ctx = self.resolve_context(ticket_id).await?;
        let remote_url = ctx
            .remote_url
            .as_deref()
            .ok_or(TicketGitError::NoRemoteUrl)?;
        // Same host gate as the merge sweep: only github.com talks to api.github.com.
        // is_github_host also matches github.example.com — do not send those tokens.
        let (owner, repo) = github_com_owner_repo(remote_url).ok_or(TicketGitError::NotGitHub)?;

        let (token, source, _guard) = self.decrypt_forge_token(&ctx).await;
        let Some(mut token) = token else {
            return Err(TicketGitError::GithubAuthRequired);
        };
        let mut source = source;

        // GitHub rejects create-PR with field=head code=invalid when the branch
        // only exists locally. Push first so Create PR is self-contained.
        let pushed = self.push_branch(ticket_id).await?;

        let ticket = TicketService::new(self.pool).get(ticket_id).await?;
        let pr_title = title
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(ticket.ticket.title.as_str())
            .to_string();
        let pr_body = resolve_pr_body(body, &ticket.ticket.description);
        let head = pushed.ticket_branch;

        let client = reqwest::Client::new();
        let url = format!("https://api.github.com/repos/{owner}/{repo}/pulls");
        let host = github_host_from_remote(Some(remote_url));
        let mut retried = false;
        let (status, text) = loop {
            let response = client
                .post(&url)
                .header("Authorization", format!("Bearer {}", token.trim()))
                .header("Accept", "application/vnd.github+json")
                .header("User-Agent", "coppice")
                .header("X-GitHub-Api-Version", "2022-11-28")
                .json(&serde_json::json!({
                    "title": pr_title,
                    "head": head,
                    "base": ctx.default_branch,
                    "body": pr_body,
                }))
                .send()
                .await
                .map_err(|e| TicketGitError::GitHubApi(e.to_string()))?;

            let status = response.status();
            let text = response
                .text()
                .await
                .map_err(|e| TicketGitError::GitHubApi(e.to_string()))?;
            if !retried
                && source == Some(TokenSource::Gh)
                && looks_like_auth_failure(Some(status.as_u16()), &text)
            {
                retried = true;
                if let Some(refreshed) = github_auth::refresh_gh_token_async(&host).await {
                    token = refreshed.value;
                    source = Some(TokenSource::Gh);
                    continue;
                }
            }
            break (status, text);
        };
        if !status.is_success() {
            return Err(TicketGitError::GitHubApi(explain_github_create_pr_error(
                status, &text, &head,
            )));
        }

        let parsed: serde_json::Value =
            serde_json::from_str(&text).map_err(|e| TicketGitError::GitHubApi(e.to_string()))?;
        let pr_url = parsed["html_url"]
            .as_str()
            .ok_or_else(|| TicketGitError::GitHubApi("missing html_url".into()))?
            .to_string();
        let number = parsed["number"].as_i64().unwrap_or(0);

        sqlx::query("UPDATE tickets SET pr_url = $2, updated_at = now() WHERE id = $1")
            .bind(ticket_id)
            .bind(&pr_url)
            .execute(self.pool)
            .await?;

        Ok(CreatePrResult {
            pr_url,
            number,
            title: pr_title,
        })
    }

    /// Head of the ticket branch. `Ok(None)` when the ticket has no repository.
    pub async fn reviewed_head_sha(&self, ticket_id: Id) -> Result<Option<String>, TicketGitError> {
        let ctx = match self.resolve_context(ticket_id).await {
            Ok(ctx) => ctx,
            Err(TicketGitError::NoRepo) => return Ok(None),
            Err(err) => return Err(err),
        };
        Ok(Some(Self::branch_tip(&ctx).await?))
    }

    /// If the live branch tip is not the accepted commit, mark that acceptance
    /// stale and move the ticket back to In Review.
    pub async fn note_branch_head(&self, ticket_id: Id) -> Result<bool, TicketGitError> {
        let ctx = match self.resolve_context(ticket_id).await {
            Ok(ctx) => ctx,
            Err(TicketGitError::NoRepo) => return Ok(false),
            Err(err) => return Err(err),
        };
        let head = match Self::branch_tip(&ctx).await {
            Ok(head) => head,
            Err(TicketGitError::TicketBranchMissing(_)) => return Ok(false),
            Err(err) => return Err(err),
        };
        Ok(HumanReviewService::new(self.pool)
            .observe_head(ticket_id, &head)
            .await?)
    }

    async fn branch_tip(ctx: &TicketGitContext) -> Result<String, TicketGitError> {
        if let Some(sha) = git_rev_parse(&ctx.git_dir, &ctx.ticket_branch).await? {
            let sha = normalize_sha(&sha);
            if !sha.is_empty() {
                return Ok(sha);
            }
        }
        if worktree_exists(&ctx.worktree_dir) {
            let sha = normalize_sha(&git_head_sha(&ctx.worktree_dir).await?);
            if !sha.is_empty() {
                return Ok(sha);
            }
        }
        Err(TicketGitError::TicketBranchMissing(
            ctx.ticket_branch.clone(),
        ))
    }

    async fn ensure_merge_matches_review(
        &self,
        ticket_id: Id,
        head_sha: &str,
    ) -> Result<(), TicketGitError> {
        let review = HumanReviewService::new(self.pool).get(ticket_id).await?;
        let Some(review) = review else {
            // Legacy ticket: accepted or otherwise Done before an acceptance
            // row existed. Send it back for one fresh Accept. Do not invent a row.
            HumanReviewService::new(self.pool)
                .return_for_acceptance(ticket_id)
                .await?;
            return Err(TicketGitError::ReviewAcceptanceMissing);
        };
        if !review.stale && reviewed_sha_matches(&review.head_sha, head_sha) {
            return Ok(());
        }
        if !review.stale {
            HumanReviewService::new(self.pool)
                .observe_head(ticket_id, head_sha)
                .await?;
        }
        Err(TicketGitError::ReviewShaMismatch)
    }

    pub async fn merge_ticket_branch(
        &self,
        ticket_id: Id,
        base_branch: &str,
    ) -> Result<MergeBranchResult, TicketGitError> {
        self.ensure_ticket_mutable(ticket_id).await?;
        validate_branch_name(base_branch)?;
        let ctx = self.resolve_context(ticket_id).await?;

        if worktree_exists(&ctx.worktree_dir) {
            sync_worktree_to_branch_tip(&ctx.git_dir, &ctx.worktree_dir, &ctx.ticket_branch)
                .await?;
            let _ = finalize_worktree_git(
                &ctx.worktree_dir,
                &ctx.ticket_branch,
                "[coppice] pre-merge checkpoint",
                self.git_author.as_ref(),
            )
            .await;
        }

        if !git_ref_exists(&ctx.git_dir, &ctx.ticket_branch).await? {
            return Err(TicketGitError::TicketBranchMissing(ctx.ticket_branch));
        }

        // Re-read the branch tip after any pre-merge checkpoint. Merge only
        // the commit that was accepted in Human Review.
        let head = Self::branch_tip(&ctx).await?;
        self.ensure_merge_matches_review(ticket_id, &head).await?;

        if !git_status_clean(&ctx.git_dir).await? {
            return Err(TicketGitError::MainCheckoutDirty);
        }

        let previous_branch = checked_out_branch(&ctx.git_dir).await;
        run_git(&ctx.git_dir, &["checkout", base_branch]).await?;

        let merge_msg = format!(
            "Merge {} into {} (Coppice ticket {})",
            ctx.ticket_branch, base_branch, ticket_id
        );
        let merge_args =
            merge_commit_args(self.git_author.as_ref(), &ctx.ticket_branch, &merge_msg);
        let merge_arg_refs: Vec<&str> = merge_args.iter().map(String::as_str).collect();
        let output = run_git_capture(&ctx.git_dir, &merge_arg_refs).await;

        let message = match output {
            Ok(stdout) => {
                if stdout.contains("Already up to date") {
                    "Already up to date".to_string()
                } else {
                    format!("Merged `{}` into `{}`", ctx.ticket_branch, base_branch)
                }
            }
            Err(detail) => {
                return Err(abort_merge_conflict(
                    &ctx.git_dir,
                    previous_branch.as_deref(),
                    base_branch,
                    detail,
                )
                .await);
            }
        };

        // The ticket-branch commit that was merged. Written here, with the
        // successful merge, and not derived from the activity comment.
        HumanReviewService::new(self.pool)
            .record_merge(ticket_id, &head, base_branch)
            .await?;

        let head_sha = git_head_sha(&ctx.git_dir).await?;
        // Leave the main checkout on the branch the person had checked out.
        restore_checked_out_branch(&ctx.git_dir, previous_branch.as_deref(), base_branch).await;

        Ok(MergeBranchResult {
            base_branch: base_branch.to_string(),
            ticket_branch: ctx.ticket_branch,
            head_sha,
            message,
        })
    }

    /// Rebase the ticket branch onto `base_branch` (or the repo default) **in the
    /// ticket worktree**. Does not auto-commit; dirty trees fail hard. Fetch is
    /// best-effort and never blocks a local rebase.
    pub async fn rebase_ticket_branch(
        &self,
        ticket_id: Id,
        base_branch: Option<&str>,
    ) -> Result<RebaseBranchResult, TicketGitError> {
        self.ensure_ticket_mutable(ticket_id).await?;
        let ctx = self.resolve_context(ticket_id).await?;
        let base = base_branch
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(ctx.default_branch.as_str());
        validate_branch_name(base)?;

        if !git_ref_exists(&ctx.git_dir, &ctx.ticket_branch).await? {
            return Err(TicketGitError::TicketBranchMissing(ctx.ticket_branch));
        }

        if !worktree_exists(&ctx.worktree_dir) {
            return Err(TicketGitError::WorktreeMissing);
        }

        if !git_status_clean(&ctx.worktree_dir).await? {
            return Err(TicketGitError::Git(
                "worktree has uncommitted changes — commit or stash before rebasing".into(),
            ));
        }

        run_git(&ctx.worktree_dir, &["checkout", &ctx.ticket_branch]).await?;

        let fetch_succeeded = self.soft_fetch_for_rebase(&ctx, base).await;
        let onto_ref = resolve_rebase_onto(&ctx.worktree_dir, base, fetch_succeeded).await?;

        let rebase_output = run_git_capture(&ctx.worktree_dir, &["rebase", &onto_ref]).await;

        match rebase_output {
            Ok(_) => {
                let head_sha = git_head_sha(&ctx.worktree_dir).await?;
                if let Err(err) = self.note_branch_head(ticket_id).await {
                    tracing::warn!(error = %err, "human review check after rebase failed");
                }
                let message = format!("Rebased `{}` onto `{}`", ctx.ticket_branch, onto_ref);
                Ok(RebaseBranchResult {
                    base_branch: base.to_string(),
                    onto_ref,
                    ticket_branch: ctx.ticket_branch,
                    head_sha,
                    message,
                })
            }
            Err(detail) => {
                return Err(abort_rebase_conflict(&ctx.worktree_dir, base, detail).await);
            }
        }
    }

    /// Best-effort fetch so rebase can prefer `origin/<base>`. Failures never
    /// fail the rebase itself.
    async fn soft_fetch_for_rebase(&self, ctx: &TicketGitContext, base: &str) -> bool {
        if let Some(remote_url) = ctx.remote_url.as_deref() {
            let (token, _source, _secret_mask) = self.decrypt_forge_token(ctx).await;
            if let Ok(fetch_remote) = network_remote(remote_url, token.as_deref()) {
                let refspec = fetch_default_refspec(base);
                match run_git(&ctx.worktree_dir, &["fetch", &fetch_remote, &refspec]).await {
                    Ok(()) => return true,
                    Err(GitOpsError::Git(msg)) => {
                        let sanitized = match token.as_deref() {
                            Some(t) => sanitize_token(&msg, t),
                            None => msg,
                        };
                        tracing::warn!("fetch for rebase failed: {sanitized}");
                    }
                    Err(err) => {
                        tracing::warn!("fetch for rebase failed: {err}");
                    }
                }
            }
        }

        if !has_git_remote(&ctx.worktree_dir).await {
            return false;
        }

        match run_git(&ctx.worktree_dir, &["fetch"]).await {
            Ok(()) => true,
            Err(err) => {
                tracing::warn!("plain fetch for rebase failed: {err}");
                false
            }
        }
    }

    async fn decrypt_forge_token(
        &self,
        ctx: &TicketGitContext,
    ) -> (
        Option<String>,
        Option<TokenSource>,
        crate::logs::SecretGuard,
    ) {
        let saved = match (self.secret_store, ctx.forge_token_secret_id) {
            (Some(store), Some(secret_id)) => {
                match SecretService::new(self.pool, store)
                    .decrypt_named(secret_id)
                    .await
                {
                    Ok((_name, value)) => Some(value),
                    Err(_) => None,
                }
            }
            _ => None,
        };
        let host = github_host_from_remote(ctx.remote_url.as_deref());
        match github_auth::resolve_token_async(saved, &host).await {
            Some(resolved) => (Some(resolved.value), Some(resolved.source), resolved.guard),
            None => (None, None, crate::logs::SecretGuard::empty()),
        }
    }

    pub async fn remove_worktree(&self, ticket_id: Id) -> Result<(), TicketGitError> {
        self.ensure_ticket_mutable(ticket_id).await?;
        let ctx = self.resolve_context(ticket_id).await?;
        if !worktree_exists(&ctx.worktree_dir) {
            return Err(TicketGitError::WorktreeAlreadyRemoved);
        }
        if ticket_has_active_run(self.pool, ticket_id).await? {
            return Err(TicketGitError::ActiveRun);
        }

        let path = path_to_string(&ctx.worktree_dir)?;
        run_git(&ctx.git_dir, &["worktree", "remove", "--force", &path]).await?;
        let _ = run_git(&ctx.git_dir, &["worktree", "prune"]).await;

        if ctx.worktree_dir.exists() {
            tokio::fs::remove_dir_all(&ctx.worktree_dir).await?;
        }

        Ok(())
    }
}

/// What [`TicketGitService::cleanup_finished_worktree`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorktreeCleanup {
    /// Worktree and local ticket branch removed (either may already have been gone).
    Removed,
    /// Nothing on disk to clean up, or the ticket has no ready repository.
    NothingToDo,
    /// An agent run is queued or running on the ticket.
    SkippedActiveRun,
    /// The worktree has uncommitted changes, so it was kept.
    SkippedUncommitted { worktree_path: String },
}

impl TicketGitService<'_> {
    /// Remove a finished (archived or merged) ticket's worktree and prune its
    /// local ticket branch (`tickets.branch_name`, or legacy `agent/TICKET-*`).
    /// Safe to call again. Keeps a worktree with uncommitted changes and never
    /// touches one with an active run.
    pub async fn cleanup_finished_worktree(
        &self,
        ticket_id: Id,
    ) -> Result<WorktreeCleanup, TicketGitError> {
        let ctx = match self.resolve_context(ticket_id).await {
            Ok(ctx) => ctx,
            Err(
                TicketGitError::NoRepo
                | TicketGitError::RepoNotFound
                | TicketGitError::RepoNotReady,
            ) => return Ok(WorktreeCleanup::NothingToDo),
            Err(err) => return Err(err),
        };
        if ticket_has_active_run(self.pool, ticket_id).await? {
            return Ok(WorktreeCleanup::SkippedActiveRun);
        }
        let has_worktree = worktree_exists(&ctx.worktree_dir);
        if has_worktree {
            if !git_status_clean(&ctx.worktree_dir).await? {
                return Ok(WorktreeCleanup::SkippedUncommitted {
                    worktree_path: ctx.worktree_dir.display().to_string(),
                });
            }
            let path = path_to_string(&ctx.worktree_dir)?;
            run_git(&ctx.git_dir, &["worktree", "remove", "--force", &path]).await?;
        }
        let _ = run_git(&ctx.git_dir, &["worktree", "prune"]).await;
        if ctx.worktree_dir.exists() {
            tokio::fs::remove_dir_all(&ctx.worktree_dir).await?;
        }
        let has_branch =
            git_ref_exists(&ctx.git_dir, &format!("refs/heads/{}", ctx.ticket_branch)).await?;
        if has_branch {
            run_git(&ctx.git_dir, &["branch", "-D", &ctx.ticket_branch]).await?;
        }
        Ok(if has_worktree || has_branch {
            WorktreeCleanup::Removed
        } else {
            WorktreeCleanup::NothingToDo
        })
    }
}

async fn ticket_has_active_run(pool: &PgPool, ticket_id: Id) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM agent_runs WHERE ticket_id = $1 AND status IN ('queued', 'running'))",
    )
    .bind(ticket_id)
    .fetch_one(pool)
    .await
}

fn create_pr_gate(push_enabled: bool, remote_url: Option<&str>) -> (bool, Option<String>) {
    let (ok, reason) = push_gate(push_enabled, remote_url);
    if !ok {
        return (false, reason);
    }
    if remote_url.and_then(github_com_owner_repo).is_none() {
        return (
            false,
            Some("Create PR via API requires a GitHub remote_url".into()),
        );
    }
    (true, None)
}

fn truncate_err(text: &str) -> String {
    const MAX: usize = 400;
    let trimmed = text.trim();
    if trimmed.len() <= MAX {
        trimmed.to_string()
    } else {
        format!("{}…", &trimmed[..MAX])
    }
}

/// Prefer an explicit Create PR body; otherwise use the ticket description.
fn resolve_pr_body(override_body: Option<&str>, ticket_description: &str) -> String {
    override_body
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| ticket_description.trim().to_string())
}

/// Map GitHub create-PR failures into actionable messages.
fn explain_github_create_pr_error(
    status: reqwest::StatusCode,
    body: &str,
    head_branch: &str,
) -> String {
    let truncated = truncate_err(body);
    let head_invalid = status.as_u16() == 422
        && body.contains("\"field\":\"head\"")
        && body.contains("\"code\":\"invalid\"");
    if head_invalid {
        return format!(
            "branch `{head_branch}` was not found on GitHub (push may have failed or not been visible yet). Push the ticket branch, then retry Create PR. GitHub: {truncated}"
        );
    }
    format!("{status}: {truncated}")
}

pub fn worktree_exists(worktree_dir: &Path) -> bool {
    worktree_dir.join(".git").exists()
}

pub(crate) fn validate_branch_name(branch: &str) -> Result<(), TicketGitError> {
    if crate::services::worktree_service::is_valid_branch_name(branch) {
        Ok(())
    } else {
        Err(TicketGitError::InvalidBranchName)
    }
}

fn path_to_string(path: &Path) -> Result<String, TicketGitError> {
    path.to_str().map(str::to_string).ok_or_else(|| {
        TicketGitError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("path is not valid UTF-8: {}", path.display()),
        ))
    })
}

async fn resolve_rebase_onto(
    worktree: &Path,
    base: &str,
    prefer_origin: bool,
) -> Result<String, TicketGitError> {
    let origin_ref = format!("origin/{base}");
    if prefer_origin && git_ref_exists(worktree, &origin_ref).await? {
        return Ok(origin_ref);
    }
    if git_ref_exists(worktree, base).await? {
        return Ok(base.to_string());
    }
    if git_ref_exists(worktree, &origin_ref).await? {
        return Ok(origin_ref);
    }
    Err(TicketGitError::Git(format!(
        "base branch `{base}` was not found locally (and origin/{base} is unavailable)"
    )))
}

async fn has_git_remote(git_dir: &Path) -> bool {
    let output = match crate::services::git_cmd::output(Some(git_dir), &["remote"]).await {
        Ok(output) => output,
        Err(err) => {
            tracing::warn!(error = %err, "could not list git remotes");
            return false;
        }
    };
    if !output.status.success() {
        tracing::warn!(
            stderr = %String::from_utf8_lossy(&output.stderr).trim(),
            "could not list git remotes"
        );
        return false;
    }
    !String::from_utf8_lossy(&output.stdout).trim().is_empty()
}

/// Merge with a merge commit. Never rebases and never force-pushes.
fn merge_commit_args(
    author: Option<&GitAuthor>,
    ticket_branch: &str,
    message: &str,
) -> Vec<String> {
    let mut args = Vec::new();
    if let Some(author) = author {
        args.push("-c".to_string());
        args.push(format!("user.name={}", author.name));
        args.push("-c".to_string());
        args.push(format!("user.email={}", author.email));
    }
    args.push("merge".to_string());
    args.push("--no-ff".to_string());
    args.push(ticket_branch.to_string());
    args.push("-m".to_string());
    args.push(message.to_string());
    args
}

async fn abort_merge_conflict(
    git_dir: &Path,
    previous_branch: Option<&str>,
    base_branch: &str,
    detail: String,
) -> TicketGitError {
    let mut paths = unmerged_paths(git_dir).await;
    if paths.is_empty() {
        paths = parse_conflict_paths_from_output(&detail);
    }
    let merging = git_dir.join(".git").join("MERGE_HEAD").exists();
    let conflicted =
        merging || !paths.is_empty() || detail.to_ascii_lowercase().contains("conflict");
    if merging {
        if let Err(err) = run_git(git_dir, &["merge", "--abort"]).await {
            return TicketGitError::Git(format!("merge abort failed: {err}; {detail}"));
        }
    }
    restore_checked_out_branch(git_dir, previous_branch, base_branch).await;
    let clean = git_status_clean(git_dir).await.unwrap_or(false);
    if conflicted && clean {
        return TicketGitError::Conflict {
            kind: GitConflictKind::Merge,
            base_branch: base_branch.to_string(),
            paths,
            detail,
        };
    }
    if conflicted {
        return TicketGitError::Git(format!(
            "{detail} (repository may still be dirty after merge --abort)"
        ));
    }
    TicketGitError::Git(detail)
}

async fn abort_rebase_conflict(
    worktree: &Path,
    base_branch: &str,
    detail: String,
) -> TicketGitError {
    let mut paths = unmerged_paths(worktree).await;
    if paths.is_empty() {
        paths = parse_conflict_paths_from_output(&detail);
    }
    let _ = run_git(worktree, &["rebase", "--abort"]).await;
    let clean = git_status_clean(worktree).await.unwrap_or(false);
    let conflicted = !paths.is_empty() || detail.to_ascii_lowercase().contains("conflict");
    if conflicted && clean {
        return TicketGitError::Conflict {
            kind: GitConflictKind::Rebase,
            base_branch: base_branch.to_string(),
            paths,
            detail,
        };
    }
    if conflicted {
        return TicketGitError::Git(format!(
            "{detail} (worktree may still be dirty after rebase --abort)"
        ));
    }
    TicketGitError::Git(detail)
}

async fn checked_out_branch(dir: &Path) -> Option<String> {
    let output = run_git_capture(dir, &["rev-parse", "--abbrev-ref", "HEAD"])
        .await
        .ok()?;
    let name = output.lines().next()?.trim();
    if name.is_empty() || name == "HEAD" {
        None
    } else {
        Some(name.to_string())
    }
}

async fn restore_checked_out_branch(dir: &Path, previous: Option<&str>, current: &str) {
    let Some(previous) = previous else {
        return;
    };
    if previous == current {
        return;
    }
    if let Err(err) = run_git(dir, &["checkout", previous]).await {
        tracing::warn!(error = %err, "failed to restore the previous branch after merge");
    }
}

async fn unmerged_paths(git_dir: &Path) -> Vec<String> {
    let output = match crate::services::git_cmd::output(
        Some(git_dir),
        &["diff", "--name-only", "--diff-filter=U"],
    )
    .await
    {
        Ok(output) => output,
        Err(err) => {
            tracing::warn!(error = %err, "could not list unmerged paths");
            return Vec::new();
        }
    };
    if !output.status.success() {
        tracing::warn!(
            stderr = %String::from_utf8_lossy(&output.stderr).trim(),
            "could not list unmerged paths"
        );
        return Vec::new();
    }
    let mut paths: Vec<String> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect();
    paths.sort_unstable();
    paths.dedup();
    paths
}

fn parse_conflict_paths_from_output(output: &str) -> Vec<String> {
    let mut paths = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        // e.g. "CONFLICT (content): Merge conflict in path/to/file"
        if let Some(idx) = trimmed.find("Merge conflict in ") {
            let path = trimmed[idx + "Merge conflict in ".len()..].trim();
            if !path.is_empty() {
                paths.push(path.to_string());
            }
            continue;
        }
        // e.g. "CONFLICT (add/add): Merge conflict in path"
        if let Some(rest) = trimmed.strip_prefix("CONFLICT") {
            if let Some(idx) = rest.find(" in ") {
                let path = rest[idx + " in ".len()..].trim();
                if !path.is_empty() && !path.contains(' ') {
                    paths.push(path.to_string());
                }
            }
        }
    }
    paths.sort_unstable();
    paths.dedup();
    paths
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_commit_args_create_a_merge_commit_without_rewriting_history() {
        let author = GitAuthor {
            name: "Coppice".into(),
            email: "coppice@localhost".into(),
        };
        let args = merge_commit_args(
            Some(&author),
            "agent/TICKET-abc",
            "Merge agent/TICKET-abc into main",
        );
        let merge_at = args.iter().position(|arg| arg == "merge").expect("merge");
        assert!(merge_at > 1, "author config precedes the merge subcommand");
        assert_eq!(args[merge_at - 2], "-c");
        assert_eq!(args[merge_at - 1], "user.email=coppice@localhost");
        assert_eq!(args[merge_at + 1], "--no-ff");
        assert_eq!(args[merge_at + 2], "agent/TICKET-abc");
        assert_eq!(args[merge_at + 3], "-m");
        assert!(!args.iter().any(|arg| arg == "rebase"));
        assert!(!args.iter().any(|arg| arg.contains("force")));
    }

    #[test]
    fn validate_branch_name_accepts_common_names() {
        assert!(validate_branch_name("main").is_ok());
        assert!(validate_branch_name("agent/TICKET-abc").is_ok());
        assert!(validate_branch_name("").is_err());
        assert!(validate_branch_name("bad branch").is_err());
    }

    #[test]
    fn explain_github_create_pr_error_maps_invalid_head() {
        let body = r#"{"message":"Validation Failed","errors":[{"resource":"PullRequest","field":"head","code":"invalid"}]}"#;
        let msg = explain_github_create_pr_error(
            reqwest::StatusCode::UNPROCESSABLE_ENTITY,
            body,
            "agent/TICKET-abc",
        );
        assert!(
            msg.contains("agent/TICKET-abc"),
            "expected branch in message: {msg}"
        );
        assert!(
            msg.contains("not found on GitHub") || msg.contains("push"),
            "expected push/not-found guidance: {msg}"
        );
    }

    #[test]
    fn explain_github_create_pr_error_passthrough_other_failures() {
        let body = r#"{"message":"Validation Failed","errors":[{"resource":"PullRequest","field":"base","code":"invalid"}]}"#;
        let msg = explain_github_create_pr_error(
            reqwest::StatusCode::UNPROCESSABLE_ENTITY,
            body,
            "agent/TICKET-abc",
        );
        assert!(msg.starts_with("422"), "expected status prefix: {msg}");
        assert!(msg.contains("base"), "expected raw body retained: {msg}");
    }

    #[test]
    fn create_pr_gate_allows_github_com_https_and_ssh() {
        assert!(create_pr_gate(true, Some("https://github.com/acme/coppice.git")).0);
        assert!(create_pr_gate(true, Some("git@github.com:acme/coppice.git")).0);
    }

    #[test]
    fn create_pr_gate_refuses_non_github_com_hosts() {
        let (ok, reason) =
            create_pr_gate(true, Some("https://github.example.com/acme/coppice.git"));
        assert!(!ok);
        assert!(
            reason
                .as_deref()
                .is_some_and(|r| r.contains("GitHub remote_url")),
            "expected GitHub remote reason, got {reason:?}"
        );
        assert!(!create_pr_gate(true, Some("https://gitlab.com/acme/coppice.git")).0);
    }

    #[test]
    fn resolve_pr_body_defaults_to_ticket_description() {
        let desc = "## Goal\n\nFix the toast UI.\n\n## Acceptance criteria\n\n- Dismiss works";
        assert_eq!(resolve_pr_body(None, desc), desc);
        assert_eq!(resolve_pr_body(Some(""), desc), desc);
        assert_eq!(resolve_pr_body(Some("   "), desc), desc);
        assert_eq!(
            resolve_pr_body(Some("Custom PR notes"), desc),
            "Custom PR notes"
        );
        assert_eq!(resolve_pr_body(None, "  padded  "), "padded");
    }

    #[test]
    fn worktree_exists_checks_git_file() {
        let tmp = tempfile::tempdir().expect("tempdir");
        assert!(!worktree_exists(tmp.path()));
        std::fs::write(tmp.path().join(".git"), "gitdir: /path").expect("write");
        assert!(worktree_exists(tmp.path()));
    }

    #[test]
    fn parse_conflict_paths_from_rebase_output() {
        let output = "\
Rebasing (1/1)\n\
Auto-merging README.md\n\
CONFLICT (content): Merge conflict in README.md\n\
error: could not apply abc123... feature\n\
hint: Resolve all conflicts manually\n";
        assert_eq!(
            parse_conflict_paths_from_output(output),
            vec!["README.md".to_string()]
        );
    }
}
