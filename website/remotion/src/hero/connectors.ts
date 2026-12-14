/**
 * Connectors named on screen in the marketing tour.
 * MORE_COUNT is the rest of the registry, excluding the test-only Mock connector.
 * connector-count.test.mjs fails if this drifts from connectors/src/lib.rs.
 */
export const NAMED_CONNECTORS = ['Claude Code', 'Codex', 'Cursor'] as const;

export const MORE_COUNT = 6;

export const moreConnectorsLabel = `${MORE_COUNT} more`;
