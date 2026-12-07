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
    attempt INTEGER NOT NULL CHECK (attempt >= 1),
    status TEXT NOT NULL CHECK (
        status IN ('pending', 'ready', 'resumed', 'cancelled', 'expired')
    ),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at TIMESTAMPTZ NOT NULL,
    resolved_at TIMESTAMPTZ
);

CREATE INDEX IF NOT EXISTS browser_sign_in_requests_host_status_idx
    ON browser_sign_in_requests (host, status);

CREATE INDEX IF NOT EXISTS browser_sign_in_requests_ticket_idx
    ON browser_sign_in_requests (ticket_id, status)
    WHERE ticket_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS browser_sign_in_requests_chat_idx
    ON browser_sign_in_requests (chat_session_id, status)
    WHERE chat_session_id IS NOT NULL;
