use coppice_server::domain::Id;
use crate::common;

use std::path::{Path, PathBuf};
use std::process::Command;

use axum::http::StatusCode;
use axum::Router;
use coppice_server::services::human_review_service::HumanReviewService;
use coppice_server::services::worktree_service::{compute_paths, legacy_ticket_branch};
use coppice_server::AppState;
use serde_json::{json, Value};
use std::sync::Arc;
use tower::ServiceExt;
struct Split {
    state: Arc<AppState>,
    app: Router,
    cookie: String,
    csrf: String,
    board_id: String,
    parent_id: Id,
    children: Vec<Id>,
}

async fn post(
    app: &Router,
    path: &str,
    body: &str,
    cookie: &str,
    csrf: &str,
) -> axum::http::Response<axum::body::Body> {
    app.clone()
        .oneshot(common::json_request("POST", path, body, cookie, csrf))
        .await
        .unwrap()
}

struct PreparedSplit {
    state: Arc<AppState>,
    app: Router,
    cookie: String,
    csrf: String,
    board_id: String,
    parent_id: Id,
    parent: String,
    plan_id: Id,
    pool: sqlx::PgPool,
}

async fn prepare_plan_split(splits: Vec<Value>) -> PreparedSplit {
    let (state, app, cookie, csrf) = common::bootstrap_and_login_with_state().await;
    let board_id = common::create_test_board(&app, &cookie, &csrf).await;
    let agent_id =
        common::create_agent_with_preset_key(&app, "backend_engineer", "Planner", &cookie, &csrf)
            .await;
    let parent = common::create_unplanned_ticket(&app, &board_id, &cookie, &csrf).await;
    let parent_id = Id::parse_str(&parent).unwrap();
    let agent = Id::parse_str(&agent_id).unwrap();
    let pool = state.db.clone().unwrap();
    let status = app
        .clone()
        .oneshot(common::json_request(
            "PATCH",
            &format!("/api/tickets/{parent}/status"),
            r#"{"status":"plan_review"}"#,
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(status.status(), StatusCode::OK, "plan review");

    let plan_id = Id::new();
    sqlx::query(
        r#"
        INSERT INTO ticket_plans (id, ticket_id, revision, body, content_version)
        VALUES ($1, $2, 1, '## Plan', 1)
        "#,
    )
    .bind(plan_id)
    .bind(parent_id)
    .execute(&pool)
    .await
    .unwrap();

    let pending = json!({
        "recommendedByAgentId": agent,
        "recommendedAt": "2026-01-01T00:00:00Z",
        "fromPlan": true,
        "splits": splits,
    });
    sqlx::query("UPDATE tickets SET pending_split_recommendation = $2 WHERE id = $1")
        .bind(parent_id)
        .bind(pending)
        .execute(&pool)
        .await
        .unwrap();

    PreparedSplit {
        state,
        app,
        cookie,
        csrf,
        board_id,
        parent_id,
        parent,
        plan_id,
        pool,
    }
}

async fn approve_prepared(prepared: &PreparedSplit) -> axum::http::Response<axum::body::Body> {
    post(
        &prepared.app,
        &format!("/api/tickets/{}/approve-plan", prepared.parent),
        "{}",
        &prepared.cookie,
        &prepared.csrf,
    )
    .await
}

async fn load_split_children(pool: &sqlx::PgPool, parent_id: Id) -> Vec<Id> {
    sqlx::query_scalar(
        r#"
        SELECT id FROM tickets
        WHERE parent_ticket_id = $1
        ORDER BY array_position(
            (SELECT child_order FROM ticket_plan_splits WHERE parent_ticket_id = $1),
            id
        )
        "#,
    )
    .bind(parent_id)
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn approved_split(titles: &[&str]) -> Split {
    let splits: Vec<Value> = titles
        .iter()
        .map(|title| json!({ "title": title, "description": format!("Do {title}.") }))
        .collect();
    let prepared = prepare_plan_split(splits).await;
    let approved = approve_prepared(&prepared).await;
    assert_eq!(approved.status(), StatusCode::OK, "approve plan");

    let children = load_split_children(&prepared.pool, prepared.parent_id).await;
    assert_eq!(children.len(), titles.len());
    Split {
        state: prepared.state,
        app: prepared.app,
        cookie: prepared.cookie,
        csrf: prepared.csrf,
        board_id: prepared.board_id,
        parent_id: prepared.parent_id,
        children,
    }
}

fn status_of(ticket: &Value, id: Id) -> String {
    ticket["splitProgress"]["children"]
        .as_array()
        .unwrap()
        .iter()
        .find(|child| child["id"] == id.to_string())
        .unwrap()["status"]
        .as_str()
        .unwrap()
        .to_string()
}

async fn child_status(split: &Split, id: Id) -> String {
    let ticket = common::get_ticket(
        &split.app,
        &split.parent_id.to_string(),
        &split.cookie,
        &split.csrf,
    )
    .await;
    status_of(&ticket, id)
}

async fn mark_accepted(split: &Split, child: Id) {
    let pool = split.state.db.clone().unwrap();
    sqlx::query("UPDATE tickets SET status = 'done' WHERE id = $1")
        .bind(child)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO ticket_human_reviews (ticket_id, head_sha) VALUES ($1, 'abc123')")
        .bind(child)
        .execute(&pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn approving_a_split_plan_starts_child_one_and_reports_progress() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let split = approved_split(&["One", "Two"]).await;
    let parent = common::get_ticket(
        &split.app,
        &split.parent_id.to_string(),
        &split.cookie,
        &split.csrf,
    )
    .await;
    assert_eq!(parent["status"], "in_progress");
    let progress = &parent["splitProgress"];
    assert_eq!(progress["autoStart"], true);
    assert_eq!(progress["activeChildId"], split.children[0].to_string());
    assert_eq!(progress["nextActor"], "agent");
    assert_eq!(progress["children"][0]["title"], "One");
    assert_eq!(progress["children"][0]["status"], "ready");
    assert_eq!(progress["children"][0]["position"], 1);
    assert_eq!(progress["children"][1]["title"], "Two");
    assert_eq!(progress["children"][1]["status"], "backlog");

    let listed = split
        .app
        .clone()
        .oneshot(common::json_request(
            "GET",
            &format!("/api/boards/{}/tickets", split.board_id),
            "",
            &split.cookie,
            &split.csrf,
        ))
        .await
        .unwrap();
    assert_eq!(listed.status(), StatusCode::OK);
    let listed: Value = common::json_body(listed).await;
    let cards = listed.as_array().unwrap();
    let parent_card = cards
        .iter()
        .find(|card| card["id"] == split.parent_id.to_string())
        .unwrap();
    assert_eq!(
        parent_card["splitProgress"]["activeChildId"],
        split.children[0].to_string()
    );
    assert_eq!(
        parent_card["splitProgress"]["children"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(parent_card["splitProgress"]["nextActor"], "agent");
    let child_card = cards
        .iter()
        .find(|card| card["id"] == split.children[0].to_string())
        .unwrap();
    assert_eq!(
        child_card["splitProgress"]["parentTicketId"],
        split.parent_id.to_string()
    );
    assert_eq!(child_card["splitProgress"]["position"], 1);
    assert_eq!(
        child_card["splitProgress"]["activeChildId"],
        split.children[0].to_string()
    );

    // A fetch of one child must still see every sibling, or position and
    // count collapse to 1 of 1.
    let second = common::get_ticket(
        &split.app,
        &split.children[1].to_string(),
        &split.cookie,
        &split.csrf,
    )
    .await;
    let second_progress = &second["splitProgress"];
    assert_eq!(second_progress["position"], 2);
    assert_eq!(second_progress["count"], 2);
    assert_eq!(second_progress["children"][0]["position"], 1);
    assert_eq!(
        second_progress["children"][1]["id"],
        split.children[1].to_string()
    );
    assert_eq!(second_progress["children"][1]["position"], 2);
}

#[tokio::test]
async fn pause_and_merged_elsewhere_control_auto_start() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let split = approved_split(&["One", "Two", "Three"]).await;
    let parent = split.parent_id;
    let paused = post(
        &split.app,
        &format!("/api/tickets/{parent}/split/pause"),
        "{}",
        &split.cookie,
        &split.csrf,
    )
    .await;
    assert_eq!(paused.status(), StatusCode::OK);
    let paused: Value = common::json_body(paused).await;
    assert_eq!(paused["splitProgress"]["autoStart"], false);

    mark_accepted(&split, split.children[0]).await;
    let elsewhere = post(
        &split.app,
        &format!("/api/tickets/{parent}/split/merged-elsewhere"),
        "{}",
        &split.cookie,
        &split.csrf,
    )
    .await;
    let elsewhere_status = elsewhere.status();
    let elsewhere: Value = common::json_body(elsewhere).await;
    assert_eq!(
        elsewhere_status,
        StatusCode::OK,
        "merged elsewhere: {elsewhere}"
    );
    assert_eq!(elsewhere["splitProgress"]["nextActor"], "you");
    let pool = split.state.db.clone().unwrap();
    let merged: bool = sqlx::query_scalar(
        "SELECT merged_at IS NOT NULL FROM ticket_human_reviews WHERE ticket_id = $1",
    )
    .bind(split.children[0])
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(merged, "merged elsewhere records the merge");
    assert_eq!(child_status(&split, split.children[1]).await, "backlog");

    let resumed = post(
        &split.app,
        &format!("/api/tickets/{parent}/split/resume"),
        "{}",
        &split.cookie,
        &split.csrf,
    )
    .await;
    assert_eq!(resumed.status(), StatusCode::OK);
    assert_eq!(child_status(&split, split.children[1]).await, "ready");
    // Serial chain: Three still waits on Two.
    assert_eq!(child_status(&split, split.children[2]).await, "backlog");
}

async fn approved_split_specs(splits: Vec<Value>) -> Split {
    let prepared = prepare_plan_split(splits).await;
    let approved = approve_prepared(&prepared).await;
    assert_eq!(approved.status(), StatusCode::OK, "approve plan");
    let children = load_split_children(&prepared.pool, prepared.parent_id).await;
    Split {
        state: prepared.state,
        app: prepared.app,
        cookie: prepared.cookie,
        csrf: prepared.csrf,
        board_id: prepared.board_id,
        parent_id: prepared.parent_id,
        children,
    }
}

async fn dependency_links(pool: &sqlx::PgPool, child: Id) -> Vec<Id> {
    sqlx::query_scalar(
        r#"
        SELECT depends_on_ticket_id
        FROM ticket_dependencies
        WHERE ticket_id = $1
        ORDER BY depends_on_ticket_id
        "#,
    )
    .bind(child)
    .fetch_all(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn default_split_chains_links_empty_depends_on_is_independent() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let chained = approved_split(&["One", "Two", "Three"]).await;
    let pool = chained.state.db.clone().unwrap();
    assert!(dependency_links(&pool, chained.children[0]).await.is_empty());
    assert_eq!(
        dependency_links(&pool, chained.children[1]).await,
        vec![chained.children[0]]
    );
    assert_eq!(
        dependency_links(&pool, chained.children[2]).await,
        vec![chained.children[1]]
    );
    assert_eq!(child_status(&chained, chained.children[0]).await, "ready");
    assert_eq!(child_status(&chained, chained.children[1]).await, "backlog");

    let independent = approved_split_specs(vec![
        json!({ "title": "A", "description": "One.", "dependsOn": [] }),
        json!({ "title": "B", "description": "Two.", "dependsOn": [] }),
        json!({ "title": "C", "description": "Three.", "dependsOn": [] }),
    ])
    .await;
    let pool = independent.state.db.clone().unwrap();
    for child in &independent.children {
        assert!(
            dependency_links(&pool, *child).await.is_empty(),
            "independent child has no links"
        );
    }
    assert_eq!(
        child_status(&independent, independent.children[0]).await,
        "ready"
    );
    assert_eq!(
        child_status(&independent, independent.children[1]).await,
        "ready"
    );
    assert_eq!(
        child_status(&independent, independent.children[2]).await,
        "ready"
    );
}

#[tokio::test]
async fn dependent_child_starts_after_blocker_merges_and_start_next_starts_all_eligible() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    // A and B independent; C waits on A. On approve A+B start; C stays backlog.
    let split = approved_split_specs(vec![
        json!({ "title": "A", "description": "First.", "dependsOn": [] }),
        json!({ "title": "B", "description": "Second.", "dependsOn": [] }),
        json!({ "title": "C", "description": "Third.", "dependsOn": [1] }),
    ])
    .await;
    assert_eq!(child_status(&split, split.children[0]).await, "ready");
    assert_eq!(child_status(&split, split.children[1]).await, "ready");
    assert_eq!(child_status(&split, split.children[2]).await, "backlog");

    let pool = split.state.db.clone().unwrap();
    // Block B (in-flight). That must not freeze A→C unlock or Resume/Start next.
    let blocked = split
        .app
        .clone()
        .oneshot(common::json_request(
            "PATCH",
            &format!("/api/tickets/{}/status", split.children[1]),
            r#"{"status":"ready","substatus":"blocked_by_error"}"#,
            &split.cookie,
            &split.csrf,
        ))
        .await
        .unwrap();
    assert_eq!(blocked.status(), StatusCode::OK, "block B");

    mark_accepted(&split, split.children[0]).await;
    HumanReviewService::new(&pool)
        .record_merge(split.children[0], "abc123", "main")
        .await
        .unwrap();
    assert_eq!(child_status(&split, split.children[2]).await, "ready");

    // Put a fresh independent child back to Backlog and prove Start next
    // starts every eligible waiter even while B stays blocked.
    sqlx::query("UPDATE tickets SET status = 'backlog', substatus = NULL WHERE id = $1")
        .bind(split.children[2])
        .execute(&pool)
        .await
        .unwrap();
    let parent = split.parent_id;
    let paused = post(
        &split.app,
        &format!("/api/tickets/{parent}/split/pause"),
        "{}",
        &split.cookie,
        &split.csrf,
    )
    .await;
    assert_eq!(paused.status(), StatusCode::OK);
    assert_eq!(child_status(&split, split.children[2]).await, "backlog");

    let started = post(
        &split.app,
        &format!("/api/tickets/{parent}/split/start-next"),
        "{}",
        &split.cookie,
        &split.csrf,
    )
    .await;
    assert_eq!(started.status(), StatusCode::OK, "start next");
    assert_eq!(child_status(&split, split.children[2]).await, "ready");
    let blocked_id = split.children[1].to_string();
    let child = common::get_ticket(&split.app, &blocked_id, &split.cookie, &split.csrf).await;
    assert_eq!(child["substatus"], "blocked_by_error");
}

#[tokio::test]
async fn an_archived_child_is_skipped() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let split = approved_split(&["One", "Two", "Three"]).await;
    let archived = post(
        &split.app,
        &format!("/api/tickets/{}/archive", split.children[1]),
        "{}",
        &split.cookie,
        &split.csrf,
    )
    .await;
    assert_eq!(archived.status(), StatusCode::OK);
    mark_accepted(&split, split.children[0]).await;
    HumanReviewService::new(split.state.db.as_ref().unwrap())
        .record_merge(split.children[0], "abc123", "main")
        .await
        .unwrap();
    assert_eq!(child_status(&split, split.children[2]).await, "ready");
}

struct GitSplit {
    split: Split,
    _git_keep: tempfile::TempDir,
    local_path: PathBuf,
    _env: common::AgentTestEnv,
}

async fn approved_split_with_repo(titles: &[&str]) -> GitSplit {
    let (git_dir, local_path) = common::create_temp_git_checkout();
    let (state, app, cookie, csrf, env) =
        common::bootstrap_and_login_with_state_and_workers("", |_| {}).await;
    let repo_id =
        common::register_test_repo(&app, &local_path.display().to_string(), &cookie, &csrf).await;
    let board_id = common::create_test_board(&app, &cookie, &csrf).await;
    let agent_id =
        common::create_agent_with_preset_key(&app, "backend_engineer", "Planner", &cookie, &csrf)
            .await;
    let agent = Id::parse_str(&agent_id).unwrap();
    let pool = state.db.clone().unwrap();
    common::disable_roster_agent(&app, "pm", &cookie, &csrf).await;
    sqlx::query("UPDATE agents SET role = 'PM' WHERE id = $1")
        .bind(agent)
        .execute(&pool)
        .await
        .unwrap();

    let parent = common::create_unplanned_ticket(&app, &board_id, &cookie, &csrf).await;
    common::set_ticket_repo(&app, &parent, &repo_id, &cookie, &csrf).await;
    let parent_id = Id::parse_str(&parent).unwrap();
    let status = app
        .clone()
        .oneshot(common::json_request(
            "PATCH",
            &format!("/api/tickets/{parent}/status"),
            r#"{"status":"plan_review"}"#,
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(status.status(), StatusCode::OK);

    sqlx::query(
        r#"
        INSERT INTO ticket_plans (id, ticket_id, revision, body, content_version)
        VALUES ($1, $2, 1, '## Plan', 1)
        "#,
    )
    .bind(Id::new())
    .bind(parent_id)
    .execute(&pool)
    .await
    .unwrap();
    let splits: Vec<Value> = titles
        .iter()
        .map(|title| json!({ "title": title, "description": format!("Do {title}.") }))
        .collect();
    sqlx::query("UPDATE tickets SET pending_split_recommendation = $2 WHERE id = $1")
        .bind(parent_id)
        .bind(json!({
            "recommendedByAgentId": agent,
            "recommendedAt": "2026-01-01T00:00:00Z",
            "fromPlan": true,
            "splits": splits,
        }))
        .execute(&pool)
        .await
        .unwrap();
    let approved = post(
        &app,
        &format!("/api/tickets/{parent}/approve-plan"),
        "{}",
        &cookie,
        &csrf,
    )
    .await;
    assert_eq!(approved.status(), StatusCode::OK, "approve");
    let children: Vec<Id> = sqlx::query_scalar(
        r#"
        SELECT id FROM tickets WHERE parent_ticket_id = $1
        ORDER BY created_at, id
        "#,
    )
    .bind(parent_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    GitSplit {
        split: Split {
            state,
            app,
            cookie,
            csrf,
            board_id,
            parent_id,
            children,
        },
        _git_keep: git_dir,
        local_path,
        _env: env,
    }
}

fn worktree_with_file(git_dir: &Path, worktrees: &Path, ticket_id: Id, file: &str) -> PathBuf {
    let paths = compute_paths(worktrees, "test-repo", ticket_id);
    let branch = legacy_ticket_branch(ticket_id);
    if let Some(parent) = paths.worktree_dir.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    // Entering Ready starts a tech-lead run, which may create this worktree first.
    if !paths.worktree_dir.join(".git").exists() {
        let added = Command::new("git")
            .args([
                "worktree",
                "add",
                "-B",
                &branch,
                paths.worktree_dir.to_str().unwrap(),
                "main",
            ])
            .current_dir(git_dir)
            .output()
            .unwrap();
        if !added.status.success() {
            let stderr = String::from_utf8_lossy(&added.stderr).into_owned();
            let mut reused = false;
            for _ in 0..50 {
                if paths.worktree_dir.join(".git").exists() {
                    reused = true;
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            assert!(reused, "{stderr}");
        }
    }
    std::fs::write(paths.worktree_dir.join(file), "change\n").unwrap();
    let add = Command::new("git")
        .args(["add", file])
        .current_dir(&paths.worktree_dir)
        .output()
        .unwrap();
    assert!(add.status.success(), "git add");
    let commit = Command::new("git")
        .args(["commit", "-m", file])
        .env("GIT_AUTHOR_NAME", "test")
        .env("GIT_AUTHOR_EMAIL", "test@localhost")
        .env("GIT_COMMITTER_NAME", "test")
        .env("GIT_COMMITTER_EMAIL", "test@localhost")
        .current_dir(&paths.worktree_dir)
        .output()
        .unwrap();
    assert!(
        commit.status.success(),
        "commit: {}",
        String::from_utf8_lossy(&commit.stderr)
    );
    paths.worktree_dir
}

async fn accept_and_merge(git: &GitSplit, child: Id) {
    let id = child.to_string();
    let moved = git
        .split
        .app
        .clone()
        .oneshot(common::json_request(
            "PATCH",
            &format!("/api/tickets/{id}/status"),
            r#"{"status":"wait_for_final_review"}"#,
            &git.split.cookie,
            &git.split.csrf,
        ))
        .await
        .unwrap();
    assert_eq!(moved.status(), StatusCode::OK, "wait for review");
    let accepted = post(
        &git.split.app,
        &format!("/api/tickets/{id}/final-approve"),
        "{}",
        &git.split.cookie,
        &git.split.csrf,
    )
    .await;
    assert_eq!(accepted.status(), StatusCode::OK, "accept");
    let merged = post(
        &git.split.app,
        &format!("/api/tickets/{id}/merge-branch"),
        r#"{"baseBranch":"main"}"#,
        &git.split.cookie,
        &git.split.csrf,
    )
    .await;
    let merged_status = merged.status();
    let merged: Value = common::json_body(merged).await;
    assert_eq!(merged_status, StatusCode::OK, "merge {merged}");
}

#[tokio::test]
async fn merge_button_starts_the_next_child_and_the_last_starts_verification() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let git = approved_split_with_repo(&["One", "Two"]).await;
    let worktrees = PathBuf::from(&git.split.state.config.agent.worktrees_path);
    assert_eq!(
        child_status(&git.split, git.split.children[0]).await,
        "ready"
    );
    assert_eq!(
        child_status(&git.split, git.split.children[1]).await,
        "backlog"
    );

    worktree_with_file(
        &git.local_path,
        &worktrees,
        git.split.children[0],
        "one.txt",
    );
    accept_and_merge(&git, git.split.children[0]).await;
    assert_eq!(
        child_status(&git.split, git.split.children[1]).await,
        "ready"
    );

    worktree_with_file(
        &git.local_path,
        &worktrees,
        git.split.children[1],
        "two.txt",
    );
    accept_and_merge(&git, git.split.children[1]).await;

    let pool = git.split.state.db.clone().unwrap();
    let runs: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM agent_runs WHERE ticket_id = $1 AND job_type = 'verify_parent'",
    )
    .bind(git.split.parent_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(runs, 1, "last merge starts parent verification");
}

#[tokio::test]
async fn approving_a_split_plan_leaves_every_child_plan_current_and_movable() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let prepared = prepare_plan_split(vec![
        json!({
            "title": "Assigned",
            "description": "With assignee.",
            "assignTo": "backend_engineer",
        }),
        json!({
            "title": "Unassigned",
            "description": "No assignee.",
        }),
    ])
    .await;
    let approved = approve_prepared(&prepared).await;
    assert_eq!(approved.status(), StatusCode::OK);

    let children = load_split_children(&prepared.pool, prepared.parent_id).await;
    assert_eq!(children.len(), 2);
    let parent = common::get_ticket(
        &prepared.app,
        &prepared.parent,
        &prepared.cookie,
        &prepared.csrf,
    )
    .await;
    assert_eq!(parent["status"], "in_progress");
    assert_eq!(parent["splitParent"], true);
    assert!(!parent["splitProgress"].is_null());

    for child_id in &children {
        let child = common::get_ticket(
            &prepared.app,
            &child_id.to_string(),
            &prepared.cookie,
            &prepared.csrf,
        )
        .await;
        assert_eq!(child["planApproved"], true, "{child}");

        // Child 1 is already Ready from autopilot; later chain children stay in
        // Backlog until deps are met — force past the guard to check the plan.
        if child["status"] == "backlog" {
            let ready = prepared
                .app
                .clone()
                .oneshot(common::json_request(
                    "PATCH",
                    &format!("/api/tickets/{child_id}/status"),
                    r#"{"status":"ready","force":true}"#,
                    &prepared.cookie,
                    &prepared.csrf,
                ))
                .await
                .unwrap();
            assert_eq!(ready.status(), StatusCode::OK, "child moves to Ready");
        }

        let in_progress = prepared
            .app
            .clone()
            .oneshot(common::json_request(
                "PATCH",
                &format!("/api/tickets/{child_id}/status"),
                r#"{"status":"in_progress","force":true}"#,
                &prepared.cookie,
                &prepared.csrf,
            ))
            .await
            .unwrap();
        assert_eq!(
            in_progress.status(),
            StatusCode::OK,
            "child moves to In Progress without plan refusal"
        );
    }
}

#[tokio::test]
async fn mid_approve_failure_keeps_plan_review_and_retry_succeeds() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let prepared = prepare_plan_split(vec![
        json!({ "title": "One", "description": "First." }),
        json!({ "title": "Two", "description": "Second." }),
    ])
    .await;

    // Fail before the split row is written: children exist briefly, then cleanup.
    sqlx::query(
        r#"
        CREATE OR REPLACE FUNCTION coppice_test_fail_plan_split() RETURNS trigger AS $$
        BEGIN
            RAISE EXCEPTION 'forced plan-split failure';
        END $$ LANGUAGE plpgsql
        "#,
    )
    .execute(&prepared.pool)
    .await
    .unwrap();
    sqlx::query(
        r#"
        CREATE TRIGGER coppice_test_fail_plan_split
        BEFORE INSERT ON ticket_plan_splits
        FOR EACH ROW EXECUTE FUNCTION coppice_test_fail_plan_split()
        "#,
    )
    .execute(&prepared.pool)
    .await
    .unwrap();

    let failed = approve_prepared(&prepared).await;
    assert_ne!(failed.status(), StatusCode::OK, "create failure surfaces");
    let body = common::json_body(failed).await;
    let message = body["message"].as_str().unwrap_or_default();
    assert!(
        message.contains("forced plan-split failure"),
        "API returns the create failure: {body}"
    );

    let status: String =
        sqlx::query_scalar("SELECT status FROM tickets WHERE id = $1")
            .bind(prepared.parent_id)
            .fetch_one(&prepared.pool)
            .await
            .unwrap();
    assert_eq!(status, "plan_review");
    let orphans: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM tickets WHERE parent_ticket_id = $1 AND archived_at IS NULL",
    )
    .bind(prepared.parent_id)
    .fetch_one(&prepared.pool)
    .await
    .unwrap();
    assert_eq!(orphans, 0, "orphans cleaned after mid-approve failure");
    let pending: Option<Value> = sqlx::query_scalar(
        "SELECT pending_split_recommendation FROM tickets WHERE id = $1",
    )
    .bind(prepared.parent_id)
    .fetch_one(&prepared.pool)
    .await
    .unwrap();
    assert!(pending.is_some(), "pending kept so retry can run");

    sqlx::query("DROP TRIGGER coppice_test_fail_plan_split ON ticket_plan_splits")
        .execute(&prepared.pool)
        .await
        .unwrap();
    sqlx::query("DROP FUNCTION coppice_test_fail_plan_split()")
        .execute(&prepared.pool)
        .await
        .unwrap();

    let approved = approve_prepared(&prepared).await;
    assert_eq!(approved.status(), StatusCode::OK, "retry succeeds");
    let children = load_split_children(&prepared.pool, prepared.parent_id).await;
    assert_eq!(children.len(), 2);
    let parent = common::get_ticket(
        &prepared.app,
        &prepared.parent,
        &prepared.cookie,
        &prepared.csrf,
    )
    .await;
    assert_eq!(parent["status"], "in_progress");
    assert_eq!(parent["splitProgress"]["children"][0]["status"], "ready");
}

#[tokio::test]
async fn double_approve_creates_only_one_child_set() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let prepared = prepare_plan_split(vec![
        json!({ "title": "One", "description": "First." }),
        json!({ "title": "Two", "description": "Second." }),
    ])
    .await;
    let first = approve_prepared(&prepared).await;
    assert_eq!(first.status(), StatusCode::OK);
    let children = load_split_children(&prepared.pool, prepared.parent_id).await;
    assert_eq!(children.len(), 2);

    let second = approve_prepared(&prepared).await;
    assert_ne!(second.status(), StatusCode::OK);
    let again = load_split_children(&prepared.pool, prepared.parent_id).await;
    assert_eq!(again.len(), 2, "second approve does not create more children");
    assert_eq!(again, children);
}

#[tokio::test]
async fn ready_parent_stuck_without_split_row_can_be_repaired() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let prepared = prepare_plan_split(vec![
        json!({ "title": "One", "description": "First." }),
        json!({ "title": "Two", "description": "Second." }),
    ])
    .await;

    // Reproduce the pre-fix stuck state: Ready, children with plans, no
    // ticket_plan_splits, pending cleared.
    let recommended_by_raw: String = sqlx::query_scalar(
        "SELECT pending_split_recommendation->>'recommendedByAgentId' FROM tickets WHERE id = $1",
    )
    .bind(prepared.parent_id)
    .fetch_one(&prepared.pool)
    .await
    .unwrap();
    let recommended_by = Id::parse_str(&recommended_by_raw).unwrap();
    let parent_ticket = coppice_server::services::ticket_service::TicketService::new(&prepared.pool)
        .get(prepared.parent_id)
        .await
        .unwrap()
        .ticket;
    let children = coppice_server::services::split_service::SplitService::new(
        &prepared.pool,
        &prepared.state.config.workflow,
    )
    .create_child_tickets(
        &parent_ticket,
        &[
            coppice_server::domain::workflow::SplitTicketSpec {
                title: "One".into(),
                description: "First.".into(),
                acceptance_criteria: None,
                assign_to: None,
                steps: Vec::new(),
                depends_on: None,
            },
            coppice_server::domain::workflow::SplitTicketSpec {
                title: "Two".into(),
                description: "Second.".into(),
                acceptance_criteria: None,
                assign_to: None,
                steps: Vec::new(),
                depends_on: None,
            },
        ],
        recommended_by,
    )
    .await
    .expect("seed children");
    assert_eq!(children.len(), 2);

    sqlx::query(
        r#"
        UPDATE tickets
        SET status = 'ready',
            approved_plan_id = $2,
            approved_plan_content_version = 1,
            pending_split_recommendation = NULL
        WHERE id = $1
        "#,
    )
    .bind(prepared.parent_id)
    .bind(prepared.plan_id)
    .execute(&prepared.pool)
    .await
    .unwrap();

    let has_split: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM ticket_plan_splits WHERE parent_ticket_id = $1)",
    )
    .bind(prepared.parent_id)
    .fetch_one(&prepared.pool)
    .await
    .unwrap();
    assert!(!has_split);

    let repaired = approve_prepared(&prepared).await;
    assert_eq!(repaired.status(), StatusCode::OK, "repair via approve");

    let parent = common::get_ticket(
        &prepared.app,
        &prepared.parent,
        &prepared.cookie,
        &prepared.csrf,
    )
    .await;
    assert_eq!(parent["status"], "in_progress");
    assert_eq!(parent["splitParent"], true);
    assert_eq!(
        parent["splitProgress"]["children"].as_array().unwrap().len(),
        2
    );
    assert_eq!(parent["splitProgress"]["children"][0]["status"], "ready");

    let child_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM tickets WHERE parent_ticket_id = $1 AND archived_at IS NULL",
    )
    .bind(prepared.parent_id)
    .fetch_one(&prepared.pool)
    .await
    .unwrap();
    assert_eq!(child_count, 2, "repair reuses existing children");
}

