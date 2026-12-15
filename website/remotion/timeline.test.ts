import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { AGENT_COLUMN_HOLDS, COLUMN_HOLD, FPS, HERO_FRAMES, HOLD, MOVE } from './src/hero/holds.ts';

describe('agent column holds', () => {
  it('parks In Progress, In Review, In QA, and Wait for Human Review for 1s', () => {
    assert.equal(COLUMN_HOLD, FPS);
    assert.equal(HOLD, Math.round(FPS * 1.5));
    assert.equal(MOVE, Math.round(FPS * 0.6));
    assert.deepEqual(
      AGENT_COLUMN_HOLDS.map((hold) => hold.column),
      [3, 4, 5, 6],
    );
    for (const hold of AGENT_COLUMN_HOLDS) {
      assert.equal(hold.to - hold.from, COLUMN_HOLD);
    }
    // Four holds were 1.5s (45 frames). Each is now 1s, so the tour is 2s shorter than 867.
    assert.equal(HERO_FRAMES, 807);
  });

  it('slides between those columns in 0.6s, with no queued hop', () => {
    for (let index = 0; index < AGENT_COLUMN_HOLDS.length - 1; index += 1) {
      const current = AGENT_COLUMN_HOLDS[index]!;
      const next = AGENT_COLUMN_HOLDS[index + 1]!;
      assert.equal(next.from - current.to, MOVE);
    }
  });
});
