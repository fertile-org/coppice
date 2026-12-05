-- Audit log for human-approved chat call_tool proposals (not run_tool_calls).

CREATE TABLE chat_tool_approval_audit (
    id VARCHAR(36) PRIMARY KEY,
    session_id VARCHAR(36) NOT NULL REFERENCES chat_sessions(id) ON DELETE CASCADE,
    message_id VARCHAR(36) NOT NULL REFERENCES chat_messages(id) ON DELETE CASCADE,
    proposal_id VARCHAR(36) NOT NULL,
    approver_user_id VARCHAR(36) NOT NULL REFERENCES users(id),
    action TEXT NOT NULL CHECK (action IN ('approved', 'rejected', 'retried')),
    plugin TEXT NOT NULL,
    tool TEXT NOT NULL,
    args_hash TEXT NOT NULL,
    result_status TEXT CHECK (result_status IS NULL OR result_status IN ('ok', 'error')),
    error TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX chat_tool_approval_audit_session_idx
    ON chat_tool_approval_audit (session_id, created_at DESC);
