import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import test from 'node:test';

const here = path.dirname(fileURLToPath(import.meta.url));
const registry = readFileSync(path.join(here, '../../connectors/src/lib.rs'), 'utf8');
const tour = readFileSync(path.join(here, 'src/hero/connectors.ts'), 'utf8');

function displayNames(source) {
  return [...source.matchAll(/display_name:\s*"([^"]+)"/g)].map((match) => match[1]);
}

test('the tour counts unnamed connectors from the registry', () => {
  const names = displayNames(registry);
  const real = names.filter((name) => name !== 'Mock');
  assert.deepEqual(real.slice(0, 3).sort(), ['Claude Code', 'Codex', 'Cursor'].sort());
  for (const named of ['Claude Code', 'Codex', 'Cursor']) {
    assert.ok(real.includes(named), named);
  }
  const more = real.length - 3;
  assert.match(tour, new RegExp(`export const MORE_COUNT = ${more};`));
  assert.equal(more, 6);
});
