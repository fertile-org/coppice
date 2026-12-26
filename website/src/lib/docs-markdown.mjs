/** Docs markdown uses the layout title as the only h1. Other pages are left alone. */

function filePath(file) {
  const value = file?.path || file?.history?.[0] || '';
  return String(value).replace(/\\/g, '/');
}

export function isDocsMarkdown(file) {
  const path = filePath(file);
  return path.includes('/pages/docs/') || path.includes('/content/docs/');
}

function walk(node, visit) {
  if (!node || typeof node !== 'object') return;
  visit(node);
  for (const child of node.children ?? []) walk(child, visit);
}

function headingText(node) {
  if (!node) return '';
  if (node.type === 'text') return String(node.value ?? '');
  return (node.children ?? []).map(headingText).join('');
}

function slugify(text) {
  return String(text)
    .trim()
    .toLowerCase()
    .replace(/[^\p{Letter}\p{Number}]+/gu, '-')
    .replace(/^-+|-+$/g, '');
}

/** Drop the markdown h1 so the docs layout can render the frontmatter title once. */
export function dropDocsTitle(tree) {
  const children = tree?.children;
  if (!Array.isArray(children)) return;
  const index = children.findIndex((node) => node?.type === 'element' && node.tagName === 'h1');
  if (index >= 0) children.splice(index, 1);
}

/** Give h2/h3 elements stable ids for the on-page table of contents. */
export function ensureDocsHeadingIds(tree) {
  const used = new Set();
  walk(tree, (node) => {
    if (node?.type !== 'element') return;
    if (node.tagName !== 'h2' && node.tagName !== 'h3') return;
    node.properties ??= {};
    const existing = typeof node.properties.id === 'string' ? node.properties.id.trim() : '';
    let id = existing || slugify(headingText(node)) || node.tagName;
    let unique = id;
    let n = 2;
    while (used.has(unique)) {
      unique = `${id}-${n}`;
      n += 1;
    }
    used.add(unique);
    node.properties.id = unique;
  });
}

export function rehypeDocsMarkdown() {
  return (tree, file) => {
    if (!isDocsMarkdown(file)) return;
    dropDocsTitle(tree);
    ensureDocsHeadingIds(tree);
  };
}
