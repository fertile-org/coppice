import {
  FileText,
  FolderPlus,
  GitBranch,
  Info,
  Plus,
  RefreshCw,
} from 'lucide-react';
import { useEffect, useId, useMemo, useState } from 'react';
import { MarkdownEditor } from '../../components/MarkdownEditor';
import { useToast } from '../../components/ToastProvider';
import { Button } from '../../components/ui/button';
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from '../../components/ui/popover';
import { Switch } from '../../components/ui/switch';
import { ApiError } from '../../lib/api';
import type { WikiScope, WikiTreeEntry, WikiTreeNode } from '../../lib/schemas/wiki';
import { useSession } from '../auth/useSession';
import {
  useDeleteWikiPage,
  useUpsertWikiPage,
  useWikiPage,
  useWikiTree,
} from './useWiki';

type Selection = {
  scope: WikiScope;
  path: string;
  nodeName: string;
};

function slugifyTitle(title: string): string {
  const slug = title
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '');
  return slug || 'untitled';
}

function crumbParts(path: string): string[] {
  return path.split('/').filter(Boolean);
}

function TreeEntries({
  entries,
  scope,
  nodeName,
  selected,
  onSelect,
  depth = 0,
}: {
  entries: WikiTreeEntry[];
  scope: WikiScope;
  nodeName: string;
  selected: Selection | null;
  onSelect: (sel: Selection) => void;
  depth?: number;
}) {
  return (
    <ul role="group" className={depth === 0 ? undefined : 'ml-3 border-l border-border pl-2'}>
      {entries.map((entry) => {
        if (entry.kind === 'folder') {
          return (
            <li key={`folder-${entry.name}`} role="treeitem" aria-expanded="true">
              <div className="flex items-center gap-1 rounded px-1.5 py-1 font-body text-sm text-text-secondary">
                <FolderPlus className="size-3.5 shrink-0 opacity-60" aria-hidden="true" />
                <span className="truncate">{entry.name}</span>
              </div>
              <TreeEntries
                entries={entry.children}
                scope={scope}
                nodeName={nodeName}
                selected={selected}
                onSelect={onSelect}
                depth={depth + 1}
              />
            </li>
          );
        }
        const isCurrent =
          selected?.path === entry.path &&
          selected.scope.kind === scope.kind &&
          selected.scope.repoId === scope.repoId;
        return (
          <li key={entry.path} role="treeitem">
            <button
              type="button"
              aria-current={isCurrent ? 'true' : undefined}
              onClick={() => onSelect({ scope, path: entry.path, nodeName })}
              className={[
                'flex w-full items-center gap-1.5 rounded px-1.5 py-1 text-left font-body text-sm transition-colors duration-fast',
                isCurrent
                  ? 'bg-accent-muted text-accent'
                  : 'text-text-primary hover:bg-paper-200',
              ].join(' ')}
            >
              <FileText className="size-3.5 shrink-0 opacity-70" aria-hidden="true" />
              <span className="min-w-0 flex-1 truncate">{entry.title || entry.path}</span>
              {entry.mustFollow ? (
                <span
                  className="size-1.5 shrink-0 rounded-full bg-accent"
                  title="Must follow"
                  aria-label="Must follow"
                />
              ) : null}
              {entry.overrides ? (
                <span className="shrink-0 rounded bg-paper-200 px-1 font-body text-[10px] uppercase tracking-wide text-text-muted">
                  overrides
                </span>
              ) : null}
            </button>
          </li>
        );
      })}
    </ul>
  );
}

