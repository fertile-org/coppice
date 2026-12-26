import assert from 'node:assert/strict';
import { describe, it } from 'node:test';

import { dropDocsTitle, ensureDocsHeadingIds, isDocsMarkdown } from './docs-markdown.mjs';

describe('docs markdown paths', () => {
  it('matches English pages and translated content files', () => {
    assert.equal(isDocsMarkdown({ path: '/repo/website/src/pages/docs/concepts.md' }), true);
    assert.equal(isDocsMarkdown({ path: '/repo/website/src/content/docs/ja/concepts.md' }), true);
    assert.equal(isDocsMarkdown({ path: '/repo/website/src/content/blog/en/note.md' }), false);
    assert.equal(isDocsMarkdown({ path: '/repo/website/src/pages/index.astro' }), false);
  });
});

describe('docs markdown headings', () => {
  it('drops the first h1 and keeps later headings', () => {
    const tree = {
      type: 'root',
      children: [
        { type: 'element', tagName: 'h1', children: [{ type: 'text', value: 'Concepts' }] },
        { type: 'element', tagName: 'p', children: [{ type: 'text', value: 'Body' }] },
        { type: 'element', tagName: 'h2', children: [{ type: 'text', value: 'Agents' }] },
      ],
    };
    dropDocsTitle(tree);
    assert.deepEqual(
      tree.children.map((node) => node.tagName),
      ['p', 'h2'],
    );
  });

  it('assigns unique ids to h2 and h3 headings', () => {
    const tree = {
      type: 'root',
      children: [
        { type: 'element', tagName: 'h2', properties: {}, children: [{ type: 'text', value: 'How a ticket moves' }] },
        { type: 'element', tagName: 'h3', properties: {}, children: [{ type: 'text', value: 'How a ticket moves' }] },
        { type: 'element', tagName: 'h2', properties: { id: 'agents' }, children: [{ type: 'text', value: 'Agents' }] },
      ],
    };
    ensureDocsHeadingIds(tree);
    assert.equal(tree.children[0].properties.id, 'how-a-ticket-moves');
    assert.equal(tree.children[1].properties.id, 'how-a-ticket-moves-2');
    assert.equal(tree.children[2].properties.id, 'agents');
  });
});
