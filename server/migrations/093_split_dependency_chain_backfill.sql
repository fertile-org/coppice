-- Existing plan-split children ran serially via child_order. Seed dependency
-- links so the graph autopilot keeps that chain after this migration.
INSERT INTO ticket_dependencies (ticket_id, depends_on_ticket_id)
SELECT
    split.child_order[ord.i] AS ticket_id,
    split.child_order[ord.i - 1] AS depends_on_ticket_id
FROM ticket_plan_splits split
CROSS JOIN LATERAL generate_series(
    2,
    COALESCE(cardinality(split.child_order), 0)
) AS ord(i)
WHERE split.child_order[ord.i] IS NOT NULL
  AND split.child_order[ord.i - 1] IS NOT NULL
ON CONFLICT DO NOTHING;
