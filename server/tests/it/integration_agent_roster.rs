use crate::common;
use axum::http::StatusCode;
use coppice_server::domain::Id;
use coppice_server::services::agent_roster::{mock_primary, reconcile_agent_roster};
use tower::ServiceExt;

#[tokio::test]
async fn fresh_reconcile_seeds_eight_live_roster_agents() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf) = common::bootstrap_and_login_with_state().await;
    let res = app
        .clone()
        .oneshot(common::json_request(
            "GET",
            "/api/agents",
            "",
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body: serde_json::Value = common::json_body(res).await;
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 8);
    assert!(body["archived"].as_array().unwrap().is_empty());
    let keys: Vec<_> = items
        .iter()
        .map(|a| a["presetSource"].as_str().unwrap())
        .collect();
    assert_eq!(
        keys,
        vec![
            "pm",
            "tech_lead",
            "backend_engineer",
            "frontend_engineer",
            "qc",
            "research",
            "devops",
            "content_writer",
        ]
    );

    let pool = state.db.as_ref().unwrap();
    let index_exists: bool = sqlx::query_scalar(
        r#"
        SELECT EXISTS(
            SELECT 1 FROM pg_indexes
            WHERE indexname = 'agents_live_preset_source_uidx'
        )
        "#,
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert!(index_exists);
}

#[tokio::test]
async fn reconcile_archives_duplicates_and_remaps_live_refs() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf) = common::bootstrap_and_login_with_state().await;
    let pool = state.db.as_ref().unwrap();

    let pm = common::create_agent_with_preset_key(&app, "pm", "PM Keep", &cookie, &csrf).await;
    let board_id = common::create_test_board(&app, &cookie, &csrf).await;

    // Upgrade path: migration 092 does not create the unique index, so an
    // existing DB can still hold duplicate live preset_source rows until
    // reconcile archives losers. Drop any index left by the prior bootstrap
    // reconcile so we can insert that migrate-shaped state.
    sqlx::query("DROP INDEX IF EXISTS agents_live_preset_source_uidx")
        .execute(pool)
        .await
        .unwrap();

    // Duplicate PM (loser) + custom agent + reviewer (maps to tech_lead).
    let dup_pm = Id::new();
    let custom = Id::new();
    let reviewer = Id::new();
    sqlx::query(
        r#"
        INSERT INTO agents (
            id, name, role, responsibilities, system_prompt, connector, enabled, preset_source
        ) VALUES
          ($1, 'PM Dup', 'PM', '{}', 'p', 'mock', true, 'pm'),
          ($2, 'Custom', 'Ops', '{}', 'p', 'mock', true, NULL),
          ($3, 'Reviewer', 'Reviewer', '{}', 'p', 'mock', true, 'reviewer')
        "#,
    )
    .bind(dup_pm)
    .bind(custom)
    .bind(reviewer)
    .execute(pool)
    .await
    .unwrap();

    // Prefer the named PM as keeper via newer activity.
    sqlx::query("UPDATE agents SET updated_at = now() - interval '1 day' WHERE id = $1")
        .bind(dup_pm)
        .execute(pool)
        .await
        .unwrap();

    let ticket_id = Id::new();
    sqlx::query(
        r#"
        INSERT INTO tickets (id, board_id, title, status, created_by, assignee_agent_id)
        VALUES ($1, $2, 'Open', 'in_progress', 'test', $3)
        "#,
    )
    .bind(ticket_id)
    .bind(Id::parse_str(&board_id).unwrap())
    .bind(custom)
    .execute(pool)
    .await
    .unwrap();

    let templates = {
        let dir = coppice_server::agent_templates::templates_dir_from(None);
        coppice_server::agent_templates::load(&dir).unwrap()
    };
    reconcile_agent_roster(pool, &templates, &mock_primary())
        .await
        .expect("reconcile with duplicate live presets");

    let index_exists: bool = sqlx::query_scalar(
        r#"
        SELECT EXISTS(
            SELECT 1 FROM pg_indexes
            WHERE indexname = 'agents_live_preset_source_uidx'
        )
        "#,
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert!(
        index_exists,
        "reconcile must create agents_live_preset_source_uidx after dedupe"
    );

    let live: i64 = sqlx::query_scalar("SELECT count(*) FROM agents WHERE archived_at IS NULL")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(live, 8);

    let archived: i64 =
        sqlx::query_scalar("SELECT count(*) FROM agents WHERE archived_at IS NOT NULL")
            .fetch_one(pool)
            .await
            .unwrap();
    assert!(archived >= 2);

    let assignee: Id =
        sqlx::query_scalar("SELECT assignee_agent_id FROM tickets WHERE id = $1")
            .bind(ticket_id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_ne!(assignee, custom);
    let archived_custom: Option<time::OffsetDateTime> =
        sqlx::query_scalar("SELECT archived_at FROM agents WHERE id = $1")
            .bind(custom)
            .fetch_one(pool)
            .await
            .unwrap();
    assert!(archived_custom.is_some());

    let kept_pm: Option<time::OffsetDateTime> =
        sqlx::query_scalar("SELECT archived_at FROM agents WHERE id = $1")
            .bind(Id::parse_str(&pm).unwrap())
            .fetch_one(pool)
            .await
            .unwrap();
    assert!(kept_pm.is_none());

    // Idempotent second pass (index already present).
    reconcile_agent_roster(pool, &templates, &mock_primary())
        .await
        .expect("second reconcile");
    let live2: i64 = sqlx::query_scalar("SELECT count(*) FROM agents WHERE archived_at IS NULL")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(live2, 8);
}

#[tokio::test]
async fn stage_owner_never_picks_archived_tech_lead_or_qc() {
    use coppice_server::domain::substatus::TicketStatus;
    use coppice_server::domain::workflow::{stage_owner_for, BoardAgentInfo};
    use coppice_server::services::agent_service::AgentService;

    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf) = common::bootstrap_and_login_with_state().await;
    let pool = state.db.as_ref().unwrap();

    let live_tl =
        common::create_agent_with_preset_key(&app, "tech_lead", "Live TL", &cookie, &csrf).await;
    let live_qc = common::create_agent_with_preset_key(&app, "qc", "Live QC", &cookie, &csrf).await;
    let live_tl_id = Id::parse_str(&live_tl).unwrap();
    let live_qc_id = Id::parse_str(&live_qc).unwrap();

    // Older archived duplicates that would win on created_at if list_agents leaked them.
    let archived_tl = Id::new();
    let archived_qc = Id::new();
    sqlx::query(
        r#"
        INSERT INTO agents (
            id, name, role, responsibilities, system_prompt, connector, enabled,
            preset_source, created_at, archived_at
        ) VALUES
          ($1, 'Old TL', 'Technical Lead', '{}', 'p', 'mock', true, NULL,
           now() - interval '10 days', now() - interval '1 day'),
          ($2, 'Old QC', 'QC', '{}', 'p', 'mock', true, NULL,
           now() - interval '10 days', now() - interval '1 day')
        "#,
    )
    .bind(archived_tl)
    .bind(archived_qc)
    .execute(pool)
    .await
    .unwrap();

    let agents = AgentService::new(pool).list_agents().await.unwrap();
    assert!(agents.iter().all(|a| a.id != archived_tl && a.id != archived_qc));

    let board: Vec<BoardAgentInfo> = agents
        .iter()
        .filter(|a| a.enabled)
        .map(|a| BoardAgentInfo {
            key: a.preset_source.clone().unwrap_or_default(),
            id: a.id,
            role: a.role.clone(),
            created_at: a.created_at,
        })
        .collect();

    let review_owner = stage_owner_for(TicketStatus::InReview, &board, None).unwrap();
    assert_eq!(review_owner.id, live_tl_id);
    let qa_owner = stage_owner_for(TicketStatus::InQa, &board, None).unwrap();
    assert_eq!(qa_owner.id, live_qc_id);
}

#[tokio::test]
async fn api_refuses_patch_on_archived_agent() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf) = common::bootstrap_and_login_with_state().await;
    let pool = state.db.as_ref().unwrap();

    let archived = Id::new();
    sqlx::query(
        r#"
        INSERT INTO agents (
            id, name, role, responsibilities, system_prompt, connector, enabled, archived_at
        ) VALUES ($1, 'Archived', 'Ops', '{}', 'p', 'mock', false, now())
        "#,
    )
    .bind(archived)
    .execute(pool)
    .await
    .unwrap();

    let list = app
        .clone()
        .oneshot(common::json_request(
            "GET",
            "/api/agents",
            "",
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(list.status(), StatusCode::OK);
    let body: serde_json::Value = common::json_body(list).await;
    assert!(body["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|a| a["id"].as_str() != Some(&archived.to_string())));
    assert!(body["archived"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a["id"].as_str() == Some(&archived.to_string())));

    let patch = app
        .clone()
        .oneshot(common::json_request(
            "PATCH",
            &format!("/api/agents/{archived}"),
            r#"{"name":"Nope"}"#,
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(patch.status(), StatusCode::FORBIDDEN);
}
