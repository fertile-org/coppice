use crate::common;

use coppice_server::domain::context_profile::ContextProfile;
use coppice_server::domain::Id;
use coppice_server::mcp::token::RunToolScope;
use coppice_server::mcp::tools::tickets::call_ticket_search;
use coppice_server::mcp::tools::{ToolCtx, ToolError};
use coppice_server::AppState;
use serde_json::{json, Value};
use sqlx::{PgPool, Row};
use std::time::Instant;

async fn search(state: &AppState, pool: &PgPool, board_id: Id, args: Value) -> Value {
    let scope = scope(board_id);
    let ctx = ToolCtx {
        state,
        pool,
        scope: &scope,
    };
    call_ticket_search(&ctx, args).await.expect("ticket_search")
}

fn scope(board_id: Id) -> RunToolScope {
    RunToolScope {
        token_id: Id::new(),
        run_id: Id::new(),
        agent_id: Id::new(),
        ticket_id: None,
        chat_session_id: None,
        board_id: Some(board_id),
        profile: ContextProfile::HumanAgent,
        job_type: "work_on_ticket".into(),
        compaction_ticket_ids: vec![],
        plugin_ids: vec![],
    }
}

fn hit<'a>(out: &'a Value, id: &str) -> &'a Value {
    out["tickets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|ticket| ticket["id"] == id)
        .unwrap_or_else(|| panic!("missing {id} in {out}"))
}

fn assert_match(out: &Value, id: &str, matched_in: &str, needle: &str) {
    let row = hit(out, id);
    assert_eq!(row["matchedIn"], matched_in, "{row}");
    let snippet = row["snippet"].as_str().unwrap_or("");
    assert!(
        snippet.to_lowercase().contains(&needle.to_lowercase()),
        "{row}"
    );
}

async fn add_comment(pool: &PgPool, ticket_id: &str, body: &str, intent: &str) {
    sqlx::query(
        r#"
        INSERT INTO ticket_comments (id, ticket_id, author_type, body, intent)
        VALUES ($1, $2, 'human', $3, $4)
        "#,
    )
    .bind(Id::new())
    .bind(ticket_id)
    .bind(body)
    .bind(intent)
    .execute(pool)
    .await
    .unwrap();
}

async fn explain(pool: &PgPool, sql: &str) -> String {
    let rows = sqlx::query(sql).fetch_all(pool).await.unwrap();
    rows.iter()
        .map(|row| row.get::<String, _>("QUERY PLAN"))
        .collect::<Vec<_>>()
        .join("\n")
}

