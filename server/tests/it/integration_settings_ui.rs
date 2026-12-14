use crate::common;

use axum::http::StatusCode;
use tower::ServiceExt;

async fn get_ui(app: &axum::Router, cookie: &str, csrf: &str) -> serde_json::Value {
    let response = app
        .clone()
        .oneshot(common::json_request(
            "GET",
            "/api/settings/config/ui",
            "",
            cookie,
            csrf,
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    common::json_body(response).await
}

async fn put_value(
    app: &axum::Router,
    body: serde_json::Value,
    cookie: &str,
    csrf: &str,
) -> (StatusCode, serde_json::Value) {
    let response = app
        .clone()
        .oneshot(common::json_request(
            "PUT",
            "/api/settings/config/value",
            &body.to_string(),
            cookie,
            csrf,
        ))
        .await
        .unwrap();
    let status = response.status();
    (status, common::json_body(response).await)
}

async fn put_values(
    app: &axum::Router,
    body: serde_json::Value,
    cookie: &str,
    csrf: &str,
) -> (StatusCode, serde_json::Value) {
    let response = app
        .clone()
        .oneshot(common::json_request(
            "PUT",
            "/api/settings/config/values",
            &body.to_string(),
            cookie,
            csrf,
        ))
        .await
        .unwrap();
    let status = response.status();
    (status, common::json_body(response).await)
}

fn setting<'a>(ui: &'a serde_json::Value, key: &str) -> &'a serde_json::Value {
    ui["settings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|setting| setting["key"] == key)
        .unwrap_or_else(|| panic!("no setting {key}"))
}

#[tokio::test]
async fn settings_ui_lists_defaults_and_writes_only_what_changes() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf) = common::bootstrap_and_login_with_state().await;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, "# mine\n[git]\nauthor_name = \"Me\"\n").unwrap();
    state.connectors.set_config_path(Some(path.clone()));

    let ui = get_ui(&app, &cookie, &csrf).await;
    assert!(ui["fileError"].is_null());
    let retention = setting(&ui, "logs.retention_days");
    assert_eq!(retention["default"], 14);
    assert!(retention["value"].is_null(), "not in the file: {retention}");
    assert_eq!(retention["kind"]["type"], "integerChoice");
    assert_eq!(setting(&ui, "git.author_name")["value"], "Me");
    let enabled = setting(&ui, "agent.connectors.opencode.enabled");
    assert_eq!(enabled["defaultLabel"], "Automatic");
    assert_eq!(enabled["kind"]["unsetLabel"], "Automatic");
    assert_eq!(
        setting(&ui, "keybindings.palette.open")["default"][0],
        "Mod+K"
    );

    let (status, saved) = put_value(
        &app,
        serde_json::json!({
            "path": ["logs", "retention_days"],
            "value": 7,
            "baseRevision": ui["revision"],
        }),
        &cookie,
        &csrf,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        text,
        "# mine\n[git]\nauthor_name = \"Me\"\n\n[logs]\nretention_days = 7\n"
    );
    let ui = get_ui(&app, &cookie, &csrf).await;
    assert_eq!(setting(&ui, "logs.retention_days")["value"], 7);
    assert_eq!(ui["revision"], saved["revision"]);

    let (status, _) = put_value(
        &app,
        serde_json::json!({
            "path": ["git", "author_name"],
            "value": null,
            "baseRevision": ui["revision"],
        }),
        &cookie,
        &csrf,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!std::fs::read_to_string(&path)
        .unwrap()
        .contains("author_name"));

    let (status, body) = put_value(
        &app,
        serde_json::json!({
            "path": ["logs", "retention_days"],
            "value": 5,
            "baseRevision": get_ui(&app, &cookie, &csrf).await["revision"],
        }),
        &cookie,
        &csrf,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        body["message"],
        "Set logs.retention_days to 3, 7, 14, or 30."
    );

    let (status, body) = put_value(
        &app,
        serde_json::json!({
            "path": ["git", "push_enabled"],
            "value": true,
            "baseRevision": "stale",
        }),
        &cookie,
        &csrf,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(body["text"]
        .as_str()
        .unwrap()
        .contains("retention_days = 7"));
}

#[tokio::test]
async fn settings_ui_reports_a_file_it_cannot_read() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf) = common::bootstrap_and_login_with_state().await;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, "[git\n").unwrap();
    state.connectors.set_config_path(Some(path));

    let ui = get_ui(&app, &cookie, &csrf).await;
    assert!(ui["fileError"].is_string());
    assert!(setting(&ui, "git.author_name")["value"].is_null());
}

#[tokio::test]
async fn settings_batch_save_writes_once_and_lists_restart_keys() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf) = common::bootstrap_and_login_with_state().await;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, "# mine\n[agent]\nworker_count = 2\n").unwrap();
    state.connectors.set_config_path(Some(path.clone()));

    let ui = get_ui(&app, &cookie, &csrf).await;
    let before = std::fs::metadata(&path).unwrap().modified().unwrap();
    let (status, saved) = put_values(
        &app,
        serde_json::json!({
            "changes": [
                { "path": ["agent", "worker_count"], "value": 4 },
                { "path": ["storage", "run_artifacts_retention_days"], "value": 14 },
                { "path": ["logs", "retention_days"], "value": 7 },
            ],
            "baseRevision": ui["revision"],
        }),
        &cookie,
        &csrf,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let after = std::fs::metadata(&path).unwrap().modified().unwrap();
    assert!(after >= before);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("worker_count = 4"), "{text}");
    assert!(text.contains("run_artifacts_retention_days = 14"), "{text}");
    assert!(text.contains("retention_days = 7"), "{text}");
    assert_eq!(text.matches("worker_count").count(), 1);
    assert!(saved["restartRequired"].as_bool().unwrap());
    let keys: Vec<&str> = saved["restartSettings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["key"].as_str().unwrap())
        .collect();
    assert_eq!(keys, vec!["storage.run_artifacts_retention_days"]);
    assert_eq!(
        saved["restartSettings"][0]["label"],
        "Run artifacts retention days"
    );
}

#[tokio::test]
async fn raising_worker_count_starts_more_workers_without_cancelling() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }
    let (state, app, cookie, csrf, _env) =
        common::bootstrap_and_login_with_auto_start_worker_count(1).await;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, "[agent]\nworker_count = 1\n").unwrap();
    state.connectors.set_config_path(Some(path));

    assert_eq!(state.worker_pool.target(), 1);
    assert_eq!(state.worker_pool.active(), 1);

    let ui = get_ui(&app, &cookie, &csrf).await;
    let (status, saved) = put_values(
        &app,
        serde_json::json!({
            "changes": [
                { "path": ["agent", "worker_count"], "value": 3 },
            ],
            "baseRevision": ui["revision"],
        }),
        &cookie,
        &csrf,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["restartRequired"], false);
    assert_eq!(state.worker_pool.target(), 3);

    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(2);
    while state.worker_pool.active() < 3 {
        assert!(
            tokio::time::Instant::now() < deadline,
            "workers did not reach target 3 (active={})",
            state.worker_pool.active()
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }

    let ui = get_ui(&app, &cookie, &csrf).await;
    let (status, saved) = put_values(
        &app,
        serde_json::json!({
            "changes": [
                { "path": ["agent", "worker_count"], "value": 1 },
            ],
            "baseRevision": ui["revision"],
        }),
        &cookie,
        &csrf,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(state.worker_pool.target(), 1);
    // Surplus workers exit only after their current loop turn; never cancel jobs.
    let still_running = state.worker_pool.active();
    assert!(
        still_running >= 1,
        "at least the target worker stays ({still_running})"
    );
}
