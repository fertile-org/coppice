use crate::common;

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use coppice_server::domain::context_profile::ContextProfile;
use coppice_server::domain::Id;
use coppice_server::services::run_service::RunService;
use serde_json::json;
use std::path::PathBuf;
use tower::ServiceExt;

#[tokio::test]
async fn wiki_crud_reorder_and_member_forbidden() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }

    let wiki_dir = tempfile::tempdir().expect("wiki dir");
    let (state, app, admin_cookie, admin_csrf) =
        common::bootstrap_and_login_with_state_config(|cfg| {
            cfg.storage.wiki_dir = wiki_dir.path().display().to_string();
        })
        .await;
    let _ = state;

    let (git_dir, local_path) = common::create_temp_git_checkout();
    let repo_id =
        common::register_test_repo(&app, &local_path.display().to_string(), &admin_cookie, &admin_csrf)
            .await;

    // Create global page (Must follow off by default).
    let create = app
        .clone()
        .oneshot(common::json_request(
            "PUT",
            "/api/wiki/page",
            &json!({
                "scope": "global",
                "path": "rules/style.md",
                "title": "Style",
                "mustFollow": false,
                "description": "tone",
                "body": "Be clear."
            })
            .to_string(),
            &admin_cookie,
            &admin_csrf,
        ))
        .await
        .unwrap();
    assert_eq!(create.status(), StatusCode::OK);
    let page = common::json_body(create).await;
    assert_eq!(page["mustFollow"], false);
    assert!(wiki_dir.path().join("rules/style.md").is_file());

    // Repo page at same path.
    let repo_page = app
        .clone()
        .oneshot(common::json_request(
            "PUT",
            "/api/wiki/page",
            &json!({
                "scope": "repo",
                "repoId": repo_id,
                "path": "rules/style.md",
                "title": "Repo style",
                "mustFollow": true,
                "description": "repo",
                "body": "Repo wins."
            })
            .to_string(),
            &admin_cookie,
            &admin_csrf,
        ))
        .await
        .unwrap();
    assert_eq!(repo_page.status(), StatusCode::OK);
    assert!(local_path.join(".coppice/wiki/rules/style.md").is_file());

    // Second global page + reorder.
    let _ = app
        .clone()
        .oneshot(common::json_request(
            "PUT",
            "/api/wiki/page",
            &json!({
                "scope": "global",
                "path": "glossary.md",
                "title": "Glossary",
                "mustFollow": false,
                "description": "",
                "body": "terms"
            })
            .to_string(),
            &admin_cookie,
            &admin_csrf,
        ))
        .await
        .unwrap();

    let reorder = app
        .clone()
        .oneshot(common::json_request(
            "POST",
            "/api/wiki/reorder",
            &json!({
                "scope": "global",
                "parent": "",
                "orderedNames": ["glossary.md", "rules"]
            })
            .to_string(),
            &admin_cookie,
            &admin_csrf,
        ))
        .await
        .unwrap();
    assert_eq!(reorder.status(), StatusCode::OK);

    let tree = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/wiki/tree")
                .header(header::COOKIE, &admin_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(tree.status(), StatusCode::OK);
    let tree_body = common::json_body(tree).await;
    let global = &tree_body["nodes"][0]["children"];
    assert_eq!(global[0]["kind"], "page");
    assert_eq!(global[0]["path"], "glossary.md");
    assert_eq!(global[1]["kind"], "folder");
    assert_eq!(global[1]["name"], "rules");

    let repo_node = tree_body["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["scope"]["kind"] == "repo")
        .expect("repo node");
    assert!(repo_node["error"].is_null());
    assert_eq!(
        repo_node["children"][0]["children"][0]["overrides"],
        true
    );

    // Path traversal rejected.
    let bad = app
        .clone()
        .oneshot(common::json_request(
            "PUT",
            "/api/wiki/page",
            &json!({
                "scope": "global",
                "path": "../escape.md",
                "title": "Nope",
                "body": "x"
            })
            .to_string(),
            &admin_cookie,
            &admin_csrf,
        ))
        .await
        .unwrap();
    assert_eq!(bad.status(), StatusCode::BAD_REQUEST);

    let bad_ext = app
        .clone()
        .oneshot(common::json_request(
            "PUT",
            "/api/wiki/page",
            &json!({
                "scope": "global",
                "path": "notes.txt",
                "title": "Nope",
                "body": "x"
            })
            .to_string(),
            &admin_cookie,
            &admin_csrf,
        ))
        .await
        .unwrap();
    assert_eq!(bad_ext.status(), StatusCode::BAD_REQUEST);

    // Unreachable repo: error on that node only.
    let missing = tempfile::tempdir().expect("missing parent");
    let missing_path = missing.path().join("gone");
    let unreachable_id = common::register_test_repo(
        &app,
        &missing_path.display().to_string(),
        &admin_cookie,
        &admin_csrf,
    )
    .await;
    let tree2 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/wiki/tree")
                .header(header::COOKIE, &admin_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let tree2_body = common::json_body(tree2).await;
    let bad_node = tree2_body["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["scope"]["repoId"] == unreachable_id)
        .expect("unreachable node");
    assert!(bad_node["error"].as_str().is_some());
    assert!(tree2_body["nodes"][0]["error"].is_null());

    // Member can read, not write.
    let create_member = app
        .clone()
        .oneshot(common::json_request(
            "POST",
            "/api/users",
            r#"{"email":"wiki-member@localhost","password":"secret123"}"#,
            &admin_cookie,
            &admin_csrf,
        ))
        .await
        .unwrap();
    assert_eq!(create_member.status(), StatusCode::CREATED);
    let login = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/auth/login")
                .header("content-type", "application/json")
                .body(Body::from(
                    r#"{"email":"wiki-member@localhost","password":"secret123"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(login.status(), StatusCode::OK);
    let set_cookie = login
        .headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap();
    let token = coppice_server::middleware::session::parse_session_cookie(set_cookie).unwrap();
    let member_body = common::json_body(login).await;
    let member_cookie = format!("coppice_session={token}");
    let member_csrf = member_body["csrfToken"].as_str().unwrap().to_string();

    let read = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/wiki/tree")
                .header(header::COOKIE, &member_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(read.status(), StatusCode::OK);

    let forbidden = app
        .clone()
        .oneshot(common::json_request(
            "PUT",
            "/api/wiki/page",
            &json!({
                "scope": "global",
                "path": "hack.md",
                "title": "Hack",
                "body": "nope"
            })
            .to_string(),
            &member_cookie,
            &member_csrf,
        ))
        .await
        .unwrap();
    assert_eq!(forbidden.status(), StatusCode::FORBIDDEN);

    // Keep git_dir alive until assertions finish.
    drop(git_dir);
}

#[tokio::test]
async fn wiki_mcp_merge_prefers_repo_page() {
    let _guard = common::DB_TEST_LOCK.lock().await;
    if !common::db_available().await {
        return;
    }

    let wiki_dir = tempfile::tempdir().expect("wiki dir");
    let (state, app, cookie, csrf) = common::bootstrap_and_login_with_state_config(|cfg| {
        cfg.storage.wiki_dir = wiki_dir.path().display().to_string();
    })
    .await;

    let (git_dir, local_path) = common::create_temp_git_checkout();
    let repo_id =
        common::register_test_repo(&app, &local_path.display().to_string(), &cookie, &csrf).await;
    let board_id = common::create_test_board(&app, &cookie, &csrf).await;
    let agent_id = common::create_test_agent_from_preset(&app, "Worker", &cookie, &csrf).await;
    let ticket_id = common::create_test_ticket(&app, &board_id, &cookie, &csrf).await;
    common::set_ticket_repo(&app, &ticket_id, &repo_id, &cookie, &csrf).await;

    let _ = app
        .clone()
        .oneshot(common::json_request(
            "PUT",
            "/api/wiki/page",
            &json!({
                "scope": "global",
                "path": "shared.md",
                "title": "Global",
                "mustFollow": true,
                "description": "",
                "body": "global body"
            })
            .to_string(),
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();
    let _ = app
        .clone()
        .oneshot(common::json_request(
            "PUT",
            "/api/wiki/page",
            &json!({
                "scope": "repo",
                "repoId": repo_id,
                "path": "shared.md",
                "title": "Repo",
                "mustFollow": true,
                "description": "",
                "body": "repo body"
            })
            .to_string(),
            &cookie,
            &csrf,
        ))
        .await
        .unwrap();

    let pool = state.db.clone().expect("db");
    let run = RunService::new(&pool)
        .start_run_for_agent(
            ticket_id.parse::<Id>().unwrap(),
            agent_id.parse::<Id>().unwrap(),
            "work_on_ticket",
            Default::default(),
        )
        .await
        .expect("start run");
    let token = common::mint_test_token(&state, run.id, ContextProfile::HumanAgent).await;

    let addr = common::spawn_test_server(app).await;
    let url = format!("http://{addr}/mcp");
    let (is_error, result) = call_tool(&url, &token, "wiki_required", json!({})).await;
    assert!(!is_error, "{result}");
    let pages = result["pages"].as_array().expect("pages");
    assert_eq!(pages.len(), 1);
    assert_eq!(pages[0]["title"], "Repo");
    assert!(pages[0]["body"].as_str().unwrap().contains("repo body"));

    drop(git_dir);
    let _ = PathBuf::from(local_path);
}

async fn call_tool(url: &str, token: &str, name: &str, arguments: serde_json::Value) -> (bool, serde_json::Value) {
    let client = reqwest::Client::new();
    let response = client
        .post(url)
        .header("Authorization", format!("Bearer {token}"))
        .header("Content-Type", "application/json")
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": name, "arguments": arguments }
        }))
        .send()
        .await
        .expect("mcp call");
    assert_eq!(response.status(), StatusCode::OK);
    let body: serde_json::Value = response.json().await.expect("json");
    let result = &body["result"];
    let is_error = result["isError"].as_bool().unwrap_or(false);
    let text = result["content"][0]["text"].as_str().unwrap_or("");
    let parsed: serde_json::Value = serde_json::from_str(text).unwrap_or_else(|_| result.clone());
    (is_error, parsed)
}