async fn add_plan(pool: &PgPool, ticket_id: &str, revision: i32, body: &str) {
    sqlx::query(
        r#"
        INSERT INTO ticket_plans (id, ticket_id, revision, body, content_version)
        VALUES ($1, $2, $3, $4, 1)
        "#,
    )
    .bind(Id::new())
    .bind(ticket_id)
    .bind(revision)
    .bind(body)
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn ticket_search_matches_plans_comments_and_run_summaries() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf) = common::bootstrap_and_login_with_state().await;
    let pool = state.db.clone().expect("db");
    let board = common::create_test_board(&app, &cookie, &csrf).await;
    let board_id = Id::parse_str(&board).unwrap();

    let plan_ticket = common::create_test_ticket(&app, &board, &cookie, &csrf).await;
    add_plan(
        &pool,
        &plan_ticket,
        1,
        "Ship the quillplanxenon gateway before Friday.",
    )
    .await;

    let old_plan = common::create_test_ticket(&app, &board, &cookie, &csrf).await;
    add_plan(
        &pool,
        &old_plan,
        1,
        "Keep quilloldrevxenon in the first revision.",
    )
    .await;
    add_plan(&pool, &old_plan, 2, "Later revision dropped that note.").await;

    let review = common::create_test_ticket(&app, &board, &cookie, &csrf).await;
    add_comment(
        &pool,
        &review,
        "Reviewer flagged quillreviewxenon in the diff.",
        "review_feedback",
    )
    .await;

    let progress = common::create_test_ticket(&app, &board, &cookie, &csrf).await;
    add_comment(
        &pool,
        &progress,
        "Still working on quillprogressxenon.",
        "progress_update",
    )
    .await;

    let done_comment = common::create_test_ticket(&app, &board, &cookie, &csrf).await;
    add_comment(
        &pool,
        &done_comment,
        "Finished quilldonexenon and opened the PR.",
        "implementation_done",
    )
    .await;

    let blocked = common::create_test_ticket(&app, &board, &cookie, &csrf).await;
    add_comment(&pool, &blocked, "Stopped on quillblockedxenon.", "blocked").await;

    let system = common::create_test_ticket(&app, &board, &cookie, &csrf).await;
    add_comment(
        &pool,
        &system,
        "System recorded quillsystemxenon.",
        "system_event",
    )
    .await;

    let change_request = common::create_test_ticket(&app, &board, &cookie, &csrf).await;
    sqlx::query(
        r#"
        INSERT INTO ticket_plans (
            id, ticket_id, revision, body, content_version, change_request
        )
        VALUES ($1, $2, 1, 'Ordinary plan body', 1, 'Please mention quillchangexenon')
        "#,
    )
    .bind(Id::new())
    .bind(&change_request)
    .execute(&pool)
    .await
    .unwrap();

    let titled = common::create_test_ticket(&app, &board, &cookie, &csrf).await;
    sqlx::query("UPDATE tickets SET title = $2 WHERE id = $1")
        .bind(&titled)
        .bind("quilltitlexenon retries")
        .execute(&pool)
        .await
        .unwrap();
    add_comment(
        &pool,
        &titled,
        "Also says quilltitlexenon.",
        "progress_update",
    )
    .await;
    add_plan(&pool, &titled, 1, "Plan also says quilltitlexenon.").await;

    let described = common::create_test_ticket(&app, &board, &cookie, &csrf).await;
    sqlx::query("UPDATE tickets SET description = $2 WHERE id = $1")
        .bind(&described)
        .bind("The body is quilldescxenon only here.")
        .execute(&pool)
        .await
        .unwrap();
    add_comment(
        &pool,
        &described,
        "Comment repeats quilldescxenon.",
        "progress_update",
    )
    .await;

    let done_ticket = common::create_test_ticket(&app, &board, &cookie, &csrf).await;
    sqlx::query("UPDATE tickets SET status = 'done', title = $2, updated_at = '2099-01-01T00:00:00Z' WHERE id = $1")
        .bind(&done_ticket)
        .bind("quilldoneticketxenon")
        .execute(&pool)
        .await
        .unwrap();

    let archived = common::create_test_ticket(&app, &board, &cookie, &csrf).await;
    sqlx::query("UPDATE tickets SET archived_at = now(), title = $2 WHERE id = $1")
        .bind(&archived)
        .bind("quillarchivedxenon")
        .execute(&pool)
        .await
        .unwrap();

    let plans = search(&state, &pool, board_id, json!({"query": "quillplanxenon"})).await;
    assert_eq!(plans["tickets"].as_array().unwrap().len(), 1, "{plans}");
    assert_match(&plans, &plan_ticket, "plan", "quillplanxenon");

    let old = search(
        &state,
        &pool,
        board_id,
        json!({"query": "quilloldrevxenon"}),
    )
    .await;
    assert_match(&old, &old_plan, "plan", "quilloldrevxenon");

    let reviews = search(
        &state,
        &pool,
        board_id,
        json!({"query": "quillreviewxenon"}),
    )
    .await;
    assert_match(&reviews, &review, "comment", "quillreviewxenon");

    let updates = search(
        &state,
        &pool,
        board_id,
        json!({"query": "quillprogressxenon"}),
    )
    .await;
    assert_match(&updates, &progress, "comment", "quillprogressxenon");

    let summaries = search(&state, &pool, board_id, json!({"query": "quilldonexenon"})).await;
    assert_match(&summaries, &done_comment, "run_summary", "quilldonexenon");

    let blocks = search(
        &state,
        &pool,
        board_id,
        json!({"query": "quillblockedxenon"}),
    )
    .await;
    assert_match(&blocks, &blocked, "run_summary", "quillblockedxenon");

    let systems = search(
        &state,
        &pool,
        board_id,
        json!({"query": "quillsystemxenon"}),
    )
    .await;
    assert!(
        systems["tickets"].as_array().unwrap().is_empty(),
        "{systems}"
    );

    let requests = search(
        &state,
        &pool,
        board_id,
        json!({"query": "quillchangexenon"}),
    )
    .await;
    assert!(
        requests["tickets"].as_array().unwrap().is_empty(),
        "{requests}"
    );

    let titles = search(&state, &pool, board_id, json!({"query": "quilltitlexenon"})).await;
    assert_eq!(hit(&titles, &titled)["matchedIn"], "title");
    assert_eq!(hit(&titles, &titled)["snippet"], "quilltitlexenon retries");

    let descriptions = search(&state, &pool, board_id, json!({"query": "quilldescxenon"})).await;
    assert_eq!(hit(&descriptions, &described)["matchedIn"], "description");
    assert_eq!(
        hit(&descriptions, &described)["snippet"],
        "The body is quilldescxenon only here."
    );

    let done = search(
        &state,
        &pool,
        board_id,
        json!({"query": "quilldoneticketxenon"}),
    )
    .await;
    assert_eq!(hit(&done, &done_ticket)["matchedIn"], "title");

    let hidden = search(
        &state,
        &pool,
        board_id,
        json!({"query": "quillarchivedxenon"}),
    )
    .await;
    assert!(hidden["tickets"].as_array().unwrap().is_empty(), "{hidden}");
    let shown = search(
        &state,
        &pool,
        board_id,
        json!({"query": "quillarchivedxenon", "includeArchived": true}),
    )
    .await;
    assert_eq!(hit(&shown, &archived)["matchedIn"], "title");

    let listed = search(&state, &pool, board_id, json!({})).await;
    let listed_tickets = listed["tickets"].as_array().unwrap();
    assert_eq!(listed_tickets[0]["id"], done_ticket);
    assert!(listed_tickets[0]["matchedIn"].is_null());
    assert!(listed_tickets[0]["snippet"].is_null());
    assert!(listed_tickets.iter().all(|ticket| ticket["id"] != archived));

    let wildcard = search(&state, &pool, board_id, json!({"query": "%"})).await;
    assert!(
        wildcard["tickets"].as_array().unwrap().is_empty(),
        "{wildcard}"
    );

    let scope = scope(board_id);
    let ctx = ToolCtx {
        state: &state,
        pool: &pool,
        scope: &scope,
    };
    let err = call_ticket_search(&ctx, json!({"includeArchived": "yes"}))
        .await
        .expect_err("bad flag");
    assert!(matches!(err, ToolError::InvalidArgs(_)));
    assert!(err.message().contains("includeArchived"));
}

