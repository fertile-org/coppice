use coppice_server::domain::Id;
use crate::common;

use axum::http::StatusCode;
use coppice_server::copy::plan::{
    NO_PM, NO_TECH_LEAD, PLAN_ALREADY_RUNNING, PLAN_APPROVED_NOTE, PLAN_CHANGES_DISCARDED,
    PLAN_REQUIRED, PLAN_STALE, READY_REQUIRES_PLAN,
};
use coppice_server::services::design_service::{CreateScope, DesignKind, DesignOption, DesignService};
use coppice_server::services::planning_service::PlanningService;
use coppice_server::services::worktree_service::build_ticket_branch;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use tower::ServiceExt;
async fn message(res: axum::response::Response) -> String {
    let body: serde_json::Value = common::json_body(res).await;
    body["message"].as_str().unwrap_or_default().to_string()
}

async fn comments(
    app: &axum::Router,
    ticket_id: &str,
    cookie: &str,
    csrf: &str,
) -> Vec<serde_json::Value> {
    let res = app
        .clone()
        .oneshot(common::json_request(
            "GET",
            &format!("/api/tickets/{ticket_id}/comments"),
            "",
            cookie,
            csrf,
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body: serde_json::Value = common::json_body(res).await;
    body.as_array().cloned().unwrap_or_default()
}

async fn runs(
    app: &axum::Router,
    ticket_id: &str,
    cookie: &str,
    csrf: &str,
) -> Vec<serde_json::Value> {
    let res = app
        .clone()
        .oneshot(common::json_request(
            "GET",
            &format!("/api/tickets/{ticket_id}/runs"),
            "",
            cookie,
            csrf,
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body: serde_json::Value = common::json_body(res).await;
    body["runs"].as_array().cloned().unwrap_or_default()
}

fn plan_runs(runs: &[serde_json::Value]) -> Vec<&serde_json::Value> {
    runs.iter()
        .filter(|run| run["jobType"].as_str() == Some("plan_ticket"))
        .collect()
}

/// The plan row is stored before the planning run is marked succeeded.
/// Wait for that status instead of reading it in the gap.
async fn succeeded_plan_runs(
    app: &axum::Router,
    ticket_id: &str,
    cookie: &str,
    csrf: &str,
    expected: usize,
) -> Vec<serde_json::Value> {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let listed = runs(app, ticket_id, cookie, csrf).await;
        let plan: Vec<serde_json::Value> = plan_runs(&listed).into_iter().cloned().collect();
        if plan.len() == expected && plan.iter().all(|run| run["status"] == "succeeded") {
            return plan;
        }
        assert!(
            Instant::now() < deadline,
            "plan runs stayed {plan:?}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test]
async fn drag_and_api_refuse_in_progress_without_an_approved_plan() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (app, cookie, csrf) = common::bootstrap_and_login().await;
    let board_id = common::create_test_board(&app, &cookie, &csrf).await;
    let ticket_id = common::create_unplanned_ticket(&app, &board_id, &cookie, &csrf).await;

    let patch = app
        .clone()
        .oneshot(common::json_request(
            "PATCH",
            &format!("/api/tickets/{ticket_id}/status"),
            r#"{"status":"in_progress"}"#,
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(patch.status(), StatusCode::BAD_REQUEST);
    assert_eq!(message(patch).await, PLAN_REQUIRED);

    let ticket = common::get_ticket(&app, &ticket_id, &cookie, &csrf).await;
    assert_eq!(ticket["status"], "backlog");
}

#[tokio::test]
async fn skip_planning_enters_ready_and_stays_there_without_a_tech_lead() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (app, cookie, csrf) = common::bootstrap_and_login().await;
    let board_id = common::create_test_board(&app, &cookie, &csrf).await;
    let ticket_id = common::create_unplanned_ticket(&app, &board_id, &cookie, &csrf).await;
    common::create_agent_with_preset_key(&app, "pm", "PM", &cookie, &csrf).await;
    common::disable_roster_agent(&app, "tech_lead", &cookie, &csrf).await;
    common::skip_planning(&app, &ticket_id, &cookie, &csrf).await;

    let direct = app
        .clone()
        .oneshot(common::json_request(
            "PATCH",
            &format!("/api/tickets/{ticket_id}/status"),
            r#"{"status":"in_progress"}"#,
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(direct.status(), StatusCode::OK);

    let other = common::create_unplanned_ticket(&app, &board_id, &cookie, &csrf).await;
    let blocked = app
        .clone()
        .oneshot(common::json_request(
            "PATCH",
            &format!("/api/tickets/{other}/status"),
            r#"{"status":"ready"}"#,
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(blocked.status(), StatusCode::BAD_REQUEST);
    assert_eq!(message(blocked).await, READY_REQUIRES_PLAN);

    common::skip_planning(&app, &other, &cookie, &csrf).await;
    let ready = app
        .clone()
        .oneshot(common::json_request(
            "PATCH",
            &format!("/api/tickets/{other}/status"),
            r#"{"status":"ready"}"#,
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(ready.status(), StatusCode::OK);
    let ticket = common::get_ticket(&app, &other, &cookie, &csrf).await;
    assert_eq!(ticket["status"], "ready");
    assert!(ticket["assigneeAgentId"].is_null());
    assert!(plan_runs(&runs(&app, &other, &cookie, &csrf).await).is_empty());
    let notes = comments(&app, &other, &cookie, &csrf).await;
    assert!(notes.iter().any(|note| note["body"] == NO_TECH_LEAD));
}

#[tokio::test]
async fn backlog_plan_run_uses_the_pm_not_the_assignee() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (app, cookie, csrf) = common::bootstrap_and_login().await;
    let board_id = common::create_test_board(&app, &cookie, &csrf).await;
    let pm_id = common::create_agent_with_preset_key(&app, "pm", "PM", &cookie, &csrf).await;
    let engineer_id =
        common::create_agent_with_preset_key(&app, "backend_engineer", "Backend", &cookie, &csrf)
            .await;
    let ticket_id = common::create_unplanned_ticket(&app, &board_id, &cookie, &csrf).await;
    common::assign_agent_to_ticket(&app, &ticket_id, &engineer_id, &cookie, &csrf).await;

    let started = app
        .clone()
        .oneshot(common::json_request(
            "POST",
            &format!("/api/tickets/{ticket_id}/plan-runs"),
            "",
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(started.status(), StatusCode::OK);

    let again = app
        .clone()
        .oneshot(common::json_request(
            "POST",
            &format!("/api/tickets/{ticket_id}/plan-runs"),
            "",
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(again.status(), StatusCode::OK);

    let listed = runs(&app, &ticket_id, &cookie, &csrf).await;
    let plans = plan_runs(&listed);
    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0]["agentId"], pm_id);
    assert_ne!(plans[0]["agentId"], engineer_id);
    let ticket = common::get_ticket(&app, &ticket_id, &cookie, &csrf).await;
    assert_eq!(ticket["status"], "backlog");
    assert_eq!(ticket["latestPlanRunStatus"], "queued");
}

#[tokio::test]
async fn planning_without_a_pm_stays_in_backlog_and_says_why() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (app, cookie, csrf) = common::bootstrap_and_login().await;
    let board_id = common::create_test_board(&app, &cookie, &csrf).await;
    common::disable_roster_agent(&app, "pm", &cookie, &csrf).await;
    let ticket_id = common::create_unplanned_ticket(&app, &board_id, &cookie, &csrf).await;

    let started = app
        .clone()
        .oneshot(common::json_request(
            "POST",
            &format!("/api/tickets/{ticket_id}/plan-runs"),
            "",
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(started.status(), StatusCode::BAD_REQUEST);
    assert_eq!(message(started).await, NO_PM);
    let ticket = common::get_ticket(&app, &ticket_id, &cookie, &csrf).await;
    assert_eq!(ticket["status"], "backlog");
    let notes = comments(&app, &ticket_id, &cookie, &csrf).await;
    assert!(notes.iter().any(|note| note["body"] == NO_PM));
    assert!(plan_runs(&runs(&app, &ticket_id, &cookie, &csrf).await).is_empty());
}

#[tokio::test]
async fn an_engineer_assignee_does_not_become_the_planner() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (app, cookie, csrf) = common::bootstrap_and_login().await;
    let board_id = common::create_test_board(&app, &cookie, &csrf).await;
    common::disable_roster_agent(&app, "pm", &cookie, &csrf).await;
    let engineer_id =
        common::create_agent_with_preset_key(&app, "backend_engineer", "Backend", &cookie, &csrf)
            .await;
    let ticket_id = common::create_unplanned_ticket(&app, &board_id, &cookie, &csrf).await;
    common::assign_agent_to_ticket(&app, &ticket_id, &engineer_id, &cookie, &csrf).await;

    let started = app
        .clone()
        .oneshot(common::json_request(
            "POST",
            &format!("/api/tickets/{ticket_id}/plan-runs"),
            "",
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(started.status(), StatusCode::BAD_REQUEST);
    assert_eq!(message(started).await, NO_PM);
    assert!(plan_runs(&runs(&app, &ticket_id, &cookie, &csrf).await).is_empty());
    let ticket = common::get_ticket(&app, &ticket_id, &cookie, &csrf).await;
    assert_eq!(ticket["assigneeAgentId"], engineer_id);
    assert_eq!(ticket["status"], "backlog");
}

const CANONICAL_PLAN: &str = "## Plan\n\n### Approach\nShip the parser first.\n\n### Steps\n- [ ] Add the column\n- [ ] Gate In Progress\n\n### Risks\nNone.\n\n### Out of scope\nNone.\n";

async fn post_plan(
    app: &axum::Router,
    ticket_id: &str,
    agent_id: Id,
    pool: &sqlx::PgPool,
    cookie: &str,
    csrf: &str,
) {
    let planning = PlanningService::new(pool);
    let ticket = Id::parse_str(ticket_id).unwrap();
    planning
        .insert_plan(ticket, agent_id, CANONICAL_PLAN, None, false, false)
        .await
        .expect("insert plan");
    planning.bind_latest_plan(ticket).await.expect("bind plan");
    let moved = app
        .clone()
        .oneshot(common::json_request(
            "PATCH",
            &format!("/api/tickets/{ticket_id}/status"),
            r#"{"status":"plan_review"}"#,
            cookie,
            csrf,
        ))
        .await
        .unwrap();
    assert_eq!(moved.status(), StatusCode::OK);
}

#[tokio::test]
async fn ask_for_changes_revises_the_plan_and_refuses_a_second_request() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf) = common::bootstrap_and_login_with_state().await;
    let board_id = common::create_test_board(&app, &cookie, &csrf).await;
    let pm_id = common::create_agent_with_preset_key(&app, "pm", "PM", &cookie, &csrf).await;
    let ticket_id = common::create_unplanned_ticket(&app, &board_id, &cookie, &csrf).await;
    common::assign_agent_to_ticket(&app, &ticket_id, &pm_id, &cookie, &csrf).await;
    let pool = state.db.as_ref().expect("db");
    post_plan(
        &app,
        &ticket_id,
        Id::parse_str(&pm_id).unwrap(),
        pool,
        &cookie,
        &csrf,
    )
    .await;

    let ask = app
        .clone()
        .oneshot(common::json_request(
            "POST",
            &format!("/api/tickets/{ticket_id}/plan-changes"),
            r#"{"comment":"Drop the migration."}"#,
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(ask.status(), StatusCode::OK);
    let ticket = common::get_ticket(&app, &ticket_id, &cookie, &csrf).await;
    assert_eq!(ticket["status"], "plan_review");
    assert_eq!(
        ticket["pendingPlan"]["changeRequests"],
        serde_json::json!(["Drop the migration."])
    );
    let thread = comments(&app, &ticket_id, &cookie, &csrf).await;
    assert!(thread.iter().all(|note| {
        note["intent"] != "review_feedback" && note["body"] != "Drop the migration."
    }));
    assert_eq!(
        plan_runs(&runs(&app, &ticket_id, &cookie, &csrf).await).len(),
        1
    );

    let again = app
        .oneshot(common::json_request(
            "POST",
            &format!("/api/tickets/{ticket_id}/plan-changes"),
            r#"{"comment":"Again."}"#,
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(again.status(), StatusCode::BAD_REQUEST);
    assert_eq!(message(again).await, PLAN_ALREADY_RUNNING);
}

#[tokio::test]
async fn approve_posts_the_note_and_the_review_checklist() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf) = common::bootstrap_and_login_with_state().await;
    let board_id = common::create_test_board(&app, &cookie, &csrf).await;
    let pm_id = common::create_agent_with_preset_key(&app, "pm", "PM", &cookie, &csrf).await;
    common::disable_roster_agent(&app, "tech_lead", &cookie, &csrf).await;
    let ticket_id = common::create_unplanned_ticket(&app, &board_id, &cookie, &csrf).await;
    let pool = state.db.as_ref().expect("db");
    let pm_uuid = Id::parse_str(&pm_id).unwrap();
    post_plan(&app, &ticket_id, pm_uuid, pool, &cookie, &csrf).await;

    let edited = app
        .clone()
        .oneshot(common::json_request(
            "PATCH",
            &format!("/api/tickets/{ticket_id}"),
            r#"{"title":"Renamed after the plan"}"#,
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(edited.status(), StatusCode::OK);
    let stale = app
        .clone()
        .oneshot(common::json_request(
            "POST",
            &format!("/api/tickets/{ticket_id}/approve-plan"),
            "",
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(stale.status(), StatusCode::BAD_REQUEST);
    assert_eq!(message(stale).await, PLAN_STALE);

    post_plan(&app, &ticket_id, pm_uuid, pool, &cookie, &csrf).await;
    let in_review = common::get_ticket(&app, &ticket_id, &cookie, &csrf).await;
    assert_eq!(in_review["pendingPlan"]["markdown"], CANONICAL_PLAN.trim());
    let original = in_review["description"].as_str().unwrap().to_string();
    let approve = app
        .clone()
        .oneshot(common::json_request(
            "POST",
            &format!("/api/tickets/{ticket_id}/approve-plan"),
            "",
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(approve.status(), StatusCode::OK);
    let approved = common::get_ticket(&app, &ticket_id, &cookie, &csrf).await;
    assert_eq!(approved["status"], "ready");
    assert!(approved["assigneeAgentId"].is_null());
    assert!(approved.get("pendingPlan").is_none());
    // The original text stays first; the plan follows as the approved plan.
    let description = approved["description"].as_str().unwrap();
    assert!(description.starts_with(original.trim()), "{description}");
    assert!(
        description.contains("## Approved plan\n\n### Approach"),
        "{description}"
    );
    assert!(!description.contains("## Plan\n"), "{description}");
    assert!(approved["planApproved"].as_bool().unwrap(), "{approved}");
    let notes = comments(&app, &ticket_id, &cookie, &csrf).await;
    assert!(notes.iter().any(|note| note["body"] == PLAN_APPROVED_NOTE));
    assert!(notes.iter().any(|note| note["body"] == NO_TECH_LEAD));

    let review = app
        .clone()
        .oneshot(common::json_request(
            "PATCH",
            &format!("/api/tickets/{ticket_id}/status"),
            r#"{"status":"wait_for_final_review"}"#,
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(review.status(), StatusCode::OK);
    let shown = common::get_ticket(&app, &ticket_id, &cookie, &csrf).await;
    assert_eq!(
        shown["approvedPlan"]["steps"],
        serde_json::json!(["Add the column", "Gate In Progress"])
    );
}

#[tokio::test]
async fn a_planning_run_posts_the_plan_and_moves_to_plan_review() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf, _env) =
        common::bootstrap_and_login_with_auto_start_workers().await;
    let board_id = common::create_test_board(&app, &cookie, &csrf).await;
    let pm_id = common::create_agent_with_preset_key(&app, "pm", "PM", &cookie, &csrf).await;
    let ticket_id = common::create_unplanned_ticket(&app, &board_id, &cookie, &csrf).await;
    common::assign_agent_to_ticket(&app, &ticket_id, &pm_id, &cookie, &csrf).await;

    let started = app
        .clone()
        .oneshot(common::json_request(
            "POST",
            &format!("/api/tickets/{ticket_id}/plan-runs"),
            "",
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(started.status(), StatusCode::OK);

    let ticket = common::poll_ticket_until(
        &app,
        &ticket_id,
        &cookie,
        &csrf,
        "plan review",
        Duration::from_secs(15),
        |ticket| ticket["status"] == "plan_review",
    )
    .await;
    assert_eq!(ticket["status"], "plan_review");
    let body = ticket["pendingPlan"]["markdown"]
        .as_str()
        .expect("pending plan");
    assert!(body.contains("## Plan"));
    assert!(body.contains("- [ ] Add the column"));
    assert_eq!(ticket["pendingPlan"]["revision"], 1);
    let thread = comments(&app, &ticket_id, &cookie, &csrf).await;
    assert!(thread.iter().all(|note| note["intent"] != "plan"));
    assert_eq!(
        plan_runs(&runs(&app, &ticket_id, &cookie, &csrf).await).len(),
        1
    );
    assert!(thread
        .iter()
        .all(|note| note["body"] != PLAN_CHANGES_DISCARDED));
}

fn git_stdout(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git");
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

struct TicketGit {
    _repo_dir: tempfile::TempDir,
    repo: PathBuf,
    worktree: PathBuf,
    main_sha: String,
    branch_sha: String,
}

fn snapshot_ticket_git(git: &TicketGit) {
    assert_eq!(git_stdout(&git.repo, &["rev-parse", "main"]), git.main_sha);
    let branch = git_stdout(&git.worktree, &["rev-parse", "--abbrev-ref", "HEAD"]);
    assert_eq!(
        git_stdout(&git.repo, &["rev-parse", &branch]),
        git.branch_sha
    );
    assert_eq!(
        git_stdout(&git.worktree, &["rev-parse", "HEAD"]),
        git.branch_sha
    );
    assert!(git.worktree.join("feature.txt").is_file());
    assert!(!git.worktree.join("plan-leak.txt").exists());
    assert!(!git.repo.join("plan-leak.txt").exists());
    assert!(git_stdout(&git.worktree, &["status", "--porcelain"]).is_empty());
    assert!(git_stdout(&git.repo, &["status", "--porcelain"]).is_empty());
    let listed = git_stdout(&git.repo, &["worktree", "list"]);
    assert!(!listed.contains("plan-scratch"));
}

/// The scratch worktree is removed after the run finishes, so a ticket can
/// show the run's outcome a moment before `git worktree list` drops it.
async fn wait_for_scratch_removal(git: &TicketGit) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while git_stdout(&git.repo, &["worktree", "list"]).contains("plan-scratch") {
        if Instant::now() >= deadline {
            panic!("timed out waiting for the plan scratch worktree to be removed");
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn open_planned_repo(
    app: &axum::Router,
    state: &coppice_server::AppState,
    preset_source: &str,
    cookie: &str,
    csrf: &str,
) -> (String, TicketGit) {
    common::disable_roster_agent(app, "pm", cookie, csrf).await;
    common::disable_roster_agent(app, "tech_lead", cookie, csrf).await;
    let board_id = common::create_test_board(app, cookie, csrf).await;
    let (repo_dir, local_path) = common::create_temp_git_checkout();
    let repo_id =
        common::register_test_repo(app, &local_path.display().to_string(), cookie, csrf).await;
    let agent_id =
        common::create_agent_with_preset_key(app, "backend_engineer", "Planner", cookie, csrf)
            .await;
    let pool = state.db.as_ref().expect("db");
    sqlx::query("UPDATE agents SET preset_source = $2, role = 'PM' WHERE id = $1")
        .bind(Id::parse_str(&agent_id).expect("agent uuid"))
        .bind(preset_source)
        .execute(pool)
        .await
        .expect("point planner at the plan fixture");
    let ticket_id = common::create_unplanned_ticket(app, &board_id, cookie, csrf).await;
    common::set_ticket_repo(app, &ticket_id, &repo_id, cookie, csrf).await;
    common::assign_agent_to_ticket(app, &ticket_id, &agent_id, cookie, csrf).await;
    let worktrees = PathBuf::from(&state.config.agent.worktrees_path);
    let worktree =
        common::setup_persisted_worktree(
        state.db.as_ref().expect("db"),
        &local_path,
        &worktrees,
        "test-repo",
        &ticket_id,
    )
    .await;
    let ticket_uuid = Id::parse_str(&ticket_id).expect("ticket uuid");
    let branch = build_ticket_branch(ticket_uuid, "Test ticket");
    let git = TicketGit {
        main_sha: git_stdout(&local_path, &["rev-parse", "main"]),
        branch_sha: git_stdout(&local_path, &["rev-parse", &branch]),
        worktree,
        repo: local_path,
        _repo_dir: repo_dir,
    };
    assert_ne!(git.main_sha, git.branch_sha);
    (ticket_id, git)
}

async fn scratch_for(
    app: &axum::Router,
    worktrees: &Path,
    ticket_id: &str,
    cookie: &str,
    csrf: &str,
) -> PathBuf {
    let listed = common::poll_runs_until_count(
        app,
        ticket_id,
        cookie,
        csrf,
        "plan run id",
        Duration::from_secs(15),
        |runs| plan_runs(runs).len() == 1,
    )
    .await;
    let run_id = plan_runs(&listed)[0]["id"].as_str().expect("run id");
    worktrees.join("plan-scratch").join(run_id)
}

async fn wait_for_path(label: &str, timeout: Duration, present: bool, path: &Path) {
    let deadline = Instant::now() + timeout;
    loop {
        if path.exists() == present {
            return;
        }
        if Instant::now() >= deadline {
            panic!("timed out waiting for {label}; exists={}", path.exists());
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn assert_discard_note(app: &axum::Router, ticket_id: &str, cookie: &str, csrf: &str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let notes = comments(app, ticket_id, cookie, csrf).await;
        if notes
            .iter()
            .any(|note| note["body"] == PLAN_CHANGES_DISCARDED)
        {
            return;
        }
        if Instant::now() >= deadline {
            panic!("timed out waiting for the discarded-changes note");
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test]
async fn plan_run_discards_scratch_writes_and_leaves_the_ticket_untouched() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf, _env) =
        common::bootstrap_and_login_with_auto_start_workers().await;
    let (ticket_id, git) = open_planned_repo(&app, &state, "plan_writer", &cookie, &csrf).await;

    let ticket = common::poll_ticket_until(
        &app,
        &ticket_id,
        &cookie,
        &csrf,
        "plan review after a writing plan run",
        Duration::from_secs(20),
        |ticket| ticket["status"] == "plan_review",
    )
    .await;
    assert_eq!(ticket["status"], "plan_review");
    let worktrees = PathBuf::from(&state.config.agent.worktrees_path);
    let scratch = scratch_for(&app, &worktrees, &ticket_id, &cookie, &csrf).await;
    assert!(!scratch.starts_with(&git.worktree));
    wait_for_path("scratch removal", Duration::from_secs(15), false, &scratch).await;
    assert_discard_note(&app, &ticket_id, &cookie, &csrf).await;
    let listed = runs(&app, &ticket_id, &cookie, &csrf).await;
    let plan = plan_runs(&listed);
    assert_eq!(plan.len(), 1);
    assert!(plan[0]["worktreePath"].is_null());
    snapshot_ticket_git(&git);
}

#[tokio::test]
async fn plan_run_removes_scratch_when_the_run_fails() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf, _env) =
        common::bootstrap_and_login_with_auto_start_workers().await;
    let (ticket_id, git) =
        open_planned_repo(&app, &state, "plan_writer_fail", &cookie, &csrf).await;

    let listed = common::poll_runs_until_count(
        &app,
        &ticket_id,
        &cookie,
        &csrf,
        "failed plan run",
        Duration::from_secs(20),
        |runs| {
            plan_runs(runs)
                .iter()
                .any(|run| run["status"].as_str() == Some("failed"))
        },
    )
    .await;
    let run_id = plan_runs(&listed)[0]["id"].as_str().expect("run id");
    let scratch = PathBuf::from(&state.config.agent.worktrees_path)
        .join("plan-scratch")
        .join(run_id);
    wait_for_path(
        "failed scratch removal",
        Duration::from_secs(15),
        false,
        &scratch,
    )
    .await;
    let ticket = common::get_ticket(&app, &ticket_id, &cookie, &csrf).await;
    assert_eq!(ticket["status"], "backlog");
    assert_discard_note(&app, &ticket_id, &cookie, &csrf).await;
    snapshot_ticket_git(&git);
}

#[tokio::test]
async fn plan_run_removes_scratch_when_the_run_is_cancelled() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf, _env) =
        common::bootstrap_and_login_with_auto_start_workers().await;
    let (ticket_id, git) =
        open_planned_repo(&app, &state, "plan_writer_slow", &cookie, &csrf).await;

    let worktrees = PathBuf::from(&state.config.agent.worktrees_path);
    let scratch = scratch_for(&app, &worktrees, &ticket_id, &cookie, &csrf).await;
    let leak = scratch.join("plan-leak.txt");
    wait_for_path("scratch write", Duration::from_secs(15), true, &leak).await;
    let run_id = scratch.file_name().unwrap().to_string_lossy().to_string();
    let stop = app
        .clone()
        .oneshot(common::json_request(
            "POST",
            &format!("/api/agent-runs/{run_id}/stop"),
            "",
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(stop.status(), StatusCode::OK);
    wait_for_path(
        "cancelled scratch removal",
        Duration::from_secs(15),
        false,
        &scratch,
    )
    .await;
    let listed = common::poll_runs_until_count(
        &app,
        &ticket_id,
        &cookie,
        &csrf,
        "cancelled plan run",
        Duration::from_secs(15),
        |runs| {
            plan_runs(runs)
                .iter()
                .any(|run| run["status"].as_str() == Some("cancelled"))
        },
    )
    .await;
    assert_eq!(plan_runs(&listed)[0]["status"], "cancelled");
    assert_discard_note(&app, &ticket_id, &cookie, &csrf).await;
    snapshot_ticket_git(&git);
}

fn git_raw(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git");
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("git snapshot is utf-8")
}

fn repo_ref_snapshot(dir: &Path) -> (String, String) {
    (
        git_raw(
            dir,
            &["for-each-ref", "refs/heads", "refs/tags", "refs/remotes"],
        ),
        git_raw(dir, &["remote", "-v"]),
    )
}

#[tokio::test]
async fn plan_run_leaves_branches_tags_and_remotes_unchanged() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf, _env) =
        common::bootstrap_and_login_with_auto_start_workers().await;
    let (ticket_id, git) = open_planned_repo(&app, &state, "plan_writer", &cookie, &csrf).await;
    let status = Command::new("git")
        .args(["tag", "v1"])
        .current_dir(&git.repo)
        .status()
        .expect("tag");
    assert!(status.success());
    let status = Command::new("git")
        .args(["remote", "add", "origin", "https://example.test/repo.git"])
        .current_dir(&git.repo)
        .status()
        .expect("remote");
    assert!(status.success());
    let status = Command::new("git")
        .args(["update-ref", "refs/remotes/origin/main", &git.main_sha])
        .current_dir(&git.repo)
        .status()
        .expect("remote-tracking ref");
    assert!(status.success());
    let before = repo_ref_snapshot(&git.repo);
    assert!(before.0.contains("refs/heads/main"));
    assert!(before.0.contains("refs/heads/agent/"));
    assert!(before.0.contains("refs/tags/v1"));
    assert!(before.0.contains("refs/remotes/origin/main"));
    assert!(before.1.contains("origin"));
    assert!(before.1.contains("(fetch)"));
    assert!(before.1.contains("(push)"));

    let ticket = common::poll_ticket_until(
        &app,
        &ticket_id,
        &cookie,
        &csrf,
        "plan review without ref changes",
        Duration::from_secs(20),
        |ticket| ticket["status"] == "plan_review",
    )
    .await;
    assert_eq!(ticket["status"], "plan_review");
    let after = repo_ref_snapshot(&git.repo);
    assert_eq!(before, after, "plan run changed branches, tags, or remotes");
    wait_for_scratch_removal(&git).await;
    snapshot_ticket_git(&git);

    let listed = runs(&app, &ticket_id, &cookie, &csrf).await;
    let run_id = plan_runs(&listed)[0]["id"].as_str().expect("run id");
    let log_path = PathBuf::from(&state.config.storage.artifacts_dir)
        .join("runs")
        .join(run_id)
        .join("terminal.log");
    let log = std::fs::read_to_string(&log_path).unwrap_or_default();
    assert!(
        !log.contains("git for-each-ref refs/heads refs/tags refs/remotes\n"),
        "unchanged refs were written to the run log:\n{log}"
    );
}

async fn ask_for_changes(
    app: &axum::Router,
    ticket_id: &str,
    comment: &str,
    cookie: &str,
    csrf: &str,
) {
    let ask = app
        .clone()
        .oneshot(common::json_request(
            "POST",
            &format!("/api/tickets/{ticket_id}/plan-changes"),
            &serde_json::json!({ "comment": comment }).to_string(),
            cookie,
            csrf,
        ))
        .await
        .unwrap();
    assert_eq!(ask.status(), StatusCode::OK);
}

/// Mark the queued plan run finished so another Ask for changes can start.
async fn finish_latest_plan_run(pool: &sqlx::PgPool, ticket_id: Id) {
    let run_id: Id = sqlx::query_scalar(
        r#"
        SELECT id FROM agent_runs
        WHERE ticket_id = $1 AND job_type = 'plan_ticket' AND status IN ('queued', 'running')
        ORDER BY created_at DESC LIMIT 1
        "#,
    )
    .bind(ticket_id)
    .fetch_one(pool)
    .await
    .expect("plan run");
    sqlx::query("UPDATE agent_runs SET status = 'succeeded', ended_at = now() WHERE id = $1")
        .bind(run_id)
        .execute(pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn revision_runs_get_the_previous_plan_and_every_change_request() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf) = common::bootstrap_and_login_with_state().await;
    let board_id = common::create_test_board(&app, &cookie, &csrf).await;
    let pm_id = common::create_agent_with_preset_key(&app, "pm", "PM", &cookie, &csrf).await;
    let pm = Id::parse_str(&pm_id).unwrap();
    let ticket_id = common::create_unplanned_ticket(&app, &board_id, &cookie, &csrf).await;
    let ticket = Id::parse_str(&ticket_id).unwrap();
    common::assign_agent_to_ticket(&app, &ticket_id, &pm_id, &cookie, &csrf).await;
    let pool = state.db.as_ref().expect("db");
    let planning = PlanningService::new(pool);

    // First plan: no revision context.
    post_plan(&app, &ticket_id, pm, pool, &cookie, &csrf).await;
    assert_eq!(planning.revision_context(ticket).await.unwrap(), None);

    // Round 2.
    ask_for_changes(&app, &ticket_id, "Use Postgres.", &cookie, &csrf).await;
    finish_latest_plan_run(pool, ticket).await;
    let round_two = planning
        .revision_context(ticket)
        .await
        .unwrap()
        .expect("revision");
    assert_eq!(round_two.previous_plan, CANONICAL_PLAN.trim());
    assert_eq!(round_two.requests, vec!["Use Postgres."]);

    let second_plan = "### Changes requested\n- Use Postgres: switched the store.\n\n## Plan\n\n### Approach\nPostgres.\n\n### Steps\n- [ ] Add the table\n";
    planning
        .insert_plan(ticket, pm, second_plan, None, false, false)
        .await
        .unwrap();
    planning.bind_latest_plan(ticket).await.unwrap();

    // A review comment that did not start a plan run is not a change request.
    let review = app
        .clone()
        .oneshot(common::json_request(
            "POST",
            &format!("/api/tickets/{ticket_id}/comments"),
            r#"{"body":"Unrelated review note.","intent":"review_feedback"}"#,
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(review.status(), StatusCode::CREATED);

    // Round 3: both requests, oldest first, and the plan it replaces.
    ask_for_changes(&app, &ticket_id, "Split the API change.", &cookie, &csrf).await;
    finish_latest_plan_run(pool, ticket).await;
    let round_three = planning
        .revision_context(ticket)
        .await
        .unwrap()
        .expect("revision");
    assert_eq!(
        round_three.requests,
        vec!["Use Postgres.", "Split the API change."]
    );
    assert!(round_three
        .previous_plan
        .starts_with("### Changes requested"));
    assert!(round_three.previous_plan.contains("- [ ] Add the table"));
}

async fn post_json(
    app: &axum::Router,
    path: &str,
    body: serde_json::Value,
    cookie: &str,
    csrf: &str,
) -> axum::response::Response {
    app.clone()
        .oneshot(common::json_request(
            "POST",
            path,
            &body.to_string(),
            cookie,
            csrf,
        ))
        .await
        .unwrap()
}

#[tokio::test]
async fn questions_wait_in_plan_review_and_answers_start_the_plan() {
    use coppice_server::copy::plan::{
        APPROVE_WAITING_FOR_ANSWERS, NO_PLAN_YET, QUESTIONS_COMMENT_TITLE, SEND_ANSWERS_REQUIRED,
    };
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf, _env) =
        common::bootstrap_and_login_with_auto_start_workers().await;
    let (ticket_id, git) = open_planned_repo(&app, &state, "plan_questioner", &cookie, &csrf).await;
    let board_id = common::get_ticket(&app, &ticket_id, &cookie, &csrf).await["boardId"]
        .as_str()
        .unwrap()
        .to_string();

    let ticket = common::poll_ticket_until(
        &app,
        &ticket_id,
        &cookie,
        &csrf,
        "waiting for answers",
        Duration::from_secs(20),
        // The questions are stored just before the move to Plan Review.
        |ticket| ticket["planQuestions"]["waiting"] == true && ticket["status"] == "plan_review",
    )
    .await;
    assert_eq!(ticket["status"], "plan_review");
    assert_eq!(ticket["hasPlan"], false);
    assert_eq!(
        ticket["planQuestions"]["questions"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let thread = comments(&app, &ticket_id, &cookie, &csrf).await;
    let asked = thread
        .iter()
        .find(|note| note["intent"] == "clarification_request")
        .expect("questions comment");
    assert!(asked["body"]
        .as_str()
        .unwrap()
        .starts_with(QUESTIONS_COMMENT_TITLE));
    assert!(asked["body"]
        .as_str()
        .unwrap()
        .contains("Suggested answer: Postgres"));
    assert!(thread.iter().all(|note| note["intent"] != "plan"));
    wait_for_scratch_removal(&git).await;
    snapshot_ticket_git(&git);

    // A waiting ticket is outside the review cap.
    let pool = state.db.as_ref().expect("db");
    let occupancy = coppice_server::services::review_capacity::ReviewCapacityService::new(pool)
        .occupancy(Id::parse_str(&board_id).unwrap(), true)
        .await
        .unwrap();
    assert_eq!(occupancy, 0);

    let approve = post_json(
        &app,
        &format!("/api/tickets/{ticket_id}/approve-plan"),
        serde_json::json!({}),
        &cookie,
        &csrf,
    )
    .await;
    assert_eq!(approve.status(), StatusCode::BAD_REQUEST);
    assert_eq!(message(approve).await, APPROVE_WAITING_FOR_ANSWERS);
    let ask = post_json(
        &app,
        &format!("/api/tickets/{ticket_id}/plan-changes"),
        serde_json::json!({ "comment": "Change it." }),
        &cookie,
        &csrf,
    )
    .await;
    assert_eq!(ask.status(), StatusCode::BAD_REQUEST);
    assert_eq!(message(ask).await, NO_PLAN_YET);
    let empty = post_json(
        &app,
        &format!("/api/tickets/{ticket_id}/plan-answers"),
        serde_json::json!({ "answers": ["  ", ""] }),
        &cookie,
        &csrf,
    )
    .await;
    assert_eq!(empty.status(), StatusCode::BAD_REQUEST);
    assert_eq!(message(empty).await, SEND_ANSWERS_REQUIRED);

    // The next run writes a plan.
    let planner: Id = sqlx::query_scalar("SELECT assignee_agent_id FROM tickets WHERE id = $1")
        .bind(Id::parse_str(&ticket_id).unwrap())
        .fetch_one(pool)
        .await
        .unwrap();
    sqlx::query("UPDATE agents SET preset_source = 'plan_writer' WHERE id = $1")
        .bind(planner)
        .execute(pool)
        .await
        .unwrap();
    let sent = post_json(
        &app,
        &format!("/api/tickets/{ticket_id}/plan-answers"),
        serde_json::json!({ "answers": ["Postgres"] }),
        &cookie,
        &csrf,
    )
    .await;
    assert_eq!(sent.status(), StatusCode::OK);
    let sent = common::json_body(sent).await;
    assert_eq!(sent["status"], "plan_review");
    assert_eq!(sent["planQuestions"]["waiting"], false);

    let ticket = common::poll_ticket_until(
        &app,
        &ticket_id,
        &cookie,
        &csrf,
        "plan after answers",
        Duration::from_secs(20),
        |ticket| ticket["hasPlan"] == true,
    )
    .await;
    assert_eq!(ticket["status"], "plan_review");
    let thread = comments(&app, &ticket_id, &cookie, &csrf).await;
    let answers = thread
        .iter()
        .find(|note| note["intent"] == "clarification_answer")
        .expect("answers comment");
    let body = answers["body"].as_str().unwrap();
    assert!(body.contains("Which database should the store use?"));
    assert!(body.contains("Postgres"));
    assert!(body.contains("No answer."));
    succeeded_plan_runs(&app, &ticket_id, &cookie, &csrf, 2).await;
    wait_for_scratch_removal(&git).await;
    snapshot_ticket_git(&git);
}

#[tokio::test]
async fn a_second_question_set_runs_before_the_plan() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf, _env) =
        common::bootstrap_and_login_with_auto_start_workers().await;
    let (ticket_id, git) = open_planned_repo(&app, &state, "plan_questioner", &cookie, &csrf).await;
    common::poll_ticket_until(
        &app,
        &ticket_id,
        &cookie,
        &csrf,
        "first question set",
        Duration::from_secs(20),
        |ticket| ticket["planQuestions"]["round"] == 1 && ticket["planQuestions"]["waiting"] == true,
    )
    .await;

    let sent = post_json(
        &app,
        &format!("/api/tickets/{ticket_id}/plan-answers"),
        serde_json::json!({ "answers": ["Postgres", "No"] }),
        &cookie,
        &csrf,
    )
    .await;
    assert_eq!(sent.status(), StatusCode::OK);

    let ticket = common::poll_ticket_until(
        &app,
        &ticket_id,
        &cookie,
        &csrf,
        "second question set",
        Duration::from_secs(20),
        |ticket| ticket["planQuestions"]["round"] == 2 && ticket["planQuestions"]["waiting"] == true,
    )
    .await;
    assert_eq!(ticket["hasPlan"], false);
    assert_eq!(
        ticket["planQuestions"]["questions"][0]["recommended"],
        "Postgres"
    );

    let pool = state.db.as_ref().expect("db");
    let planner: Id = sqlx::query_scalar("SELECT assignee_agent_id FROM tickets WHERE id = $1")
        .bind(Id::parse_str(&ticket_id).unwrap())
        .fetch_one(pool)
        .await
        .unwrap();
    sqlx::query("UPDATE agents SET preset_source = 'plan_writer' WHERE id = $1")
        .bind(planner)
        .execute(pool)
        .await
        .unwrap();
    let sent = post_json(
        &app,
        &format!("/api/tickets/{ticket_id}/plan-answers"),
        serde_json::json!({ "answers": ["Postgres", "No"] }),
        &cookie,
        &csrf,
    )
    .await;
    assert_eq!(sent.status(), StatusCode::OK);

    common::poll_ticket_until(
        &app,
        &ticket_id,
        &cookie,
        &csrf,
        "plan after two question sets",
        Duration::from_secs(20),
        |ticket| ticket["hasPlan"] == true && ticket["planQuestions"]["waiting"] == false,
    )
    .await;
    let thread = comments(&app, &ticket_id, &cookie, &csrf).await;
    assert_eq!(
        thread
            .iter()
            .filter(|note| note["intent"] == "clarification_request")
            .count(),
        2
    );
    let plan = succeeded_plan_runs(&app, &ticket_id, &cookie, &csrf, 3).await;
    assert_eq!(plan.len(), 3);
    wait_for_scratch_removal(&git).await;
    snapshot_ticket_git(&git);
}

#[tokio::test]
async fn question_rounds_stop_at_three_and_need_a_recommended_answer() {
    use coppice_server::copy::plan::{
        PLAN_QUESTIONS_ALREADY_ASKED, PLAN_QUESTIONS_NEED_RECOMMENDED, PLAN_QUESTIONS_STILL_WAITING,
        PLAN_QUESTIONS_TOO_MANY,
    };
    use coppice_server::providers::PlanQuestion;
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf) = common::bootstrap_and_login_with_state().await;
    let board_id = common::create_test_board(&app, &cookie, &csrf).await;
    let ticket_id = common::create_unplanned_ticket(&app, &board_id, &cookie, &csrf).await;
    let ticket = Id::parse_str(&ticket_id).unwrap();
    let pool = state.db.as_ref().expect("db");
    let planning = PlanningService::new(pool);
    let question = |text: &str| PlanQuestion {
        question: text.into(),
        choices: Vec::new(),
        recommended: Some("Yes".into()),
    };

    let four: Vec<PlanQuestion> = ["a", "b", "c", "d"].iter().map(|q| question(q)).collect();
    let err = planning
        .record_questions(ticket, None, None, &four)
        .await
        .unwrap_err();
    assert_eq!(err.to_string(), PLAN_QUESTIONS_TOO_MANY);

    assert!(planning.can_ask_questions(ticket).await.unwrap());
    planning
        .record_questions(ticket, None, None, &[question("Which?")])
        .await
        .unwrap();
    assert!(!planning.can_ask_questions(ticket).await.unwrap());
    let err = planning
        .record_questions(ticket, None, None, &[question("Again?")])
        .await
        .unwrap_err();
    assert_eq!(err.to_string(), PLAN_QUESTIONS_STILL_WAITING);
    let state = planning.questions(ticket).await.unwrap().unwrap();
    assert!(state.waiting);
    assert_eq!(state.round, 1);
    assert_eq!(state.questions[0].question, "Which?");
    assert_eq!(state.questions[0].recommended.as_deref(), Some("Yes"));

    let missing = planning
        .record_questions(
            ticket,
            None,
            None,
            &[PlanQuestion {
                question: "No suggestion".into(),
                choices: Vec::new(),
                recommended: None,
            }],
        )
        .await
        .unwrap_err();
    assert_eq!(missing.to_string(), PLAN_QUESTIONS_NEED_RECOMMENDED);

    sqlx::query(
        "UPDATE ticket_plan_questions SET answers = $2::jsonb, answered_at = now() WHERE ticket_id = $1",
    )
    .bind(ticket)
    .bind(serde_json::json!(["Yes"]))
    .execute(pool)
    .await
    .unwrap();
    assert!(planning.can_ask_questions(ticket).await.unwrap());
    planning
        .record_questions(ticket, None, None, &[question("Second?")])
        .await
        .unwrap();
    sqlx::query(
        "UPDATE ticket_plan_questions SET answers = $2::jsonb, answered_at = now() WHERE ticket_id = $1 AND round = 2",
    )
    .bind(ticket)
    .bind(serde_json::json!(["Yes"]))
    .execute(pool)
    .await
    .unwrap();
    planning
        .record_questions(ticket, None, None, &[question("Third?")])
        .await
        .unwrap();
    sqlx::query(
        "UPDATE ticket_plan_questions SET answers = $2::jsonb, answered_at = now() WHERE ticket_id = $1 AND round = 3",
    )
    .bind(ticket)
    .bind(serde_json::json!(["Yes"]))
    .execute(pool)
    .await
    .unwrap();
    assert!(!planning.can_ask_questions(ticket).await.unwrap());
    let err = planning
        .record_questions(ticket, None, None, &[question("Fourth?")])
        .await
        .unwrap_err();
    assert_eq!(err.to_string(), PLAN_QUESTIONS_ALREADY_ASKED);
    let latest = planning.questions(ticket).await.unwrap().unwrap();
    assert_eq!(latest.round, 3);
    assert!(!latest.waiting);

    // Validation refuses four questions at submit time too.
    let four_json = serde_json::json!({
        "status": "done",
        "summary": "",
        "planQuestions": ["a", "b", "c", "d"]
    });
    let result: coppice_server::providers::AgentRunResult =
        serde_json::from_value(four_json).unwrap();
    let refused = coppice_server::services::result_contract::validate_for_profile(
        &result,
        coppice_server::domain::context_profile::ContextProfile::Full,
        "plan_ticket",
    );
    assert_eq!(refused.unwrap_err(), PLAN_QUESTIONS_TOO_MANY);
}

#[tokio::test]
async fn a_split_at_plan_review_then_verify_parent() {
    use coppice_server::copy::plan::{UMBRELLA_NO_WORK, VERIFY_NOT_READY};
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf, _env) =
        common::bootstrap_and_login_with_auto_start_workers().await;
    let (ticket_id, _git) = open_planned_repo(&app, &state, "plan_splitter", &cookie, &csrf).await;
    let pool = state.db.as_ref().expect("db");
    let parent = Id::parse_str(&ticket_id).unwrap();

    let ticket = common::poll_ticket_until(
        &app,
        &ticket_id,
        &cookie,
        &csrf,
        "plan with a split",
        Duration::from_secs(20),
        // The split is stored just after the plan.
        |ticket| {
            ticket["status"] == "plan_review"
                && ticket["hasPlan"] == true
                && !ticket["pendingSplitRecommendation"].is_null()
        },
    )
    .await;
    let pending = &ticket["pendingSplitRecommendation"];
    assert_eq!(pending["fromPlan"], true, "{ticket}");
    assert_eq!(pending["splits"].as_array().unwrap().len(), 2);

    // The split is approved only with the plan.
    let early = post_json(
        &app,
        &format!("/api/tickets/{ticket_id}/approve-splits"),
        serde_json::json!({}),
        &cookie,
        &csrf,
    )
    .await;
    assert_ne!(early.status(), StatusCode::OK);

    let approved = post_json(
        &app,
        &format!("/api/tickets/{ticket_id}/approve-plan"),
        serde_json::json!({}),
        &cookie,
        &csrf,
    )
    .await;
    assert_eq!(approved.status(), StatusCode::OK);

    let ticket = common::get_ticket(&app, &ticket_id, &cookie, &csrf).await;
    assert_eq!(ticket["status"], "in_progress");
    assert_eq!(ticket["splitParent"], true);
    assert_eq!(ticket["verifyAvailable"], false);
    assert!(ticket["pendingSplitRecommendation"].is_null());
    let children: Vec<(Id, String, String)> = sqlx::query_as(
        "SELECT id, title, status FROM tickets WHERE parent_ticket_id = $1 ORDER BY title",
    )
    .bind(parent)
    .fetch_all(pool)
    .await
    .unwrap();
    assert_eq!(children.len(), 2);
    // Order API sorts first by title and stays queued. Order store is child 1.
    assert_eq!(children[0].1, "Order API");
    assert_eq!(children[0].2, "backlog");
    assert_eq!(children[1].1, "Order store");
    assert_eq!(children[1].2, "ready");
    for (child_id, _, _) in &children {
        let child = common::get_ticket(&app, &child_id.to_string(), &cookie, &csrf).await;
        assert_eq!(child["planApproved"], true, "{child}");
    }
    let store = common::get_ticket(&app, &children[1].0.to_string(), &cookie, &csrf).await;
    assert_eq!(children[1].1, "Order store");
    assert_eq!(
        store["approvedPlan"]["steps"],
        serde_json::json!(["Add the orders table", "Write the repository"])
    );
    assert_eq!(
        store["approvedPlan"]["criteria"][0]["text"],
        "Orders persist across restarts"
    );
    // Only the planning run ran on the parent: no Tech Lead, no work.
    assert_eq!(runs(&app, &ticket_id, &cookie, &csrf).await.len(), 1);
    let work = post_json(
        &app,
        &format!("/api/tickets/{ticket_id}/run-agent"),
        serde_json::json!({}),
        &cookie,
        &csrf,
    )
    .await;
    assert_eq!(work.status(), StatusCode::BAD_REQUEST);
    assert_eq!(message(work).await, UMBRELLA_NO_WORK);

    let not_yet = post_json(
        &app,
        &format!("/api/tickets/{ticket_id}/verify-parent"),
        serde_json::json!({}),
        &cookie,
        &csrf,
    )
    .await;
    assert_eq!(not_yet.status(), StatusCode::BAD_REQUEST);
    assert_eq!(message(not_yet).await, VERIFY_NOT_READY);

    // Children Done and merged; one more child archived (excluded).
    for (child_id, _, _) in &children {
        sqlx::query("UPDATE tickets SET status = 'done' WHERE id = $1")
            .bind(child_id)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO ticket_human_reviews (ticket_id, head_sha, merged_sha, merged_at) VALUES ($1, 'abc1234', 'abc1234', now())",
        )
        .bind(child_id)
        .execute(pool)
        .await
        .unwrap();
    }
    let dropped = Id::new();
    sqlx::query(
        r#"
        INSERT INTO tickets (id, board_id, title, description, status, parent_ticket_id, created_by, archived_at)
        SELECT $1, board_id, 'Order export', '', 'backlog', id, 'user', now() FROM tickets WHERE id = $2
        "#,
    )
    .bind(dropped)
    .bind(parent)
    .execute(pool)
    .await
    .unwrap();
    let ticket = common::get_ticket(&app, &ticket_id, &cookie, &csrf).await;
    assert_eq!(ticket["verifyAvailable"], true);

    // A reopened child hides the button again.
    sqlx::query("UPDATE tickets SET status = 'in_progress' WHERE id = $1")
        .bind(children[0].0)
        .execute(pool)
        .await
        .unwrap();
    let ticket = common::get_ticket(&app, &ticket_id, &cookie, &csrf).await;
    assert_eq!(ticket["verifyAvailable"], false);
    sqlx::query("UPDATE tickets SET status = 'done' WHERE id = $1")
        .bind(children[0].0)
        .execute(pool)
        .await
        .unwrap();

    let verifier =
        common::seed_custom_agent(pool, "Backend Engineer", "Verifier", "mock").await;
    sqlx::query("UPDATE agents SET preset_source = 'verifier' WHERE id = $1")
        .bind(Id::parse_str(&verifier).unwrap())
        .execute(pool)
        .await
        .unwrap();
    let started = post_json(
        &app,
        &format!("/api/tickets/{ticket_id}/verify-parent"),
        serde_json::json!({ "agentId": verifier }),
        &cookie,
        &csrf,
    )
    .await;
    assert_eq!(started.status(), StatusCode::OK);

    let ticket = common::poll_ticket_until(
        &app,
        &ticket_id,
        &cookie,
        &csrf,
        "verified parent in Human Review",
        Duration::from_secs(20),
        |ticket| ticket["status"] == "wait_for_final_review",
    )
    .await;
    let criteria = ticket["approvedPlan"]["criteria"]
        .as_array()
        .expect("criteria");
    assert_eq!(criteria[0]["status"], "met");
    assert_eq!(criteria[1]["status"], "not_met");
    let thread = comments(&app, &ticket_id, &cookie, &csrf).await;
    let verification = thread
        .iter()
        .find(|note| {
            note["body"]
                .as_str()
                .is_some_and(|b| b.starts_with("**Verification**"))
        })
        .expect("verification comment");
    let body = verification["body"].as_str().unwrap();
    assert!(
        body.contains("**Met:** Orders persist across restarts"),
        "{body}"
    );
    assert!(body.contains("Excluded (archived): Order export"), "{body}");

    let accepted = post_json(
        &app,
        &format!("/api/tickets/{ticket_id}/final-approve"),
        serde_json::json!({}),
        &cookie,
        &csrf,
    )
    .await;
    assert_eq!(accepted.status(), StatusCode::OK);
    assert_eq!(common::json_body(accepted).await["status"], "done");
}

#[tokio::test]
async fn asking_for_changes_drops_the_split_proposed_with_the_plan() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf) = common::bootstrap_and_login_with_state().await;
    let board_id = common::create_test_board(&app, &cookie, &csrf).await;
    let pm_id = common::create_agent_with_preset_key(&app, "pm", "PM", &cookie, &csrf).await;
    let pm = Id::parse_str(&pm_id).unwrap();
    let ticket_id = common::create_unplanned_ticket(&app, &board_id, &cookie, &csrf).await;
    common::assign_agent_to_ticket(&app, &ticket_id, &pm_id, &cookie, &csrf).await;
    let pool = state.db.as_ref().expect("db");
    post_plan(&app, &ticket_id, pm, pool, &cookie, &csrf).await;
    let ticket = coppice_server::services::ticket_service::TicketService::new(pool)
        .get(Id::parse_str(&ticket_id).unwrap())
        .await
        .unwrap();
    let spec = |title: &str| coppice_server::domain::workflow::SplitTicketSpec {
        title: title.into(),
        description: "d".into(),
        acceptance_criteria: None,
        assign_to: None,
        steps: Vec::new(),
        depends_on: None,
    };
    coppice_server::services::split_service::SplitService::new(pool, &state.config.workflow)
        .propose_from_plan(&ticket.ticket, &[spec("A"), spec("B")], pm)
        .await
        .unwrap();
    let before = common::get_ticket(&app, &ticket_id, &cookie, &csrf).await;
    assert_eq!(before["pendingSplitRecommendation"]["fromPlan"], true);

    ask_for_changes(&app, &ticket_id, "Keep it one ticket.", &cookie, &csrf).await;
    let after = common::get_ticket(&app, &ticket_id, &cookie, &csrf).await;
    assert!(after["pendingSplitRecommendation"].is_null(), "{after}");
}

async fn plan_count(pool: &sqlx::PgPool, ticket_id: Id) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM ticket_plans WHERE ticket_id = $1")
        .bind(ticket_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn intent_count(pool: &sqlx::PgPool, ticket_id: Id, intent: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM ticket_comments WHERE ticket_id = $1 AND intent = $2")
        .bind(ticket_id)
        .bind(intent)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn plans_and_change_requests_stay_off_the_comment_thread() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf) = common::bootstrap_and_login_with_state().await;
    let board_id = common::create_test_board(&app, &cookie, &csrf).await;
    let pm_id = common::create_agent_with_preset_key(&app, "pm", "PM", &cookie, &csrf).await;
    let pm = Id::parse_str(&pm_id).unwrap();
    let ticket_id = common::create_unplanned_ticket(&app, &board_id, &cookie, &csrf).await;
    let ticket = Id::parse_str(&ticket_id).unwrap();
    common::assign_agent_to_ticket(&app, &ticket_id, &pm_id, &cookie, &csrf).await;
    let pool = state.db.as_ref().expect("db");
    let planning = PlanningService::new(pool);

    post_plan(&app, &ticket_id, pm, pool, &cookie, &csrf).await;
    let first = common::get_ticket(&app, &ticket_id, &cookie, &csrf).await;
    assert_eq!(first["pendingPlan"]["revision"], 1);
    assert_eq!(
        first["pendingPlan"]["changeRequests"],
        serde_json::json!([])
    );
    assert_eq!(plan_count(pool, ticket).await, 1);
    assert_eq!(intent_count(pool, ticket, "plan").await, 0);

    ask_for_changes(&app, &ticket_id, "Use Postgres.", &cookie, &csrf).await;
    let asked = common::get_ticket(&app, &ticket_id, &cookie, &csrf).await;
    assert_eq!(
        asked["pendingPlan"]["changeRequests"],
        serde_json::json!(["Use Postgres."])
    );
    assert_eq!(intent_count(pool, ticket, "review_feedback").await, 0);
    finish_latest_plan_run(pool, ticket).await;
    let context = planning
        .revision_context(ticket)
        .await
        .unwrap()
        .expect("revision context");
    assert!(context.previous_plan.contains("Ship the parser first."));
    assert_eq!(context.requests, vec!["Use Postgres.".to_string()]);

    planning
        .insert_plan(
            ticket,
            pm,
            "## Plan\n\n### Approach\nPostgres.\n",
            None,
            false,
            false,
        )
        .await
        .unwrap();
    planning.bind_latest_plan(ticket).await.unwrap();
    ask_for_changes(&app, &ticket_id, "Split the API change.", &cookie, &csrf).await;
    finish_latest_plan_run(pool, ticket).await;
    let both = planning
        .revision_context(ticket)
        .await
        .unwrap()
        .expect("both requests");
    assert_eq!(
        both.requests,
        vec![
            "Use Postgres.".to_string(),
            "Split the API change.".to_string()
        ]
    );

    planning
        .insert_plan(
            ticket,
            pm,
            "## Plan\n\n### Approach\nSplit store and API.\n",
            None,
            false,
            false,
        )
        .await
        .unwrap();
    planning.bind_latest_plan(ticket).await.unwrap();
    let approve = app
        .clone()
        .oneshot(common::json_request(
            "POST",
            &format!("/api/tickets/{ticket_id}/approve-plan"),
            "",
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(approve.status(), StatusCode::OK);
    let approved = common::get_ticket(&app, &ticket_id, &cookie, &csrf).await;
    assert_eq!(approved["status"], "ready");
    assert!(approved.get("pendingPlan").is_none());
    assert!(approved["description"]
        .as_str()
        .unwrap()
        .contains("## Approved plan\n\n### Approach"));
    assert_eq!(plan_count(pool, ticket).await, 3);
    assert_eq!(intent_count(pool, ticket, "plan").await, 0);
    assert_eq!(intent_count(pool, ticket, "review_feedback").await, 0);
    let thread = comments(&app, &ticket_id, &cookie, &csrf).await;
    assert!(thread.iter().all(|note| note["intent"] != "plan"));
    assert!(thread.iter().any(|note| note["body"] == PLAN_APPROVED_NOTE));
    assert!(!thread.iter().any(|note| note["body"]
        .as_str()
        .is_some_and(|body| body.contains("### Approach"))));

    let run_id: Id = sqlx::query_scalar(
        "SELECT id FROM agent_runs WHERE ticket_id = $1 ORDER BY created_at DESC LIMIT 1",
    )
    .bind(ticket)
    .fetch_one(pool)
    .await
    .unwrap();
    let scope = coppice_server::mcp::token::RunToolScope {
        token_id: Id::new(),
        run_id,
        agent_id: pm,
        ticket_id: Some(ticket),
        chat_session_id: None,
        board_id: Some(Id::parse_str(&board_id).unwrap()),
        profile: coppice_server::domain::context_profile::ContextProfile::Full,
        job_type: "plan_ticket".into(),
        compaction_ticket_ids: vec![],
        plugin_ids: vec![],
    };
    let ctx = coppice_server::mcp::tools::ToolCtx {
        state: state.as_ref(),
        pool,
        scope: &scope,
    };
    let listed = coppice_server::mcp::tools::tickets::call_ticket_comments(
        &ctx,
        serde_json::json!({ "ticketId": ticket_id }),
    )
    .await
    .expect("ticket_comments");
    let bodies = listed["comments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|comment| comment["body"].as_str().unwrap_or_default().to_string())
        .collect::<Vec<_>>();
    assert!(
        bodies.iter().all(|body| !body.contains("### Approach")),
        "{bodies:?}"
    );
}

#[tokio::test]
async fn a_second_ask_after_a_failed_revision_appends_on_that_revision() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf) = common::bootstrap_and_login_with_state().await;
    let board_id = common::create_test_board(&app, &cookie, &csrf).await;
    let pm_id = common::create_agent_with_preset_key(&app, "pm", "PM", &cookie, &csrf).await;
    let pm = Id::parse_str(&pm_id).unwrap();
    let ticket_id = common::create_unplanned_ticket(&app, &board_id, &cookie, &csrf).await;
    let ticket = Id::parse_str(&ticket_id).unwrap();
    common::assign_agent_to_ticket(&app, &ticket_id, &pm_id, &cookie, &csrf).await;
    let pool = state.db.as_ref().expect("db");
    post_plan(&app, &ticket_id, pm, pool, &cookie, &csrf).await;

    ask_for_changes(&app, &ticket_id, "Use Postgres.", &cookie, &csrf).await;
    sqlx::query(
        "UPDATE agent_runs SET status = 'failed', ended_at = now() WHERE ticket_id = $1 AND status IN ('queued', 'running')",
    )
    .bind(ticket)
    .execute(pool)
    .await
    .unwrap();
    ask_for_changes(&app, &ticket_id, "And keep the public API.", &cookie, &csrf).await;

    let (revision, change_request): (i32, String) = sqlx::query_as(
        "SELECT revision, change_request FROM ticket_plans WHERE ticket_id = $1 ORDER BY revision DESC LIMIT 1",
    )
    .bind(ticket)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(revision, 1);
    assert_eq!(change_request, "Use Postgres.\n\nAnd keep the public API.");
    assert_eq!(plan_count(pool, ticket).await, 1);
    let context = PlanningService::new(pool)
        .revision_context(ticket)
        .await
        .unwrap()
        .expect("appended requests");
    assert_eq!(
        context.requests,
        vec!["Use Postgres.\n\nAnd keep the public API.".to_string()]
    );
    let shown = common::get_ticket(&app, &ticket_id, &cookie, &csrf).await;
    assert_eq!(
        shown["pendingPlan"]["changeRequests"],
        serde_json::json!(["Use Postgres.\n\nAnd keep the public API."])
    );
}

async fn queued_plan_run(pool: &sqlx::PgPool, ticket_id: Id) -> (Id, Id) {
    sqlx::query_as(
        r#"
        SELECT id, agent_id FROM agent_runs
        WHERE ticket_id = $1 AND job_type = 'plan_ticket' AND status IN ('queued', 'running')
        ORDER BY created_at DESC LIMIT 1
        "#,
    )
    .bind(ticket_id)
    .fetch_one(pool)
    .await
    .expect("plan run")
}

#[tokio::test]
async fn approve_is_refused_while_a_plan_run_is_active() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf) = common::bootstrap_and_login_with_state().await;
    let board_id = common::create_test_board(&app, &cookie, &csrf).await;
    let pm_id = common::create_agent_with_preset_key(&app, "pm", "PM", &cookie, &csrf).await;
    let pm = Id::parse_str(&pm_id).unwrap();
    let ticket_id = common::create_unplanned_ticket(&app, &board_id, &cookie, &csrf).await;
    let ticket = Id::parse_str(&ticket_id).unwrap();
    let pool = state.db.as_ref().expect("db");
    post_plan(&app, &ticket_id, pm, pool, &cookie, &csrf).await;
    ask_for_changes(&app, &ticket_id, "Use Postgres.", &cookie, &csrf).await;

    let approve = post_json(
        &app,
        &format!("/api/tickets/{ticket_id}/approve-plan"),
        serde_json::json!({}),
        &cookie,
        &csrf,
    )
    .await;
    assert_eq!(approve.status(), StatusCode::BAD_REQUEST);
    assert_eq!(message(approve).await, PLAN_ALREADY_RUNNING);
    let approved: Option<Id> =
        sqlx::query_scalar("SELECT approved_plan_id FROM tickets WHERE id = $1")
            .bind(ticket)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(approved, None);
}

#[tokio::test]
async fn inserted_plan_records_the_selected_design() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf) = common::bootstrap_and_login_with_state().await;
    let board_id = common::create_test_board(&app, &cookie, &csrf).await;
    let pm_id = common::create_agent_with_preset_key(&app, "pm", "PM", &cookie, &csrf).await;
    let pm = Id::parse_str(&pm_id).unwrap();
    let ticket_id = common::create_unplanned_ticket(&app, &board_id, &cookie, &csrf).await;
    let ticket = Id::parse_str(&ticket_id).unwrap();
    let pool = state.db.as_ref().expect("db");
    let planning = PlanningService::new(pool);
    post_plan(&app, &ticket_id, pm, pool, &cookie, &csrf).await;
    ask_for_changes(&app, &ticket_id, "Show me options.", &cookie, &csrf).await;
    let (run_id, agent_id) = queued_plan_run(pool, ticket).await;

    let svc = DesignService::new(pool, PathBuf::from(&state.config.storage.artifacts_dir));
    let created = svc
        .create(
            "Home",
            DesignKind::Ui,
            CreateScope {
                ticket_id: Some(ticket),
                chat_session_id: None,
                run_id,
                agent_id,
            },
        )
        .await
        .expect("create");
    for entry in ["a/index.html", "b/index.html"] {
        svc.write(
            created.id,
            run_id,
            entry,
            b"<!doctype html><title>x</title>",
        )
        .await
        .expect("write");
    }
    let options = ["a", "b"]
        .map(|id| DesignOption {
            id: id.into(),
            title: id.to_uppercase(),
            entry: format!("{id}/index.html"),
        ..Default::default()
        })
        .to_vec();
    svc.publish(created.id, run_id, options, "b", None)
        .await
        .expect("publish");

    planning
        .insert_plan(ticket, agent_id, CANONICAL_PLAN, Some(run_id), false, false)
        .await
        .expect("insert plan");
    let plan = planning.latest_plan(ticket).await.unwrap().expect("plan");
    assert_eq!(plan.design_set_id, Some(created.id));
    assert_eq!(plan.design_option_id.as_deref(), Some("b"));
    assert_eq!(
        plan.design_picks.get(&created.id.to_string()).and_then(|v| v.as_str()),
        Some("b")
    );
}

#[tokio::test]
async fn plan_revision_without_no_visible_change_keeps_the_design_link() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf) = common::bootstrap_and_login_with_state().await;
    let board_id = common::create_test_board(&app, &cookie, &csrf).await;
    let pm_id = common::create_agent_with_preset_key(&app, "pm", "PM", &cookie, &csrf).await;
    let pm = Id::parse_str(&pm_id).unwrap();
    let ticket_id = common::create_unplanned_ticket(&app, &board_id, &cookie, &csrf).await;
    let ticket = Id::parse_str(&ticket_id).unwrap();
    let pool = state.db.as_ref().expect("db");
    let planning = PlanningService::new(pool);
    post_plan(&app, &ticket_id, pm, pool, &cookie, &csrf).await;
    ask_for_changes(&app, &ticket_id, "Show me options.", &cookie, &csrf).await;
    let (run_id, agent_id) = queued_plan_run(pool, ticket).await;

    let svc = DesignService::new(pool, PathBuf::from(&state.config.storage.artifacts_dir));
    let created = svc
        .create(
            "Home",
            DesignKind::Ui,
            CreateScope {
                ticket_id: Some(ticket),
                chat_session_id: None,
                run_id,
                agent_id,
            },
        )
        .await
        .expect("create");
    for entry in ["a/index.html", "b/index.html"] {
        svc.write(
            created.id,
            run_id,
            entry,
            b"<!doctype html><title>x</title>",
        )
        .await
        .expect("write");
    }
    let options = ["a", "b"]
        .map(|id| DesignOption {
            id: id.into(),
            title: id.to_uppercase(),
            entry: format!("{id}/index.html"),
        ..Default::default()
        })
        .to_vec();
    svc.publish(created.id, run_id, options, "b", None)
        .await
        .expect("publish");
    planning
        .insert_plan(ticket, agent_id, CANONICAL_PLAN, Some(run_id), false, false)
        .await
        .expect("plan with design");

    planning
        .insert_plan(
            ticket,
            agent_id,
            "## Plan\n\n### Approach\nKeep the options.\n",
            None,
            false,
            false,
        )
        .await
        .expect("revision without the flag");
    let revised = planning
        .latest_plan(ticket)
        .await
        .unwrap()
        .expect("revised");
    assert_eq!(revised.design_set_id, Some(created.id));
    assert_eq!(revised.design_option_id.as_deref(), Some("b"));
    let still_live: bool =
        sqlx::query_scalar("SELECT retired_at IS NULL FROM design_sets WHERE id = $1")
            .bind(created.id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert!(still_live);
}

async fn approve_with(app: &axum::Router, ticket_id: &str, body: &str, cookie: &str, csrf: &str) {
    let res = app
        .clone()
        .oneshot(common::json_request(
            "POST",
            &format!("/api/tickets/{ticket_id}/approve-plan"),
            body,
            cookie,
            csrf,
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
}

async fn planned_ticket(
    state: &coppice_server::AppState,
    app: &axum::Router,
    cookie: &str,
    csrf: &str,
) -> String {
    let board_id = common::create_test_board(app, cookie, csrf).await;
    let pm_id = common::create_agent_with_preset_key(app, "pm", "PM", cookie, csrf).await;
    let ticket_id = common::create_unplanned_ticket(app, &board_id, cookie, csrf).await;
    let pool = state.db.as_ref().expect("db");
    post_plan(
        app,
        &ticket_id,
        Id::parse_str(&pm_id).unwrap(),
        pool,
        cookie,
        csrf,
    )
    .await;
    ticket_id
}

#[tokio::test]
async fn approve_plan_sets_skip_flag() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf) = common::bootstrap_and_login_with_state().await;
    let ticket_id = planned_ticket(&state, &app, &cookie, &csrf).await;
    assert_eq!(
        common::get_ticket(&app, &ticket_id, &cookie, &csrf).await["skipHumanReview"],
        false
    );
    approve_with(
        &app,
        &ticket_id,
        r#"{"skipHumanReview":true}"#,
        &cookie,
        &csrf,
    )
    .await;
    let approved = common::get_ticket(&app, &ticket_id, &cookie, &csrf).await;
    assert_eq!(approved["skipHumanReview"], true);
}

#[tokio::test]
async fn approve_plan_without_body_keeps_flag() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf) = common::bootstrap_and_login_with_state().await;
    let ticket_id = planned_ticket(&state, &app, &cookie, &csrf).await;
    let flagged = app
        .clone()
        .oneshot(common::json_request(
            "PATCH",
            &format!("/api/tickets/{ticket_id}"),
            r#"{"skipHumanReview":true}"#,
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(flagged.status(), StatusCode::OK);
    approve_with(&app, &ticket_id, "", &cookie, &csrf).await;
    let approved = common::get_ticket(&app, &ticket_id, &cookie, &csrf).await;
    assert_eq!(approved["status"], "ready");
    assert_eq!(approved["skipHumanReview"], true);
}

#[tokio::test]
async fn plan_records_suggestion() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf, _env) =
        common::bootstrap_and_login_with_auto_start_workers().await;
    let board_id = common::create_test_board(&app, &cookie, &csrf).await;
    let pm_id = common::create_agent_with_preset_key(&app, "pm", "PM", &cookie, &csrf).await;
    let pool = state.db.as_ref().expect("db");
    sqlx::query("UPDATE agents SET preset_source = 'plan_skip_suggester' WHERE id = $1")
        .bind(Id::parse_str(&pm_id).unwrap())
        .execute(pool)
        .await
        .expect("point planner at the suggesting fixture");
    let ticket_id = common::create_unplanned_ticket(&app, &board_id, &cookie, &csrf).await;
    common::assign_agent_to_ticket(&app, &ticket_id, &pm_id, &cookie, &csrf).await;
    let started = app
        .clone()
        .oneshot(common::json_request(
            "POST",
            &format!("/api/tickets/{ticket_id}/plan-runs"),
            "",
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(started.status(), StatusCode::OK);
    let ticket = common::poll_ticket_until(
        &app,
        &ticket_id,
        &cookie,
        &csrf,
        "plan review",
        Duration::from_secs(15),
        |ticket| ticket["status"] == "plan_review",
    )
    .await;
    assert_eq!(ticket["pendingPlan"]["suggestSkipHumanReview"], true);
    assert_eq!(ticket["skipHumanReview"], false);
}