function WikiTreeSidebar({
  nodes,
  selected,
  canWrite,
  onSelect,
  onNewPage,
}: {
  nodes: WikiTreeNode[];
  selected: Selection | null;
  canWrite: boolean;
  onSelect: (sel: Selection) => void;
  onNewPage: (scope: WikiScope, nodeName: string) => void;
}) {
  return (
    <aside
      aria-label="Wiki pages"
      className="flex w-full flex-col border-b border-border md:w-64 md:shrink-0 md:border-b-0 md:border-r"
    >
      <div className="flex items-center justify-between gap-2 px-3 py-2">
        <strong className="font-body text-sm text-bark-800">Wiki</strong>
      </div>
      <ul role="tree" className="min-h-0 flex-1 space-y-3 overflow-y-auto px-2 pb-3">
        {nodes.map((node) => (
          <li
            key={`${node.scope.kind}-${node.scope.repoId ?? 'global'}`}
            role="treeitem"
            aria-expanded="true"
            className="space-y-1"
          >
            <div className="flex items-center gap-1 px-1.5">
              {node.scope.kind === 'repo' ? (
                <GitBranch className="size-3.5 shrink-0 text-text-muted" aria-hidden="true" />
              ) : (
                <span className="size-3.5 shrink-0" aria-hidden="true" />
              )}
              <span className="min-w-0 flex-1 truncate font-body text-xs font-semibold uppercase tracking-wide text-text-muted">
                {node.name}
              </span>
              {canWrite && !node.error ? (
                <button
                  type="button"
                  aria-label={`New page in ${node.name}`}
                  title="New page"
                  onClick={() => onNewPage(node.scope, node.name)}
                  className="rounded p-0.5 text-text-muted hover:bg-paper-200 hover:text-text-primary"
                >
                  <Plus className="size-3.5" />
                </button>
              ) : null}
            </div>
            {node.error ? (
              <div className="mx-1 rounded-lg border border-danger/30 bg-danger/5 px-2 py-2">
                <p className="font-body text-xs font-medium text-danger">
                  Couldn&apos;t read {node.name}
                </p>
                <p className="mt-1 font-body text-xs text-text-secondary">{node.error}</p>
              </div>
            ) : (
              <TreeEntries
                entries={node.children}
                scope={node.scope}
                nodeName={node.name}
                selected={selected}
                onSelect={onSelect}
              />
            )}
          </li>
        ))}
      </ul>
      <p className="border-t border-border px-3 py-2 font-body text-[11px] text-text-muted">
        Top-level Global pages apply to every repo. ● Must follow
      </p>
    </aside>
  );
}