#[tokio::test]
async fn approve_plan_with_both_boxes_creates_flagged_children() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let git = approved_split_with_repo_flags(&["One", "Two"], true, true).await;
    let pool = git.split.state.db.clone().unwrap();
    for child in &git.split.children {
        let (skip, auto): (bool, bool) = sqlx::query_as(
            "SELECT skip_human_review, auto_merge FROM tickets WHERE id = $1",
        )
        .bind(child)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(skip, "child {child} should skip human review");
        assert!(auto, "child {child} should auto merge");
    }
    let (skip, auto): (bool, bool) = sqlx::query_as(
        "SELECT skip_human_review, auto_merge FROM tickets WHERE id = $1",
    )
    .bind(git.split.parent_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(skip);
    assert!(auto);
}

#[tokio::test]
async fn auto_merge_split_merges_children_then_starts_parent_verification() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let git = approved_split_with_repo_flags(&["One", "Two"], true, true).await;
    let worktrees = PathBuf::from(&git.split.state.config.agent.worktrees_path);
    assert_eq!(
        child_status(&git.split, git.split.children[0]).await,
        "ready"
    );
    assert_eq!(
        child_status(&git.split, git.split.children[1]).await,
        "backlog"
    );

    worktree_with_file(
        &git.local_path,
        &worktrees,
        git.split.children[0],
        "one.txt",
    );
    accept_and_auto_merge(&git, git.split.children[0]).await;
    assert_eq!(
        child_status(&git.split, git.split.children[1]).await,
        "ready"
    );

    worktree_with_file(
        &git.local_path,
        &worktrees,
        git.split.children[1],
        "two.txt",
    );
    accept_and_auto_merge(&git, git.split.children[1]).await;

    let pool = git.split.state.db.clone().unwrap();
    let runs: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM agent_runs WHERE ticket_id = $1 AND job_type = 'verify_parent'",
    )
    .bind(git.split.parent_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(runs, 1, "last auto-merge starts parent verification");
}

