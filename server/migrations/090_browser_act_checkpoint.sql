-- Browser act checkpoint / human approve: new outcomes + approver.

ALTER TABLE browser_act_audit
  DROP CONSTRAINT IF EXISTS browser_act_audit_outcome_check;

ALTER TABLE browser_act_audit
  ADD CONSTRAINT browser_act_audit_outcome_check CHECK (
    outcome IN (
      'allowed',
      'refused_not_opted_in',
      'refused_off_list',
      'refused_commit',
      'error',
      'held_pending',
      'approved',
      'rejected',
      'page_changed'
    )
  );

ALTER TABLE browser_act_audit
  ADD COLUMN IF NOT EXISTS approver_user_id VARCHAR(36) REFERENCES users(id) ON DELETE SET NULL;
