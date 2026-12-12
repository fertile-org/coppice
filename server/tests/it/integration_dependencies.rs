use crate::common;

use axum::http::StatusCode;
use coppice_server::domain::Id;
use coppice_server::domain::workflow::{PendingSplitRecommendation, SplitTicketSpec};
use coppice_server::services::dependency_service::DependencyService;
use coppice_server::services::planning_service::PlanningService;
use coppice_server::services::run_service::{RunError, RunService, StartRunOptions};
use coppice_server::services::ticket_service::TicketService;
use http_body_util::BodyExt;
use tower::ServiceExt;

async fn message(res: axum::response::Response) -> String {
    let body: serde_json::Value = common::json_body(res).await;
    body["message"].as_str().unwrap_or_default().to_string()
}

async fn add_dep(
    app: &axum::Router,
    ticket_id: &str,
    depends_on: &str,
    cookie: &str,
    csrf: &str,
) -> axum::response::Response {
    app.clone()
        .oneshot(common::json_request(
            "POST",
            &format!("/api/tickets/{ticket_id}/dependencies"),
            &format!(r#"{{"dependsOnTicketId":"{depends_on}"}}"#),
            cookie,
            csrf,
        ))
        .await
        .unwrap()
}

#[tokio::test]
async fn dependency_crud_and_validation_errors() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (app, cookie, csrf) = common::bootstrap_and_login().await;
    let board_a = common::create_test_board(&app, &cookie, &csrf).await;
    let board_b_res = app
        .clone()
        .oneshot(common::json_request(
            "POST",
            "/api/boards",
            r#"{"name":"Other Board"}"#,
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(board_b_res.status(), StatusCode::CREATED);
    let board_b = common::json_body(board_b_res).await["id"]
        .as_str()
        .unwrap()
        .to_string();
    let a = common::create_test_ticket(&app, &board_a, &cookie, &csrf).await;
    let b = common::create_test_ticket(&app, &board_a, &cookie, &csrf).await;
    let other = common::create_test_ticket(&app, &board_b, &cookie, &csrf).await;

    let self_link = add_dep(&app, &a, &a, &cookie, &csrf).await;
    assert_eq!(self_link.status(), StatusCode::BAD_REQUEST);
    assert!(message(self_link).await.contains("itself"));

    let cross = add_dep(&app, &a, &other, &cookie, &csrf).await;
    assert_eq!(cross.status(), StatusCode::BAD_REQUEST);
    assert!(message(cross).await.contains("same board"));

    let ok = add_dep(&app, &a, &b, &cookie, &csrf).await;
    assert_eq!(ok.status(), StatusCode::NO_CONTENT);

    let cycle = add_dep(&app, &b, &a, &cookie, &csrf).await;
    assert_eq!(cycle.status(), StatusCode::BAD_REQUEST);
    assert!(message(cycle).await.contains("cycle"));

    let listed = app
        .clone()
        .oneshot(common::json_request(
            "GET",
            &format!("/api/tickets/{a}/dependencies"),
            "",
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(listed.status(), StatusCode::OK);
    let deps: serde_json::Value = common::json_body(listed).await;
    assert_eq!(deps.as_array().unwrap().len(), 1);
    assert_eq!(deps[0]["id"], b);
    assert_eq!(deps[0]["met"], false);

    let ticket = common::get_ticket(&app, &a, &cookie, &csrf).await;
    assert_eq!(ticket["waitingOn"].as_array().unwrap().len(), 1);
    assert_eq!(ticket["waitingOn"][0]["id"], b);

    let removed = app
        .clone()
        .oneshot(common::json_request(
            "DELETE",
            &format!("/api/tickets/{a}/dependencies/{b}"),
            "",
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(removed.status(), StatusCode::NO_CONTENT);
    let cleared = common::get_ticket(&app, &a, &cookie, &csrf).await;
    assert!(cleared.get("waitingOn").is_none() || cleared["waitingOn"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn status_write_blocks_ready_unless_forced() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (app, cookie, csrf) = common::bootstrap_and_login().await;
    let board_id = common::create_test_board(&app, &cookie, &csrf).await;
    let waiter = common::create_test_ticket(&app, &board_id, &cookie, &csrf).await;
    let blocker = common::create_test_ticket(&app, &board_id, &cookie, &csrf).await;
    assert_eq!(
        add_dep(&app, &waiter, &blocker, &cookie, &csrf)
            .await
            .status(),
        StatusCode::NO_CONTENT
    );

    let plan_review = app
        .clone()
        .oneshot(common::json_request(
            "PATCH",
            &format!("/api/tickets/{waiter}/status"),
            r#"{"status":"plan_review"}"#,
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    // Plan Review from Backlog without a plan may be refused by workflow — either
    // way Ready+ must be blocked for unmet deps.
    let _ = plan_review;

    let blocked = app
        .clone()
        .oneshot(common::json_request(
            "PATCH",
            &format!("/api/tickets/{waiter}/status"),
            r#"{"status":"ready"}"#,
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(blocked.status(), StatusCode::BAD_REQUEST);
    let msg = message(blocked).await;
    assert!(msg.contains("waiting on"), "{msg}");

    let forced = app
        .clone()
        .oneshot(common::json_request(
            "PATCH",
            &format!("/api/tickets/{waiter}/status"),
            r#"{"status":"ready","force":true}"#,
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(forced.status(), StatusCode::OK);
    let ticket = common::get_ticket(&app, &waiter, &cookie, &csrf).await;
    assert_eq!(ticket["status"], "ready");

    let comments = app
        .clone()
        .oneshot(common::json_request(
            "GET",
            &format!("/api/tickets/{waiter}/comments"),
            "",
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    let comments: serde_json::Value = common::json_body(comments).await;
    assert!(
        comments.as_array().unwrap().iter().any(|c| {
            c["intent"] == "system_event"
                && c["body"]
                    .as_str()
                    .unwrap_or_default()
                    .contains("Forced past unmet dependencies")
        }),
        "{comments}"
    );
}

#[tokio::test]
async fn run_start_blocks_unless_forced() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (app, cookie, csrf, _env) = common::bootstrap_and_login_with_workers("done").await;
    let board_id = common::create_test_board(&app, &cookie, &csrf).await;
    let (_git_dir, local_path) = common::create_temp_git_checkout();
    let repo_id =
        common::register_test_repo(&app, &local_path.display().to_string(), &cookie, &csrf).await;
    let agent_id = common::create_test_agent_from_preset(&app, "Worker", &cookie, &csrf).await;

    let waiter = common::create_test_ticket(&app, &board_id, &cookie, &csrf).await;
    let blocker = common::create_test_ticket(&app, &board_id, &cookie, &csrf).await;
    common::set_ticket_repo(&app, &waiter, &repo_id, &cookie, &csrf).await;
    common::assign_agent_to_ticket(&app, &waiter, &agent_id, &cookie, &csrf).await;
    assert_eq!(
        add_dep(&app, &waiter, &blocker, &cookie, &csrf)
            .await
            .status(),
        StatusCode::NO_CONTENT
    );

    let blocked = app
        .clone()
        .oneshot(common::json_request(
            "POST",
            &format!("/api/tickets/{waiter}/run-agent"),
            "",
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(blocked.status(), StatusCode::BAD_REQUEST);
    let body = blocked.into_body().collect().await.unwrap().to_bytes();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let msg = json["message"].as_str().unwrap_or_default();
    assert!(msg.contains("waiting on"), "{msg}");

    let forced = app
        .clone()
        .oneshot(common::json_request(
            "POST",
            &format!("/api/tickets/{waiter}/run-agent"),
            r#"{"force":true}"#,
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(forced.status(), StatusCode::CREATED);

    let comments = app
        .clone()
        .oneshot(common::json_request(
            "GET",
            &format!("/api/tickets/{waiter}/comments"),
            "",
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    let comments: serde_json::Value = common::json_body(comments).await;
    assert!(comments.as_array().unwrap().iter().any(|c| {
        c["intent"] == "system_event"
            && c["body"]
                .as_str()
                .unwrap_or_default()
                .contains("Forced past unmet dependencies")
    }));
}

#[tokio::test]
async fn plan_approve_and_tech_lead_start_respect_guard() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf, _env) =
        common::bootstrap_and_login_with_auto_start_workers().await;
    let pool = state.db.as_ref().expect("db");
    let board_id = common::create_test_board(&app, &cookie, &csrf).await;
    let (_git_dir, local_path) = common::create_temp_git_checkout();
    let repo_id =
        common::register_test_repo(&app, &local_path.display().to_string(), &cookie, &csrf).await;
    let tech_lead_id =
        common::create_agent_with_preset_key(&app, "tech_lead", "Tech Lead", &cookie, &csrf).await;

    let waiter = common::create_unplanned_ticket(&app, &board_id, &cookie, &csrf).await;
    let blocker = common::create_test_ticket(&app, &board_id, &cookie, &csrf).await;
    common::set_ticket_repo(&app, &waiter, &repo_id, &cookie, &csrf).await;
    common::skip_planning(&app, &waiter, &cookie, &csrf).await;
    assert_eq!(
        add_dep(&app, &waiter, &blocker, &cookie, &csrf)
            .await
            .status(),
        StatusCode::NO_CONTENT
    );

    // Status path used by plan approve → Ready.
    let waiter_id = Id::parse_str(&waiter).expect("id");
    let err = match TicketService::new(pool)
        .update_status(
            waiter_id,
            coppice_server::domain::substatus::TicketStatus::Ready,
            None,
            None,
        )
        .await
    {
        Ok(_) => panic!("ready should be blocked"),
        Err(err) => err,
    };
    assert!(
        err.to_string().contains("waiting on"),
        "{err}"
    );

    // Force Ready the way a human Force-start would, then tech-lead work start
    // must still refuse without force.
    TicketService::new(pool)
        .update_status_with_force(
            waiter_id,
            coppice_server::domain::substatus::TicketStatus::Ready,
            None,
            None,
            true,
        )
        .await
        .expect("forced ready");

    let start_err = RunService::new(pool)
        .start_run_for_agent(
            waiter_id,
            Id::parse_str(&tech_lead_id).expect("lead"),
            "work_on_ticket",
            StartRunOptions::default(),
        )
        .await
        .expect_err("tech lead blocked");
    match start_err {
        RunError::Validation(msg) => assert!(msg.contains("waiting on"), "{msg}"),
        other => panic!("unexpected {other:?}"),
    }

    RunService::new(pool)
        .start_run_for_agent(
            waiter_id,
            Id::parse_str(&tech_lead_id).expect("lead"),
            "work_on_ticket",
            StartRunOptions {
                force: true,
                ..Default::default()
            },
        )
        .await
        .expect("forced tech lead start");
}

#[tokio::test]
async fn waiting_on_empties_after_no_repo_done_and_repo_merge() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf) = common::bootstrap_and_login_with_state().await;
    let pool = state.db.as_ref().expect("db");
    let board_id = common::create_test_board(&app, &cookie, &csrf).await;
    let waiter = common::create_test_ticket(&app, &board_id, &cookie, &csrf).await;
    let no_repo_blocker = common::create_test_ticket(&app, &board_id, &cookie, &csrf).await;
    assert_eq!(
        add_dep(&app, &waiter, &no_repo_blocker, &cookie, &csrf)
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    let ticket = common::get_ticket(&app, &waiter, &cookie, &csrf).await;
    assert_eq!(ticket["waitingOn"].as_array().unwrap().len(), 1);

    let blocker_id = Id::parse_str(&no_repo_blocker).expect("id");
    // No-repo tickets become met at Done (direct SQL: skip workflow gates).
    sqlx::query("UPDATE tickets SET status = 'done' WHERE id = $1")
        .bind(blocker_id)
        .execute(pool)
        .await
        .expect("done");
    let cleared = common::get_ticket(&app, &waiter, &cookie, &csrf).await;
    assert!(
        cleared.get("waitingOn").is_none()
            || cleared["waitingOn"].as_array().unwrap().is_empty()
    );

    let (_git_dir, local_path) = common::create_temp_git_checkout();
    let repo_id =
        common::register_test_repo(&app, &local_path.display().to_string(), &cookie, &csrf).await;
    let repo_blocker = common::create_test_ticket(&app, &board_id, &cookie, &csrf).await;
    common::set_ticket_repo(&app, &repo_blocker, &repo_id, &cookie, &csrf).await;
    assert_eq!(
        add_dep(&app, &waiter, &repo_blocker, &cookie, &csrf)
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        common::get_ticket(&app, &waiter, &cookie, &csrf).await["waitingOn"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let repo_blocker_id = Id::parse_str(&repo_blocker).expect("id");
    sqlx::query(
        "INSERT INTO ticket_human_reviews (ticket_id, head_sha, merged_sha, merged_at) VALUES ($1, 'abc', 'abc', now())",
    )
    .bind(repo_blocker_id)
    .execute(pool)
    .await
    .expect("merge");
    assert!(DependencyService::new(pool)
        .waiting_on(Id::parse_str(&waiter).expect("id"))
        .await
        .expect("waiting")
        .is_empty());
    let after_merge = common::get_ticket(&app, &waiter, &cookie, &csrf).await;
    assert!(
        after_merge.get("waitingOn").is_none()
            || after_merge["waitingOn"].as_array().unwrap().is_empty()
    );
}

#[tokio::test]
async fn approve_waiting_ticket_returns_400_without_stamping_or_splitting() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf) = common::bootstrap_and_login_with_state().await;
    let pool = state.db.as_ref().expect("db");
    let board_id = common::create_test_board(&app, &cookie, &csrf).await;
    let pm_id = common::create_agent_with_preset_key(&app, "pm", "PM", &cookie, &csrf).await;
    let pm = Id::parse_str(&pm_id).expect("pm");
    let waiter = common::create_unplanned_ticket(&app, &board_id, &cookie, &csrf).await;
    let blocker = common::create_test_ticket(&app, &board_id, &cookie, &csrf).await;
    let waiter_id = Id::parse_str(&waiter).expect("id");

    let plan = "## Plan\n\n### Approach\nShip it.\n\n### Steps\n- [ ] One\n";
    let planning = PlanningService::new(pool);
    planning
        .insert_plan(waiter_id, pm, plan, None, false, false)
        .await
        .expect("insert plan");
    planning
        .bind_latest_plan(waiter_id)
        .await
        .expect("bind plan");
    let moved = app
        .clone()
        .oneshot(common::json_request(
            "PATCH",
            &format!("/api/tickets/{waiter}/status"),
            r#"{"status":"plan_review"}"#,
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(moved.status(), StatusCode::OK);

    TicketService::new(pool)
        .set_pending_split_recommendation(
            waiter_id,
            PendingSplitRecommendation {
                recommended_by_agent_id: pm,
                recommended_at: "2026-01-01T00:00:00Z".into(),
                splits: vec![SplitTicketSpec {
                    title: "Child".into(),
                    description: "Must not be created".into(),
                    acceptance_criteria: None,
                    assign_to: None,
                    steps: Vec::new(),
                    depends_on: None,
                }],
                from_plan: true,
            },
        )
        .await
        .expect("pending split");

    assert_eq!(
        add_dep(&app, &waiter, &blocker, &cookie, &csrf)
            .await
            .status(),
        StatusCode::NO_CONTENT
    );

    let approve = app
        .clone()
        .oneshot(common::json_request(
            "POST",
            &format!("/api/tickets/{waiter}/approve-plan"),
            "",
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(approve.status(), StatusCode::BAD_REQUEST);
    let msg = message(approve).await;
    assert!(msg.contains("waiting on"), "{msg}");

    let ticket = common::get_ticket(&app, &waiter, &cookie, &csrf).await;
    assert_eq!(ticket["status"], "plan_review");
    assert!(
        ticket.get("approvedPlan").is_none() || ticket["approvedPlan"].is_null(),
        "{ticket}"
    );
    let approved_id: Option<Id> =
        sqlx::query_scalar("SELECT approved_plan_id FROM tickets WHERE id = $1")
            .bind(waiter_id)
            .fetch_one(pool)
            .await
            .expect("approved_plan_id");
    assert!(approved_id.is_none(), "plan must not be stamped");

    let child_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM tickets WHERE parent_ticket_id = $1")
            .bind(waiter_id)
            .fetch_one(pool)
            .await
            .expect("children");
    assert_eq!(child_count, 0, "split children must not be created");
}