#[tokio::test]
async fn auto_merge_conflict_on_child_stops_the_chain() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let git = approved_split_with_repo_flags(&["One", "Two"], true, true).await;
    let worktrees = PathBuf::from(&git.split.state.config.agent.worktrees_path);
    let child = git.split.children[0];
    let worktree = worktree_with_file(&git.local_path, &worktrees, child, "conflict.txt");

    std::fs::write(git.local_path.join("conflict.txt"), "main side\n").unwrap();
    let add = Command::new("git")
        .args(["add", "conflict.txt"])
        .current_dir(&git.local_path)
        .output()
        .unwrap();
    assert!(add.status.success());
    let commit = Command::new("git")
        .args(["commit", "-m", "main conflict"])
        .env("GIT_AUTHOR_NAME", "test")
        .env("GIT_AUTHOR_EMAIL", "test@localhost")
        .env("GIT_COMMITTER_NAME", "test")
        .env("GIT_COMMITTER_EMAIL", "test@localhost")
        .current_dir(&git.local_path)
        .output()
        .unwrap();
    assert!(commit.status.success());

    std::fs::write(worktree.join("conflict.txt"), "feature side\n").unwrap();
    let add = Command::new("git")
        .args(["add", "conflict.txt"])
        .current_dir(&worktree)
        .output()
        .unwrap();
    assert!(add.status.success());
    let commit = Command::new("git")
        .args(["commit", "-m", "feature conflict"])
        .env("GIT_AUTHOR_NAME", "test")
        .env("GIT_AUTHOR_EMAIL", "test@localhost")
        .env("GIT_COMMITTER_NAME", "test")
        .env("GIT_COMMITTER_EMAIL", "test@localhost")
        .current_dir(&worktree)
        .output()
        .unwrap();
    assert!(commit.status.success());

    accept_child(&git, child).await;
    let outcome = coppice_server::services::git_chain::run_after_accept(&git.split.state, child).await;
    assert!(
        matches!(
            outcome,
            coppice_server::services::git_chain::ChainOutcome::Stopped(
                coppice_server::domain::git_state::GitOutcome::Conflict
            ) | coppice_server::services::git_chain::ChainOutcome::Skipped
        ),
        "{outcome:?}"
    );

    let detail = git
        .split
        .app
        .clone()
        .oneshot(common::json_request(
            "GET",
            &format!("/api/tickets/{child}"),
            "",
            &git.split.cookie,
            &git.split.csrf,
        ))
        .await
        .unwrap();
    let body: Value = common::json_body(detail).await;
    assert_eq!(body["status"], "done");
    assert_eq!(body["humanReview"]["gitState"], "conflict");
    assert!(
        body["humanReview"]["gitStateReason"]
            .as_str()
            .unwrap_or("")
            .contains("conflict"),
        "{body}"
    );
    assert_eq!(
        child_status(&git.split, git.split.children[1]).await,
        "backlog",
        "conflict must not start the next child"
    );
}

