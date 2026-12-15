import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { describe, it } from 'node:test';
import { fileURLToPath } from 'node:url';
import { AGENT_COLUMN_HOLDS, COLUMN_HOLD, FPS, HERO_FRAMES, HOLD, MOVE } from './src/hero/holds.ts';

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');

/** Movie header duration. Version 0 stores timescale and duration as uint32. */
function mp4Seconds(file: string): number {
  const buf = readFileSync(file);
  const idx = buf.indexOf(Buffer.from('mvhd'));
  assert.ok(idx >= 0, `${file} has no mvhd`);
  const version = buf[idx + 4];
  if (version === 0) {
    const timescale = buf.readUInt32BE(idx + 16);
    const duration = buf.readUInt32BE(idx + 20);
    assert.ok(timescale > 0);
    return duration / timescale;
  }
  const timescale = buf.readUInt32BE(idx + 24);
  const duration = buf.readBigUInt64BE(idx + 28);
  assert.ok(timescale > 0);
  return Number(duration) / timescale;
}

/** Sum of graphic-control delays, in seconds. */
function gifSeconds(file: string): number {
  const buf = readFileSync(file);
  let ms = 0;
  for (let i = 0; i < buf.length - 8; i += 1) {
    if (buf[i] === 0x21 && buf[i + 1] === 0xf9 && buf[i + 2] === 0x04) {
      ms += buf.readUInt16LE(i + 4) * 10;
    }
  }
  return ms / 1000;
}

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

  it('the committed tour is the same length as the timeline', () => {
    const expected = HERO_FRAMES / FPS;
    const mp4 = path.join(repo, 'website/public/assets/marketing.mp4');
    assert.equal(mp4Seconds(mp4), expected);
    const gif = path.join(repo, 'website/public/assets/marketing.gif');
    const readmeGif = path.join(repo, 'static/marketing.gif');
    assert.deepEqual(readFileSync(readmeGif), readFileSync(gif));
    const gifDuration = gifSeconds(gif);
    assert.ok(
      Math.abs(gifDuration - expected) < 0.15,
      `gif is ${gifDuration}s, timeline is ${expected}s`,
    );
  });
});
