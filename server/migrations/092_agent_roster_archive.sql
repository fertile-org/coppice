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

CREATE UNIQUE INDEX agents_live_preset_source_uidx
  ON agents (preset_source)
  WHERE archived_at IS NULL AND preset_source IS NOT NULL;