async fn approved_split_with_repo_flags(
    titles: &[&str],
    skip_human_review: bool,
    auto_merge: bool,
) -> GitSplit {
    let (git_dir, local_path) = common::create_temp_git_checkout();
    let (state, app, cookie, csrf, env) =
        common::bootstrap_and_login_with_state_and_workers("", |_| {}).await;
    let repo_id =
        common::register_test_repo(&app, &local_path.display().to_string(), &cookie, &csrf).await;
    let board_id = common::create_test_board(&app, &cookie, &csrf).await;
    let agent_id =
        common::create_agent_with_preset_key(&app, "backend_engineer", "Planner", &cookie, &csrf)
            .await;
    let agent = Id::parse_str(&agent_id).unwrap();
    let pool = state.db.clone().unwrap();
    common::disable_roster_agent(&app, "pm", &cookie, &csrf).await;
    sqlx::query("UPDATE agents SET role = 'PM' WHERE id = $1")
        .bind(agent)
        .execute(&pool)
        .await
        .unwrap();

    let parent = common::create_unplanned_ticket(&app, &board_id, &cookie, &csrf).await;
    common::set_ticket_repo(&app, &parent, &repo_id, &cookie, &csrf).await;
    let parent_id = Id::parse_str(&parent).unwrap();
    let status = app
        .clone()
        .oneshot(common::json_request(
            "PATCH",
            &format!("/api/tickets/{parent}/status"),
            r#"{"status":"plan_review"}"#,
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(status.status(), StatusCode::OK);

    sqlx::query(
        r#"
        INSERT INTO ticket_plans (id, ticket_id, revision, body, content_version)
        VALUES ($1, $2, 1, '## Plan', 1)
        "#,
    )
    .bind(Id::new())
    .bind(parent_id)
    .execute(&pool)
    .await
    .unwrap();
    let splits: Vec<Value> = titles
        .iter()
        .map(|title| json!({ "title": title, "description": format!("Do {title}.") }))
        .collect();
    sqlx::query("UPDATE tickets SET pending_split_recommendation = $2 WHERE id = $1")
        .bind(parent_id)
        .bind(json!({
            "recommendedByAgentId": agent,
            "recommendedAt": "2026-01-01T00:00:00Z",
            "fromPlan": true,
            "splits": splits,
        }))
        .execute(&pool)
        .await
        .unwrap();
    let body = json!({
        "skipHumanReview": skip_human_review,
        "autoMerge": auto_merge,
    });
    let approved = post(
        &app,
        &format!("/api/tickets/{parent}/approve-plan"),
        &body.to_string(),
        &cookie,
        &csrf,
    )
    .await;
    assert_eq!(approved.status(), StatusCode::OK, "approve");
    let children: Vec<Id> = sqlx::query_scalar(
        r#"
        SELECT id FROM tickets WHERE parent_ticket_id = $1
        ORDER BY created_at, id
        "#,
    )
    .bind(parent_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    GitSplit {
        split: Split {
            state,
            app,
            cookie,
            csrf,
            board_id,
            parent_id,
            children,
        },
        _git_keep: git_dir,
        local_path,
        _env: env,
    }
}

async fn accept_child(git: &GitSplit, child: Id) {
    let id = child.to_string();
    let moved = git
        .split
        .app
        .clone()
        .oneshot(common::json_request(
            "PATCH",
            &format!("/api/tickets/{id}/status"),
            r#"{"status":"wait_for_final_review"}"#,
            &git.split.cookie,
            &git.split.csrf,
        ))
        .await
        .unwrap();
    assert_eq!(moved.status(), StatusCode::OK, "wait for review");
    let accepted = post(
        &git.split.app,
        &format!("/api/tickets/{id}/final-approve"),
        "{}",
        &git.split.cookie,
        &git.split.csrf,
    )
    .await;
    assert_eq!(accepted.status(), StatusCode::OK, "accept");
}

async fn accept_and_auto_merge(git: &GitSplit, child: Id) {
    accept_child(git, child).await;
    let outcome = coppice_server::services::git_chain::run_after_accept(&git.split.state, child).await;
    assert!(
        matches!(
            outcome,
            coppice_server::services::git_chain::ChainOutcome::Merged
                | coppice_server::services::git_chain::ChainOutcome::Skipped
        ),
        "{outcome:?}"
    );
    for _ in 0..200 {
        let detail = git
            .split
            .app
            .clone()
            .oneshot(common::json_request(
                "GET",
                &format!("/api/tickets/{child}"),
                "",
                &git.split.cookie,
                &git.split.csrf,
            ))
            .await
            .unwrap();
        let body: Value = common::json_body(detail).await;
        if body["humanReview"]["gitState"].as_str() == Some("merged")
            || body["humanReview"]["merged"] == true
        {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("child {child} never reached merged");
}
