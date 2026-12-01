use coppice_server::domain::Id;
use crate::common;

use axum::http::StatusCode;
use tower::ServiceExt;
#[tokio::test]
async fn list_presets_has_ten_entries() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (app, cookie, csrf) = common::bootstrap_and_login().await;

    let res = app
        .clone()
        .oneshot(common::json_request(
            "GET",
            "/api/agent-presets",
            "",
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let body: serde_json::Value = common::json_body(res).await;
    assert_eq!(body["items"].as_array().unwrap().len(), 10);
    let first = &body["items"][0];
    let template = first["systemPromptTemplate"].as_str().unwrap();
    assert!(
        template.contains("# Operating posture"),
        "expected composed operating posture, got: {template}"
    );
    assert!(
        template.contains("Hard never (without explicit human approval)"),
        "expected hard-never list in composed template, got: {template}"
    );
}

#[tokio::test]
async fn create_agent_from_preset() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (app, cookie, csrf) = common::bootstrap_and_login().await;

    let presets_res = app
        .clone()
        .oneshot(common::json_request(
            "GET",
            "/api/agent-presets",
            "",
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(presets_res.status(), StatusCode::OK);

    let presets: serde_json::Value = common::json_body(presets_res).await;
    let preset = &presets["items"][0];
    let preset_id = preset["id"].as_str().unwrap();
    let preset_role = preset["role"].as_str().unwrap();

    let create_res = app
        .clone()
        .oneshot(common::json_request(
            "POST",
            "/api/agents",
            &format!(r#"{{"name":"PM Bot","presetId":"{preset_id}"}}"#),
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(create_res.status(), StatusCode::CREATED);

    let agent: serde_json::Value = common::json_body(create_res).await;
    assert_eq!(agent["role"].as_str().unwrap(), preset_role);
    assert_eq!(
        agent["presetSource"].as_str().unwrap(),
        preset["key"].as_str().unwrap()
    );
    assert_eq!(agent["name"].as_str().unwrap(), "PM Bot");
    let template = preset["systemPromptTemplate"].as_str().unwrap();
    assert_eq!(agent["systemPrompt"].as_str().unwrap(), template);
    assert_eq!(agent["connector"].as_str().unwrap(), "mock");
}

#[tokio::test]
async fn create_agent_from_preset_honors_connector_and_model() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (app, cookie, csrf) = common::bootstrap_and_login().await;

    let presets_res = app
        .clone()
        .oneshot(common::json_request(
            "GET",
            "/api/agent-presets",
            "",
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    let presets: serde_json::Value = common::json_body(presets_res).await;
    let preset_id = presets["items"][0]["id"].as_str().unwrap();

    let create_res = app
        .clone()
        .oneshot(common::json_request(
            "POST",
            "/api/agents",
            &format!(
                r#"{{"name":"OpenCode PM","presetId":"{preset_id}","connector":"opencode","modelProvider":"anthropic","model":"claude-sonnet-4-20250514"}}"#
            ),
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(create_res.status(), StatusCode::CREATED);

    let agent: serde_json::Value = common::json_body(create_res).await;
    assert_eq!(agent["connector"].as_str().unwrap(), "opencode");
    assert_eq!(agent["modelProvider"].as_str().unwrap(), "anthropic");
    assert_eq!(agent["model"].as_str().unwrap(), "claude-sonnet-4-20250514");
}

#[tokio::test]
async fn agent_with_unknown_provider_gets_missing_config_health() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf) = common::bootstrap_and_login_with_state().await;

    let create_res = app
        .clone()
        .oneshot(common::json_request(
            "POST",
            "/api/agents",
            r#"{"name":"OpenCode Bot","role":"Developer","systemPrompt":"You are a developer","connector":"opencode"}"#,
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(create_res.status(), StatusCode::CREATED);
    let created: serde_json::Value = common::json_body(create_res).await;
    assert_eq!(created["connectorTurnedOn"]["displayName"], "OpenCode");
    assert!(state
        .connectors
        .registry()
        .has(coppice_connectors::OPENCODE));

    let off = app
        .clone()
        .oneshot(common::json_request(
            "PATCH",
            "/api/tools/connectors/opencode",
            r#"{"enabled":false}"#,
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(off.status(), StatusCode::OK);
    assert!(!state
        .connectors
        .registry()
        .has(coppice_connectors::OPENCODE));

    coppice_server::workers::health_worker::run_health_pass_once(&state).await;

    let list_res = app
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
    assert_eq!(list_res.status(), StatusCode::OK);

    let body: serde_json::Value = common::json_body(list_res).await;
    let agents = body["items"].as_array().unwrap();
    assert_eq!(agents.len(), 1);
    let agent = &agents[0];
    assert_eq!(agent["connector"].as_str().unwrap(), "opencode");
    assert_eq!(agent["health"].as_str().unwrap(), "missing_config");
    assert!(agent["healthDetail"]
        .as_str()
        .unwrap()
        .contains("turned off"));
}

#[tokio::test]
async fn list_agents_orders_by_role_and_stays_stable_after_edit() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    let (state, app, cookie, csrf) = common::bootstrap_and_login_with_state().await;
    let pool = state.db.as_ref().unwrap();

    let qc = common::create_agent_with_preset_key(&app, "qc", "QC One", &cookie, &csrf).await;
    let pm = common::create_agent_with_preset_key(&app, "pm", "PM One", &cookie, &csrf).await;
    let be_first =
        common::create_agent_with_preset_key(&app, "backend_engineer", "BE First", &cookie, &csrf)
            .await;
    let tech_lead =
        common::create_agent_with_preset_key(&app, "tech_lead", "TL One", &cookie, &csrf).await;
    let be_second =
        common::create_agent_with_preset_key(&app, "backend_engineer", "BE Second", &cookie, &csrf)
            .await;
    let fe =
        common::create_agent_with_preset_key(&app, "frontend_engineer", "FE One", &cookie, &csrf)
            .await;
    let custom = app
        .clone()
        .oneshot(common::json_request(
            "POST",
            "/api/agents",
            r#"{"name":"Ops Bot","role":"Ops","systemPrompt":"You run ops.","connector":"mock"}"#,
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(custom.status(), StatusCode::CREATED);
    let custom = common::json_body(custom).await;
    let custom_id = custom["id"].as_str().unwrap().to_string();

    // Same created_at for everything, so only the sort keys decide the order.
    // The two backend engineers differ by one second to pin creation order.
    let base = "2026-01-01T00:00:00Z";
    for id in [&qc, &pm, &tech_lead, &fe, &custom_id, &be_first] {
        sqlx::query("UPDATE agents SET created_at = $2::timestamptz WHERE id = $1")
            .bind(Id::parse_str(id).unwrap())
            .bind(base)
            .execute(pool)
            .await
            .unwrap();
    }
    sqlx::query("UPDATE agents SET created_at = $2::timestamptz WHERE id = $1")
        .bind(Id::parse_str(&be_second).unwrap())
        .bind("2026-01-01T00:00:01Z")
        .execute(pool)
        .await
        .unwrap();

    let list_ids = |body: serde_json::Value| -> Vec<String> {
        body["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["id"].as_str().unwrap().to_string())
            .collect()
    };
    let fetch = || {
        let app = app.clone();
        let cookie = cookie.clone();
        let csrf = csrf.clone();
        async move {
            let res = app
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
            common::json_body(res).await
        }
    };

    let expected = vec![
        pm.clone(),
        tech_lead.clone(),
        be_first.clone(),
        be_second.clone(),
        fe.clone(),
        qc.clone(),
        custom_id.clone(),
    ];
    let before = list_ids(fetch().await);
    assert_eq!(before, expected);

    let patched = app
        .clone()
        .oneshot(common::json_request(
            "PATCH",
            &format!("/api/agents/{pm}"),
            r#"{"name":"PM Renamed"}"#,
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(patched.status(), StatusCode::OK);

    let after = list_ids(fetch().await);
    assert_eq!(after, before);
}

#[tokio::test]
async fn list_connectors_returns_mock() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (app, cookie, csrf) = common::bootstrap_and_login().await;

    let res = app
        .clone()
        .oneshot(common::json_request(
            "GET",
            "/api/connectors",
            "",
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body: serde_json::Value = common::json_body(res).await;
    let ids: Vec<_> = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap())
        .collect();
    assert!(ids.contains(&"mock"));
    // Connectors that are off are listed too, so the picker can say why.
    for descriptor in coppice_connectors::all() {
        assert!(ids.contains(&descriptor.id), "missing {}", descriptor.id);
    }
    assert!(body["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|item| item["enabled"].is_boolean()));
    // A connector Coppice cannot read has no coverage; Claude Code has one.
    let coverage = |id: &str| {
        body["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["id"] == id)
            .map(|i| i["usageCoverage"].clone())
            .unwrap()
    };
    assert_eq!(coverage("claude-code")["subagents"], "totalOnly");
    assert_eq!(coverage("cursor")["granularity"], "runTotalOnly");
    assert_eq!(coverage("cursor")["fields"]["reasoning"], false);
    assert_eq!(coverage("codex")["granularity"], "turn");
    assert_eq!(coverage("codex")["model"], "none");
    assert_eq!(coverage("codex")["subagents"], "none");
    assert_eq!(coverage("codex")["fields"]["reasoning"], true);
    assert_eq!(coverage("opencode")["granularity"], "turn");
    assert_eq!(coverage("opencode")["contextWindow"], "withSize");
    assert_eq!(coverage("opencode")["model"], "none");
    assert_eq!(coverage("opencode")["subagents"], "none");
    assert_eq!(coverage("opencode")["fields"]["cacheWrite"], false);
    // Other ACP connectors stay untracked until they get a reader.
    assert!(coverage("copilot").is_null());
    assert!(coverage("kilo-code").is_null());
}

#[tokio::test]
async fn list_connectors_returns_console_and_caps() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (app, cookie, csrf) = common::bootstrap_and_login().await;

    let res = app
        .clone()
        .oneshot(common::json_request(
            "GET",
            "/api/connectors",
            "",
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body: serde_json::Value = common::json_body(res).await;
    let mock = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == "mock")
        .expect("mock connector listed")
        .clone();
    let descriptor = coppice_connectors::get("mock").unwrap();
    assert_eq!(
        mock,
        serde_json::json!({
            "id": "mock",
            "displayName": descriptor.display_name,
            "console": "plain",
            "caps": { "readOnlyTools": true, "chatResume": true, "thinkingLevel": false },
            "usageCoverage": {
                "granularity": "request",
                "model": "perRequest",
                "fields": {
                    "input": true, "cacheRead": true, "cacheWrite": true,
                    "output": true, "reasoning": true
                },
                "subagents": "breakdown",
                "contextWindow": "withSize"
            },
            "enabled": true,
            "readiness": "ready",
            "docsUrl": descriptor.install.docs_url
        })
    );
}

#[tokio::test]
async fn list_connectors_mock_model_providers_and_models() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (app, cookie, csrf) = common::bootstrap_and_login().await;

    let res = app
        .clone()
        .oneshot(common::json_request(
            "GET",
            "/api/connectors/mock/model-providers",
            "",
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body: serde_json::Value = common::json_body(res).await;
    assert_eq!(body, serde_json::json!({ "items": [] }));

    for path in [
        "/api/connectors/mock/model-providers/x/models",
        "/api/connectors/cursor/model-providers",
        "/api/connectors/cursor/model-providers/cursor/models",
    ] {
        let res = app
            .clone()
            .oneshot(common::json_request("GET", path, "", &cookie, &csrf))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NOT_FOUND, "{path}");
    }
}

#[tokio::test]
async fn deleting_agent_with_knowledge_provenance_returns_conflict_and_preserves_revision() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    let (state, app, cookie, csrf) = common::bootstrap_and_login_with_state().await;
    let board_id = common::create_test_board(&app, &cookie, &csrf).await;
    let agent_id = common::create_agent_with_preset_key(
        &app,
        "backend_engineer",
        "Provenance Agent",
        &cookie,
        &csrf,
    )
    .await;
    let create = app
        .clone()
        .oneshot(common::json_request(
            "POST",
            "/api/knowledge",
            &serde_json::json!({
                "scope": "agent",
                "boardId": board_id,
                "agentId": agent_id,
                "knowledgeType": "test_command",
                "title": "Agent-specific command",
                "content": "Preserve this immutable provenance after deletion is refused.",
                "sourceType": "human_note",
                "confidence": "high"
            })
            .to_string(),
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(create.status(), StatusCode::CREATED);
    let knowledge = common::json_body(create).await;
    let item_id = knowledge["id"].as_str().unwrap();
    let revision_id = Id::parse_str(knowledge["revisionId"].as_str().unwrap()).unwrap();

    let deleted = app
        .clone()
        .oneshot(common::json_request(
            "DELETE",
            &format!("/api/agents/{agent_id}"),
            "",
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(deleted.status(), StatusCode::CONFLICT);

    let knowledge = app
        .clone()
        .oneshot(common::json_request(
            "GET",
            &format!("/api/knowledge/{item_id}"),
            "",
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(knowledge.status(), StatusCode::OK);
    let revision_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM knowledge_revisions WHERE id = $1")
            .bind(revision_id)
            .fetch_one(state.db.as_ref().unwrap())
            .await
            .unwrap();
    assert_eq!(revision_count, 1);
}

#[tokio::test]
async fn deleting_agent_with_run_sourced_knowledge_keeps_provenance_without_the_run() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    let (state, app, cookie, csrf) = common::bootstrap_and_login_with_state().await;
    let board_id = common::create_test_board(&app, &cookie, &csrf).await;
    let ticket_id = common::create_test_ticket(&app, &board_id, &cookie, &csrf).await;
    let agent_id = common::create_agent_with_preset_key(
        &app,
        "backend_engineer",
        "Run Provenance Agent",
        &cookie,
        &csrf,
    )
    .await;
    let run_id = Id::new();
    sqlx::query(
        r#"
        INSERT INTO agent_runs (id, ticket_id, agent_id, job_type, status, sandbox_profile_id)
        VALUES ($1, $2, $3, 'implementation', 'succeeded', 'permissive')
        "#,
    )
    .bind(run_id)
    .bind(Id::parse_str(&ticket_id).unwrap())
    .bind(Id::parse_str(&agent_id).unwrap())
    .execute(state.db.as_ref().unwrap())
    .await
    .unwrap();

    let comment = app
        .clone()
        .oneshot(common::json_request(
            "POST",
            &format!("/api/tickets/{ticket_id}/comments"),
            r#"{"body":"This comment and review must remain attributable."}"#,
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(comment.status(), StatusCode::CREATED);
    let comment = common::json_body(comment).await;
    let comment_id = comment["id"].as_str().unwrap();

    let mut knowledge_ids = Vec::new();
    for source_type in ["comment", "review"] {
        let create = app
            .clone()
            .oneshot(common::json_request(
                "POST",
                "/api/knowledge",
                &serde_json::json!({
                    "scope": "board",
                    "boardId": board_id,
                    "knowledgeType": "review_feedback",
                    "title": format!("Preserved {source_type} provenance"),
                    "content": "Keep the exact source comment and originating run.",
                    "sourceType": source_type,
                    "sourceId": comment_id,
                    "sourceRunId": run_id,
                    "confidence": "high"
                })
                .to_string(),
                &cookie,
                &csrf,
            ))
            .await
            .unwrap();
        assert_eq!(create.status(), StatusCode::CREATED);
        let knowledge = common::json_body(create).await;
        assert_eq!(knowledge["sourceType"], source_type);
        assert_eq!(knowledge["sourceId"], comment_id);
        assert_eq!(knowledge["sourceRunId"], run_id.to_string());
        knowledge_ids.push(knowledge["id"].as_str().unwrap().to_string());
    }

    let deleted = app
        .clone()
        .oneshot(common::json_request(
            "DELETE",
            &format!("/api/agents/{agent_id}"),
            "",
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    // Knowledge provenance no longer pins the agent's runs.
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);

    for item_id in knowledge_ids {
        let knowledge = app
            .clone()
            .oneshot(common::json_request(
                "GET",
                &format!("/api/knowledge/{item_id}"),
                "",
                &cookie,
                &csrf,
            ))
            .await
            .unwrap();
        assert_eq!(knowledge.status(), StatusCode::OK);
        let knowledge = common::json_body(knowledge).await;
        assert_eq!(knowledge["sourceId"], comment_id);
        assert_eq!(knowledge["sourceRunId"], run_id.to_string());
    }
    let pool = state.db.as_ref().unwrap();
    let run_count: i64 = sqlx::query_scalar("SELECT count(*) FROM agent_runs WHERE id = $1")
        .bind(run_id)
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(run_count, 0);
    let (ticket, agent): (Option<Id>, Option<Id>) =
        sqlx::query_as("SELECT ticket_id, agent_id FROM knowledge_provenance WHERE run_id = $1")
            .bind(run_id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(ticket, Some(Id::parse_str(&ticket_id).unwrap()));
    assert_eq!(agent, Some(Id::parse_str(&agent_id).unwrap()));
}

#[tokio::test]
async fn deleting_a_run_keeps_slim_knowledge_usage_rows() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    let (state, app, cookie, csrf) = common::bootstrap_and_login_with_state().await;
    let board_id = common::create_test_board(&app, &cookie, &csrf).await;
    let ticket_id = common::create_test_ticket(&app, &board_id, &cookie, &csrf).await;
    let agent_id = common::create_agent_with_preset_key(
        &app,
        "backend_engineer",
        "Usage Audit Agent",
        &cookie,
        &csrf,
    )
    .await;
    let knowledge = app
        .clone()
        .oneshot(common::json_request(
            "POST",
            "/api/knowledge",
            &serde_json::json!({
                "scope": "board",
                "boardId": board_id,
                "knowledgeType": "test_command",
                "title": "Audited command",
                "content": "Keep the run and usage snapshot that consumed this revision.",
                "sourceType": "human_note",
                "confidence": "high"
            })
            .to_string(),
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(knowledge.status(), StatusCode::CREATED);
    let knowledge = common::json_body(knowledge).await;
    let item_id = Id::parse_str(knowledge["id"].as_str().unwrap()).unwrap();
    let revision_id = Id::parse_str(knowledge["revisionId"].as_str().unwrap()).unwrap();
    let run_id = Id::new();
    let pool = state.db.as_ref().unwrap();
    sqlx::query(
        r#"
        INSERT INTO agent_runs (id, ticket_id, agent_id, job_type, status, sandbox_profile_id)
        VALUES ($1, $2, $3, 'implementation', 'succeeded', 'permissive')
        "#,
    )
    .bind(run_id)
    .bind(Id::parse_str(&ticket_id).unwrap())
    .bind(Id::parse_str(&agent_id).unwrap())
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        r#"
        INSERT INTO knowledge_usage_logs (
            id, run_id, item_id, revision_id, rank, score, token_count
        ) VALUES ($1, $2, $3, $4, 1, 0.9, 12)
        "#,
    )
    .bind(Id::new())
    .bind(run_id)
    .bind(item_id)
    .bind(revision_id)
    .execute(pool)
    .await
    .unwrap();

    let has_text_column: bool = sqlx::query_scalar(
        r#"
        SELECT EXISTS(
            SELECT 1 FROM information_schema.columns
            WHERE table_name = 'knowledge_usage_logs' AND column_name = 'rendered_content'
        )
        "#,
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert!(!has_text_column, "usage logs must not store rendered text");

    sqlx::query("DELETE FROM agent_runs WHERE id = $1")
        .bind(run_id)
        .execute(pool)
        .await
        .expect("a run that used knowledge can be deleted");

    let (usage_run, usage_rank): (Option<Id>, i32) =
        sqlx::query_as("SELECT run_id, rank FROM knowledge_usage_logs WHERE revision_id = $1")
            .bind(revision_id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(usage_run, None);
    assert_eq!(usage_rank, 1);

    let listed = app
        .clone()
        .oneshot(common::json_request(
            "GET",
            &format!("/api/knowledge/{item_id}"),
            "",
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(listed.status(), StatusCode::OK);
    let listed = common::json_body(listed).await;
    assert_eq!(listed["usageCount"], 1);
    assert!(listed["lastUsedAt"].is_string(), "{listed}");

    let deleted = app
        .clone()
        .oneshot(common::json_request(
            "DELETE",
            &format!("/api/agents/{agent_id}"),
            "",
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
}
