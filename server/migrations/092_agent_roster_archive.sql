-- Fixed 8-role agent roster: archive extras, unique live preset_source.

ALTER TABLE agents
  ADD COLUMN archived_at TIMESTAMPTZ NULL;

UPDATE agent_presets
SET role = 'Researcher'
WHERE key = 'research' AND role = 'Research';

UPDATE agents
SET role = 'Researcher'
WHERE preset_source = 'research' AND role = 'Research';

INSERT INTO agent_presets (id, key, role, responsibilities, default_plugins)
VALUES (
  gen_random_uuid(),
  'content_writer',
  'Content Writer',
  ARRAY[
    'draft and edit product copy',
    'keep docs and UI strings consistent',
    'raise content gaps and unclear wording'
  ],
  ARRAY[]::text[]
)
ON CONFLICT (key) DO NOTHING;

-- Partial unique on live preset_source is created at the end of
-- reconcile_agent_roster (after duplicates are archived). Creating it here
-- would fail migrate on existing DBs that still have two live `pm` rows.