#[tokio::test]
async fn ticket_search_uses_the_comment_gin_index() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf) = common::bootstrap_and_login_with_state().await;
    let pool = state.db.clone().expect("db");
    let board = common::create_test_board(&app, &cookie, &csrf).await;
    let board_id = Id::parse_str(&board).unwrap();
    let ticket = common::create_test_ticket(&app, &board, &cookie, &csrf).await;

    sqlx::query(
        r#"
        INSERT INTO ticket_comments (id, ticket_id, author_type, body, intent)
        SELECT gen_random_uuid()::text, $1, 'human',
               -- Long bodies: at 10k short rows the planner seq-scans, because a
               -- rare term's default selectivity makes the GIN index look no cheaper.
               'noise comment ' || n || ' ' || repeat('alpha beta gamma delta ', 40),
               'progress_update'
        FROM generate_series(1, 10000) AS n
        "#,
    )
    .bind(&ticket)
    .execute(&pool)
    .await
    .unwrap();
    add_comment(
        &pool,
        &ticket,
        "The needle is quillbulkxenon among the noise.",
        "progress_update",
    )
    .await;
    sqlx::query("ANALYZE ticket_comments")
        .execute(&pool)
        .await
        .unwrap();

    let plan = explain(
        &pool,
        r#"
        EXPLAIN (FORMAT TEXT)
        SELECT c.id
        FROM ticket_comments c
        WHERE c.intent <> 'system_event'
          AND c.search_vector @@ (
              to_tsquery('simple'::regconfig, 'quillbulkxenon')
              || to_tsquery('english'::regconfig, 'quillbulkxenon')
          )
        "#,
    )
    .await;
    println!("EXPLAIN 10k comments:\n{plan}");
    assert!(
        plan.contains("ticket_comments_search_idx"),
        "expected the GIN index in the plan:\n{plan}"
    );

    let started = Instant::now();
    let found = search(&state, &pool, board_id, json!({"query": "quillbulkxenon"})).await;
    let elapsed = started.elapsed();
    println!("ticket_search over 10k comments: {elapsed:?}");
    assert_match(&found, &ticket, "comment", "quillbulkxenon");
}