export function WikiPanel() {
  const { user } = useSession();
  const canWrite = user?.role === 'admin';
  const toast = useToast();
  const idPrefix = useId();
  const treeQuery = useWikiTree();
  const [selected, setSelected] = useState<Selection | null>(null);
  const [draftTitle, setDraftTitle] = useState('');
  const [draftBody, setDraftBody] = useState('');
  const [draftMustFollow, setDraftMustFollow] = useState(false);
  const [draftDescription, setDraftDescription] = useState('');
  const [dirty, setDirty] = useState(false);
  const [creating, setCreating] = useState(false);

  const pageQuery = useWikiPage(
    creating ? null : selected?.scope ?? null,
    creating ? null : selected?.path ?? null,
  );
  const upsert = useUpsertWikiPage();
  const remove = useDeleteWikiPage();

  useEffect(() => {
    if (creating || !pageQuery.data) return;
    setDraftTitle(pageQuery.data.title);
    setDraftBody(pageQuery.data.body);
    setDraftMustFollow(pageQuery.data.mustFollow);
    setDraftDescription(pageQuery.data.description);
    setDirty(false);
  }, [creating, pageQuery.data]);

  const crumbs = useMemo(() => {
    if (!selected) return [];
    return [selected.nodeName, ...crumbParts(selected.path)];
  }, [selected]);

  function startNewPage(scope: WikiScope, nodeName: string) {
    const path = `${slugifyTitle('New page')}.md`;
    setSelected({ scope, path, nodeName });
    setCreating(true);
    setDraftTitle('New page');
    setDraftBody('');
    setDraftMustFollow(false);
    setDraftDescription('');
    setDirty(true);
  }

  async function save() {
    if (!selected) return;
    const title = draftTitle.trim() || 'Untitled';
    let path = selected.path;
    if (creating) {
      const folder = selected.path.includes('/')
        ? selected.path.slice(0, selected.path.lastIndexOf('/') + 1)
        : '';
      path = `${folder}${slugifyTitle(title)}.md`;
    }
    try {
      const page = await upsert.mutateAsync({
        scope: selected.scope,
        path,
        title,
        mustFollow: draftMustFollow,
        description: draftDescription,
        body: draftBody,
      });
      setSelected({
        scope: page.scope,
        path: page.path,
        nodeName: selected.nodeName,
      });
      setCreating(false);
      setDirty(false);
      toast.success('Wiki page saved');
    } catch (err) {
      toast.error(err instanceof ApiError ? err.message : 'Could not save wiki page');
    }
  }

  async function deletePage() {
    if (!selected || creating) return;
    try {
      await remove.mutateAsync({ scope: selected.scope, path: selected.path });
      setSelected(null);
      setDirty(false);
      toast.success('Wiki page deleted');
    } catch (err) {
      toast.error(err instanceof ApiError ? err.message : 'Could not delete wiki page');
    }
  }

  if (treeQuery.isLoading) {
    return (
      <div className="space-y-3 rounded-xl border border-border bg-surface px-4 py-6">
        <p className="font-body text-sm text-text-muted">Loading pages…</p>
        <div className="h-3 w-[70%] animate-pulse rounded bg-paper-200" />
        <div className="h-3 w-1/2 animate-pulse rounded bg-paper-200" />
        <div className="h-3 w-[60%] animate-pulse rounded bg-paper-200" />
      </div>
    );
  }

  if (treeQuery.isError) {
    return (
      <div className="rounded-xl border border-danger/30 bg-danger/5 px-6 py-8 text-center">
        <h2 className="font-display text-lg font-semibold text-bark-800">
          Couldn&apos;t load the wiki
        </h2>
        <p className="mt-1 font-body text-sm text-text-secondary">
          {treeQuery.error instanceof Error
            ? treeQuery.error.message
            : 'Something went wrong.'}
        </p>
        <Button type="button" className="mt-4" variant="secondary" onClick={() => treeQuery.refetch()}>
          <RefreshCw className="size-4" aria-hidden="true" />
          Try again
        </Button>
      </div>
    );
  }

  const nodes = treeQuery.data?.nodes ?? [];
  const hasAnyPage = nodes.some((n) => n.children.length > 0);

  if (!hasAnyPage && !selected) {
    return (
      <div className="rounded-xl border border-dashed border-border bg-paper-100 px-8 py-12 text-center">
        <h2 className="font-display text-lg font-semibold text-bark-800">No wiki pages yet</h2>
        <p className="mx-auto mt-1 max-w-md font-body text-sm text-text-secondary">
          Add a top-level page for rules every repo follows, or add one under a repo.
        </p>
        {canWrite ? (
          <div className="mt-5">
            <Button
              type="button"
              onClick={() => startNewPage({ kind: 'global' }, 'Global')}
            >
              <Plus className="size-4" aria-hidden="true" />
              New page
            </Button>
          </div>
        ) : (
          <p className="mt-4 font-body text-sm text-text-secondary">
            An administrator can add and edit wiki pages. You can read them here.
          </p>
        )}
      </div>
    );
  }

  return (
    <div className="flex min-h-[28rem] flex-col overflow-hidden rounded-xl border border-border bg-surface md:flex-row">
      <WikiTreeSidebar
        nodes={nodes}
        selected={selected}
        canWrite={canWrite}
        onSelect={(sel) => {
          setCreating(false);
          setSelected(sel);
        }}
        onNewPage={startNewPage}
      />

      <section aria-label="Page" className="flex min-w-0 flex-1 flex-col">
        {!selected ? (
          <div className="flex flex-1 items-center justify-center px-6 py-10 text-center">
            <p className="font-body text-sm text-text-secondary">
              {canWrite
                ? 'Select a page, or create one from the tree.'
                : 'Select a page to read it. An administrator can add and edit wiki pages.'}
            </p>
          </div>
        ) : (
          <>
            <div className="relative flex flex-wrap items-center gap-2 border-b border-border px-3 py-2">
              <div className="flex min-w-0 flex-1 flex-wrap items-center gap-1 font-body text-xs text-text-muted">
                {crumbs.map((part, i) => (
                  <span key={`${part}-${i}`} className="flex items-center gap-1">
                    {i > 0 ? <span aria-hidden="true">›</span> : null}
                    <span className="truncate text-text-secondary">{part}</span>
                  </span>
                ))}
                {dirty ? (
                  <span className="ml-1 rounded bg-paper-200 px-1.5 py-0.5 text-[10px] uppercase tracking-wide text-text-muted">
                    Unsaved changes
                  </span>
                ) : null}
              </div>
              <label className="flex items-center gap-2 font-body text-sm text-text-primary">
                <Switch
                  checked={draftMustFollow}
                  disabled={!canWrite}
                  onCheckedChange={(checked) => {
                    setDraftMustFollow(checked);
                    setDirty(true);
                  }}
                  aria-label="Must follow"
                />
                Must follow
              </label>
              <Popover>
                <PopoverTrigger asChild>
                  <button
                    type="button"
                    aria-label="Page info"
                    title="Page info"
                    className="rounded p-1.5 text-text-muted hover:bg-paper-200 hover:text-text-primary"
                  >
                    <Info className="size-4" />
                  </button>
                </PopoverTrigger>
                <PopoverContent align="end" className="w-80 space-y-3">
                  <div>
                    <label
                      htmlFor={`${idPrefix}-desc`}
                      className="font-body text-xs font-medium text-text-secondary"
                    >
                      Description for agents
                    </label>
                    <input
                      id={`${idPrefix}-desc`}
                      value={draftDescription}
                      disabled={!canWrite}
                      placeholder="When should an agent read this page?"
                      onChange={(e) => {
                        setDraftDescription(e.target.value);
                        setDirty(true);
                      }}
                      className="mt-1 w-full rounded border border-border bg-surface px-2 py-1.5 font-body text-sm outline-none focus-visible:ring-2 focus-visible:ring-accent disabled:opacity-60"
                    />
                  </div>
                  <p className="font-body text-xs text-text-muted">
                    Path:{' '}
                    {selected.scope.kind === 'global'
                      ? `global/${selected.path}`
                      : `${selected.nodeName}/.coppice/wiki/${selected.path}`}
                  </p>
                  {canWrite && !creating ? (
                    <div className="text-right">
                      <Button
                        type="button"
                        variant="ghost"
                        className="text-danger hover:text-danger"
                        onClick={() => void deletePage()}
                        disabled={remove.isPending}
                      >
                        Delete page
                      </Button>
                    </div>
                  ) : null}
                </PopoverContent>
              </Popover>
              {canWrite ? (
                <Button
                  type="button"
                  onClick={() => void save()}
                  disabled={upsert.isPending || !dirty}
                >
                  Save page
                </Button>
              ) : null}
            </div>

            {!canWrite ? (
              <p className="border-b border-border px-3 py-2 font-body text-xs text-text-secondary">
                Read-only. An administrator can add and edit wiki pages.
              </p>
            ) : null}

            {pageQuery.isLoading && !creating ? (
              <p className="px-4 py-6 font-body text-sm text-text-muted">Loading page…</p>
            ) : (
              <div className="flex min-h-0 flex-1 flex-col">
                <MarkdownEditor
                  value={draftBody}
                  onChange={(next) => {
                    setDraftBody(next);
                    setDirty(true);
                  }}
                  title={draftTitle}
                  onTitleChange={(next) => {
                    setDraftTitle(next);
                    setDirty(true);
                  }}
                  disabled={!canWrite}
                  minHeight={280}
                  aria-label="Page content"
                  className="min-h-0 flex-1 rounded-none border-0"
                />
                {selected.scope.kind === 'repo' ? (
                  <p className="border-t border-border px-3 py-2 font-body text-xs text-text-muted">
                    Saved to {selected.nodeName}/.coppice/wiki/. Commit the file to share and
                    version it.
                  </p>
                ) : null}
              </div>
            )}
          </>
        )}
      </section>
    </div>
  );
}
