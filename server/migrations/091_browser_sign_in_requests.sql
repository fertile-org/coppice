-- Agent-requested sign-in. The run stops; the person signs in; a later run continues.
-- Cookies and passwords are never stored here.

CREATE TABLE IF NOT EXISTS browser_sign_in_requests (
    id VARCHAR(36) PRIMARY KEY,
    host TEXT NOT NULL,
    url TEXT NOT NULL,
    tab_id TEXT,
    reason TEXT NOT NULL,
    agent_id VARCHAR(36) NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
    run_id VARCHAR(36) REFERENCES agent_runs(id) ON DELETE SET NULL,
    chat_session_id VARCHAR(36) REFERENCES chat_sessions(id) ON DELETE CASCADE,
    ticket_id VARCHAR(36) REFERENCES tickets(id) ON DELETE CASCADE,
    chat_message_id VARCHAR(36),
    source_human_message_id VARCHAR(36),
    parent_request_id VARCHAR(36) REFERENCES browser_sign_in_requests(id) ON DELETE SET NULL,
    follow_up_run_id VARCHAR(36) REFERENCES agent_runs(id) ON DELETE SET NULL,
    brief_comment_id VARCHAR(36),
    -- Agent instructions for the follow-up run. People see a short notice, not this text.
    follow_up_brief TEXT,
    owner_user_id VARCHAR(36) REFERENCES users(id) ON DELETE SET NULL,
    job_type TEXT NOT NULL,
    context_profile TEXT NOT NULL,
    failure_note TEXT,
    -- The attempt cap is enforced in code. A later genuine sign-in starts a new chain.
    attempt INTEGER NOT NULL CHECK (attempt >= 1),
    status TEXT NOT NULL CHECK (
        status IN (
            'pending',
            'ready',
            'dispatching',
            'resumed',
            'failed',
            'cancelled',
            'expired'
        )
    ),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    claimed_at TIMESTAMPTZ,
    expires_at TIMESTAMPTZ NOT NULL,
    resolved_at TIMESTAMPTZ,
    -- Set when someone dismisses a finished card. Status stays failed, expired, or cancelled.
    dismissed_at TIMESTAMPTZ
);

CREATE INDEX IF NOT EXISTS browser_sign_in_requests_status_expires_idx
    ON browser_sign_in_requests (status, expires_at);

CREATE INDEX IF NOT EXISTS browser_sign_in_requests_run_host_status_idx
    ON browser_sign_in_requests (run_id, host, status);

CREATE INDEX IF NOT EXISTS browser_sign_in_requests_agent_status_idx
    ON browser_sign_in_requests (agent_id, status);

CREATE INDEX IF NOT EXISTS browser_sign_in_requests_ticket_idx
    ON browser_sign_in_requests (ticket_id, status)
    WHERE ticket_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS browser_sign_in_requests_chat_idx
    ON browser_sign_in_requests (chat_session_id, status)
    WHERE chat_session_id IS NOT NULL;

-- One open request per run. A second ask for that run is already waiting.
CREATE UNIQUE INDEX IF NOT EXISTS browser_sign_in_one_open_run_idx
    ON browser_sign_in_requests (run_id)
    WHERE status IN ('pending', 'ready', 'dispatching') AND run_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS browser_sign_in_follow_up_run_idx
    ON browser_sign_in_requests (follow_up_run_id)
    WHERE follow_up_run_id IS NOT NULL;

ALTER TABLE notifications DROP CONSTRAINT IF EXISTS notifications_type_check;
ALTER TABLE notifications
    ADD CONSTRAINT notifications_type_check CHECK (
        type IN (
            'agent_run_finished',
            'agent_mentioned',
            'knowledge_compaction_failed',
            'git_needs_action',
            'browser_sign_in',
            'browser_sign_in_ended'
        )
    );
