import { QueryClient } from '@tanstack/react-query';
import { AGENTS_QUERY_KEY, CONNECTORS_QUERY_KEY } from '../../../../web/src/features/agents/useAgents';
import { BOARDS_QUERY_KEY } from '../../../../web/src/features/boards/useBoards';
import { reviewCapacityQueryKey } from '../../../../web/src/features/board/useReviewCapacity';
import {
  fileContentQueryKey,
  filePatchQueryKey,
  repoBranchesQueryKey,
  repoDiffQueryKey,
  repoWorktreesQueryKey,
} from '../../../../web/src/features/code/useCodeReview';
import { designsQueryKey } from '../../../../web/src/features/designs/useDesigns';
import { unreadNotificationCountQueryKey } from '../../../../web/src/features/notifications/useNotifications';
import { REPOS_QUERY_KEY } from '../../../../web/src/features/repos/useRepos';
import { agentRunsQueryKey } from '../../../../web/src/features/tickets/useAgentRuns';
import { ticketDependenciesQueryKey } from '../../../../web/src/features/tickets/useTicketDependencies';
import {
  childrenQueryKey,
  commentsQueryKey,
  gitInfoQueryKey,
  ticketQueryKey,
} from '../../../../web/src/features/tickets/useTicket';
import { applyResolvedTheme } from '../../../../web/src/features/theme/theme';
import {
  BOARD_ID,
  FILE_PATH,
  REPO_ID,
  STORY_ID,
  THEME_BEFORE,
  THEME_PATCH,
  USER_ID,
  WORKTREE,
  agents,
  board,
  branches,
  connectors,
  designFiles,
  designSet,
  diffSummary,
  gitInfo,
  repo,
  reviewCapacity,
  planCacheTicket,
  supportingTickets,
  worktrees,
} from './fixtures';

const warned = new Set<string>();

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'content-type': 'application/json' },
  });
}

function installFetch(client: QueryClient) {
  if (typeof window === 'undefined') return;
  const tickets = () =>
    (client.getQueryData(['tickets', BOARD_ID, false]) as unknown[] | undefined) ?? [
      ...supportingTickets,
      planCacheTicket,
    ];
  window.fetch = async (input: RequestInfo | URL) => {
    const raw = typeof input === 'string' ? input : input instanceof URL ? input.href : input.url;
    const path = raw.replace(/^https?:\/\/[^/]+/, '').split('?')[0] ?? '';
    const design = path.match(/^\/api\/designs\/[^/]+\/files\/(.+)$/);
    if (design) {
      const file = decodeURIComponent(design[1] ?? '');
      const text = designFiles.get(file);
      if (text !== undefined) {
        return new Response(text, { status: 200, headers: { 'content-type': 'text/html' } });
      }
    }
    if (path === `/api/boards/${BOARD_ID}/tickets`) return jsonResponse(tickets());
    if (path === '/api/boards') return jsonResponse([board]);
    if (path === `/api/boards/${BOARD_ID}`) return jsonResponse(reviewCapacity);
    if (path === `/api/tickets/${STORY_ID}`) {
      return jsonResponse(client.getQueryData(ticketQueryKey(STORY_ID)) ?? planCacheTicket);
    }
    if (path === '/api/agents') return jsonResponse({ items: agents, archived: [] });
    if (path === '/api/connectors') return jsonResponse({ items: connectors });
    if (path === '/api/repos') return jsonResponse([repo]);
    if (path === `/api/tickets/${STORY_ID}/designs`) return jsonResponse([designSet]);
    if (path === `/api/tickets/${STORY_ID}/runs`) return jsonResponse({ runs: [] });
    if (path === `/api/tickets/${STORY_ID}/git-info`) return jsonResponse(gitInfo);
    if (path.endsWith('/comments')) return jsonResponse([]);
    if (path.endsWith('/children')) return jsonResponse([]);
    if (path.endsWith('/dependencies')) return jsonResponse([]);
    if (path.endsWith('/browser-sign-ins')) return jsonResponse([]);
    if (path === `/api/repos/${REPO_ID}/worktrees`) return jsonResponse({ worktrees });
    if (path === `/api/repos/${REPO_ID}/branches`) return jsonResponse(branches);
    if (path === `/api/repos/${REPO_ID}/diff`) return jsonResponse(diffSummary);
    if (path === `/api/repos/${REPO_ID}/diff/file`) {
      return jsonResponse({ path: FILE_PATH, patch: THEME_PATCH });
    }
    if (path === `/api/repos/${REPO_ID}/diff/file-content`) {
      return jsonResponse({ path: FILE_PATH, side: 'base', content: THEME_BEFORE });
    }
    if (path === '/api/notifications/unread-count') return jsonResponse({ count: 0 });
    if (path.startsWith('/api/notifications')) return jsonResponse({ items: [], nextCursor: null });
    if (!warned.has(path)) {
      warned.add(path);
      console.warn(`hero fixture fetch: ${path}`);
    }
    return jsonResponse([]);
  };
}

