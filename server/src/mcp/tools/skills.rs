use crate::domain::context_profile::ContextProfile;
use crate::domain::Id;
use crate::mcp::catalog::object;
use crate::mcp::protocol::ToolDefinition;
use crate::mcp::tools::{ToolCtx, ToolError};
use crate::plugins::builtin::COPPICE_ASSISTANT_SKILL;
use crate::plugins::coppice_git_skill::{augment_coppice_git_body, is_coppice_git_skill};
use serde_json::{json, Value};

pub const SKILL_LIST: &str = "skill_list";
pub const SKILL_LOAD: &str = "skill_load";

pub fn definitions() -> Vec<ToolDefinition> {
    vec![
        ToolDefinition {
            name: SKILL_LIST.to_string(),
            description: "List skills available to this run (name, description).".to_string(),
            input_schema: object(json!({}), &[]),
            read_only: true,
        },
        ToolDefinition {
            name: SKILL_LOAD.to_string(),
            description: "Load a skill's instructions and its absolute folder path.".to_string(),
            input_schema: object(json!({ "name": { "type": "string" } }), &["name"]),
            read_only: true,
        },
    ]
}

pub async fn dispatch(name: &str, ctx: &ToolCtx<'_>, args: Value) -> Result<Value, ToolError> {
    match name {
        SKILL_LIST => call_skill_list(ctx, args).await,
        SKILL_LOAD => call_skill_load(ctx, args).await,
        other => Err(ToolError::Internal(anyhow::anyhow!(
            "unknown skill tool {other}"
        ))),
    }
}

pub async fn call_skill_list(ctx: &ToolCtx<'_>, _args: Value) -> Result<Value, ToolError> {
    let mut skills = ctx.state.skills.skills_for(&ctx.scope.plugin_ids);
    let browser_available = ctx.state.browser.is_some();
    if ctx.scope.profile == ContextProfile::Conversation
        && !browser_available
        && !conversation_has_proposable_write_tools(ctx).await?
    {
        skills.retain(|s| s.id != COPPICE_ASSISTANT_SKILL);
    }
    let skills: Vec<Value> = skills
        .into_iter()
        .map(|s| json!({ "id": s.id, "description": s.description }))
        .collect();
    Ok(json!({ "skills": skills }))
}

async fn conversation_has_proposable_write_tools(ctx: &ToolCtx<'_>) -> Result<bool, ToolError> {
    if ctx.scope.plugin_ids.is_empty() {
        return Ok(false);
    }
    let plugin_names: Vec<(Id, String)> =
        sqlx::query_as("SELECT id, name FROM plugins WHERE id = ANY($1)")
            .bind(&ctx.scope.plugin_ids)
            .fetch_all(ctx.pool)
            .await?;
    Ok(!ctx
        .state
        .tools
        .proposable_write_tools(&ctx.scope.plugin_ids, &plugin_names)
        .await
        .is_empty())
}

pub async fn call_skill_load(ctx: &ToolCtx<'_>, args: Value) -> Result<Value, ToolError> {
    let name = args
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .ok_or_else(|| ToolError::InvalidArgs("name is required".into()))?;
    let (info, body) = ctx
        .state
        .skills
        .get(&ctx.scope.plugin_ids, name)
        .ok_or_else(|| ToolError::NotFound(format!("skill \"{name}\" not found")))?;
    let body = if is_coppice_git_skill(&info.id) {
        augment_coppice_git_body(&body, ctx.state.config.git.agent_commit_attribution)
    } else {
        body
    };
    Ok(json!({
        "id": info.id,
        "path": info.path.display().to_string(),
        "body": body,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Id;
    use crate::mcp::browser_source::BrowserToolSource;
    use crate::mcp::token::RunToolScope;
    use std::sync::Arc;

    fn conversation_scope() -> RunToolScope {
        RunToolScope {
            token_id: Id::new(),
            run_id: Id::new(),
            agent_id: Id::new(),
            ticket_id: None,
            chat_session_id: Some(Id::new()),
            board_id: None,
            profile: ContextProfile::Conversation,
            job_type: "chat_turn".into(),
            compaction_ticket_ids: vec![],
            plugin_ids: vec![],
        }
    }

    #[tokio::test]
    async fn skill_list_keeps_assistant_when_browser_registered() {
        let pool = match crate::db::shared_test_pool().await {
            Ok(pool) => pool,
            Err(_) => return,
        };
        std::env::set_var("COPPICE_AGENT_BROWSER_URL", "http://127.0.0.1:9");
        std::env::set_var("COPPICE_AGENT_BROWSER_TOKEN", "skill-list-tok");
        let browser = BrowserToolSource::from_env(None).expect("browser from env");
        std::env::remove_var("COPPICE_AGENT_BROWSER_URL");
        std::env::remove_var("COPPICE_AGENT_BROWSER_TOKEN");

        let mut state = (*crate::test_state().await).clone();
        state.browser = Some(browser);
        let state = Arc::new(state);
        let scope = conversation_scope();
        let ctx = ToolCtx {
            state: &state,
            pool: &pool,
            scope: &scope,
        };
        let listed = call_skill_list(&ctx, json!({})).await.expect("list");
        let ids: Vec<&str> = listed["skills"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|s| s["id"].as_str())
            .collect();
        assert!(
            ids.contains(&COPPICE_ASSISTANT_SKILL),
            "browser-only chat must keep coppice-assistant: {ids:?}"
        );
    }

    #[tokio::test]
    async fn skill_list_drops_assistant_without_writes_or_browser() {
        let pool = match crate::db::shared_test_pool().await {
            Ok(pool) => pool,
            Err(_) => return,
        };
        let state = crate::test_state().await;
        assert!(state.browser.is_none());
        let scope = conversation_scope();
        let ctx = ToolCtx {
            state: &state,
            pool: &pool,
            scope: &scope,
        };
        let listed = call_skill_list(&ctx, json!({})).await.expect("list");
        let ids: Vec<&str> = listed["skills"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|s| s["id"].as_str())
            .collect();
        assert!(
            !ids.contains(&COPPICE_ASSISTANT_SKILL),
            "must omit assistant without writes/browser: {ids:?}"
        );
    }
}
