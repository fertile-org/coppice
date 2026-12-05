import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { apiFetch } from '../../lib/api';
import {
  wikiPageSchema,
  wikiTreeSchema,
  type WikiPage,
  type WikiScope,
  type WikiTree,
} from '../../lib/schemas/wiki';

const treeKey = ['wiki', 'tree'] as const;

function pageKey(scope: WikiScope, path: string) {
  return ['wiki', 'page', scope.kind, scope.repoId ?? '', path] as const;
}

function scopeParams(scope: WikiScope) {
  const params = new URLSearchParams({ scope: scope.kind });
  if (scope.kind === 'repo' && scope.repoId) {
    params.set('repoId', scope.repoId);
  }
  return params;
}

export async function fetchWikiTree(): Promise<WikiTree> {
  const response = await apiFetch('/api/wiki/tree');
  return wikiTreeSchema.parse(await response.json());
}

export async function fetchWikiPage(scope: WikiScope, path: string): Promise<WikiPage> {
  const params = scopeParams(scope);
  params.set('path', path);
  const response = await apiFetch(`/api/wiki/page?${params.toString()}`);
  return wikiPageSchema.parse(await response.json());
}

export function useWikiTree() {
  return useQuery({
    queryKey: treeKey,
    queryFn: fetchWikiTree,
  });
}

export function useWikiPage(scope: WikiScope | null, path: string | null) {
  return useQuery({
    queryKey: scope && path ? pageKey(scope, path) : ['wiki', 'page', 'none'],
    queryFn: () => fetchWikiPage(scope!, path!),
    enabled: Boolean(scope && path),
  });
}

export function useUpsertWikiPage() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: async (input: {
      scope: WikiScope;
      path: string;
      title: string;
      mustFollow: boolean;
      description: string;
      body: string;
    }) => {
      const response = await apiFetch('/api/wiki/page', {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          scope: input.scope.kind,
          repoId: input.scope.repoId,
          path: input.path,
          title: input.title,
          mustFollow: input.mustFollow,
          description: input.description,
          body: input.body,
        }),
      });
      return wikiPageSchema.parse(await response.json());
    },
    onSuccess: (page) => {
      void queryClient.invalidateQueries({ queryKey: treeKey });
      void queryClient.invalidateQueries({
        queryKey: pageKey(page.scope, page.path),
      });
    },
  });
}

export function useDeleteWikiPage() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: async (input: { scope: WikiScope; path: string }) => {
      const params = scopeParams(input.scope);
      params.set('path', input.path);
      await apiFetch(`/api/wiki/page?${params.toString()}`, { method: 'DELETE' });
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: treeKey });
    },
  });
}

export function useReorderWiki() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: async (input: {
      scope: WikiScope;
      parent: string;
      orderedNames: string[];
    }) => {
      await apiFetch('/api/wiki/reorder', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          scope: input.scope.kind,
          repoId: input.scope.repoId,
          parent: input.parent,
          orderedNames: input.orderedNames,
        }),
      });
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: treeKey });
    },
  });
}