function installReducedMotion() {
  const original = window.matchMedia.bind(window);
  window.matchMedia = (query: string) => {
    if (query.includes('prefers-reduced-motion')) {
      return {
        matches: true,
        media: query,
        onchange: null,
        addListener: () => {},
        removeListener: () => {},
        addEventListener: () => {},
        removeEventListener: () => {},
        dispatchEvent: () => false,
      } as MediaQueryList;
    }
    return original(query);
  };
}

export function installHeroEnvironment() {
  if (typeof window === 'undefined') return;
  installReducedMotion();
  try {
    localStorage.setItem('coppice.sidebar.collapsed', '0');
    localStorage.setItem('coppice.theme', 'dark');
    localStorage.setItem('coppice.codeReview.viewType', 'unified');
  } catch {
    /* private mode */
  }
  applyResolvedTheme('dark');
}

export function createHeroClient(): QueryClient {
  const client = new QueryClient({
    defaultOptions: {
      queries: {
        staleTime: Infinity,
        gcTime: Infinity,
        retry: false,
        refetchOnMount: false,
        refetchOnWindowFocus: false,
        refetchOnReconnect: false,
      },
    },
  });

  const tickets = [...supportingTickets, planCacheTicket];
  client.setQueryData(BOARDS_QUERY_KEY, [board]);
  client.setQueryData(['tickets', BOARD_ID, false], tickets);
  client.setQueryData(['tickets', BOARD_ID, true], tickets);
  client.setQueryData(ticketQueryKey(STORY_ID), planCacheTicket);
  client.setQueryData(AGENTS_QUERY_KEY, { items: agents, archived: [] });
  client.setQueryData(CONNECTORS_QUERY_KEY, connectors);
  client.setQueryData(REPOS_QUERY_KEY, [repo]);
  client.setQueryData(reviewCapacityQueryKey(BOARD_ID), reviewCapacity);
  client.setQueryData(designsQueryKey(STORY_ID), [designSet]);
  client.setQueryData(agentRunsQueryKey(STORY_ID), []);
  client.setQueryData(commentsQueryKey(STORY_ID), []);
  client.setQueryData(childrenQueryKey(STORY_ID), []);
  client.setQueryData(ticketDependenciesQueryKey(STORY_ID), []);
  client.setQueryData(['browser-sign-ins', STORY_ID], []);
  client.setQueryData(gitInfoQueryKey(STORY_ID), gitInfo);
  client.setQueryData(unreadNotificationCountQueryKey(USER_ID), { count: 0 });
  client.setQueryData(repoWorktreesQueryKey(REPO_ID), worktrees);
  client.setQueryData(repoBranchesQueryKey(REPO_ID), branches);
  for (const ticketId of [STORY_ID, '']) {
    client.setQueryData(repoDiffQueryKey(REPO_ID, WORKTREE, 'main', ticketId, false), diffSummary);
  }
  client.setQueryData(filePatchQueryKey(REPO_ID, WORKTREE, 'main', FILE_PATH, false), {
    path: FILE_PATH,
    patch: THEME_PATCH,
  });
  client.setQueryData(fileContentQueryKey(REPO_ID, WORKTREE, 'main', FILE_PATH, 'base'), {
    path: FILE_PATH,
    side: 'base',
    content: THEME_BEFORE,
  });
  client.setQueryData(fileContentQueryKey(REPO_ID, WORKTREE, 'main', FILE_PATH, 'head'), {
    path: FILE_PATH,
    side: 'head',
    content: THEME_BEFORE,
  });
  installFetch(client);
  return client;
}
