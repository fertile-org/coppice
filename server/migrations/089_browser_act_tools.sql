-- Per-agent browser act opt-in + site allowlist, and act-call audit.

ALTER TABLE agents
  ADD COLUMN IF NOT EXISTS browser_actions_enabled BOOLEAN NOT NULL DEFAULT false,
  ADD COLUMN IF NOT EXISTS browser_site_allowlist TEXT[] NOT NULL DEFAULT '{}';

CREATE TABLE IF NOT EXISTS browser_act_audit (
    id VARCHAR(36) PRIMARY KEY,
    agent_id VARCHAR(36) NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
    run_id VARCHAR(36) REFERENCES agent_runs(id) ON DELETE SET NULL,
    chat_session_id VARCHAR(36) REFERENCES chat_sessions(id) ON DELETE SET NULL,
    tool_name TEXT NOT NULL,
    url TEXT,
    element_summary TEXT,
    screenshot_path TEXT,
    outcome TEXT NOT NULL CHECK (
        outcome IN (
            'allowed',
            'refused_not_opted_in',
            'refused_off_list',
            'refused_commit',
            'error'
        )
    ),
    error_text TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS browser_act_audit_agent_idx
    ON browser_act_audit (agent_id, created_at DESC);

CREATE INDEX IF NOT EXISTS browser_act_audit_run_idx
    ON browser_act_audit (run_id, created_at DESC)
    WHERE run_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS browser_act_audit_chat_idx
    ON browser_act_audit (chat_session_id, created_at DESC)
    WHERE chat_session_id IS NOT NULL;
