import { QueryClient } from '@tanstack/react-query';
import { AGENTS_QUERY_KEY, AGENT_PRESETS_QUERY_KEY, CONNECTORS_QUERY_KEY } from '../../../../web/src/features/agents/useAgents';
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
import { ticketUsageQueryKey } from '../../../../web/src/features/tickets/useTicketUsage';
import { ticketDependenciesQueryKey } from '../../../../web/src/features/tickets/useTicketDependencies';
import {
  childrenQueryKey,
  commentsQueryKey,
  gitInfoQueryKey,
  ticketQueryKey,
} from '../../../../web/src/features/tickets/useTicket';
import { CHAT_SESSIONS_QUERY_KEY, chatMessagesQueryKey } from '../../../../web/src/features/chat/useChat';
import { chatSessionUsageQueryKey } from '../../../../web/src/features/chat/useChatSessionUsage';
import { MARKETPLACE_ENTRIES_QUERY_KEY, MARKETPLACE_SOURCES_QUERY_KEY } from '../../../../web/src/features/plugins/useMarketplace';
import { PLUGIN_DIRS_QUERY_KEY, PLUGINS_QUERY_KEY } from '../../../../web/src/features/plugins/usePlugins';
import { KNOWLEDGE_QUERY_KEY } from '../../../../web/src/features/knowledge/useKnowledge';
import { applyResolvedTheme } from '../../../../web/src/features/theme/theme';
import type { AgentBrowserState } from '../../../../web/src/lib/desktop';
import {
  BOARD_ID,
  FILE_PATH,
  REPO_ID,
  STORY_ID,
  THEME_BEFORE,
  THEME_PATCH,
  USER_ID,
  WORKTREE,
  board,
  branches,
  connectors,
  designSet,
  diffSummary,
  gitInfo,
  repo,
  reviewCapacity,
  supportingTickets,
  worktrees,
} from '../hero/fixtures';
import {
  agentPresets,
  backlogTicket,
  browserState,
  chatMessages,
  chatSession,
  chatUsage,
  claudeModels,
  compactionStatus,
  cursorModels,
  docsAgents,
  doneTicket,
  installedPlugins,
  knowledgeSettings,
  marketplaceEntries,
  marketplaceSources,
  modelProviders,
  pendingKnowledge,
  planReviewTicket,
  pluginDirs,
  cardTicket,
  reviewTicket,
  ticketComments,
  ticketRuns,
  ticketUsage,
  wikiTree,
} from './fixtures';
import { docsDesignFiles } from './design-html';
import { CHAT_SESSION_ID } from './ids';

type DocsRuntime = {
  kind: DocsTicketKind;
  waitingQuestions: boolean;
};

const runtime: DocsRuntime = { kind: 'plan', waitingQuestions: false };

export function setDocsRuntime(next: Partial<DocsRuntime>) {
  runtime.kind = next.kind ?? runtime.kind;
  runtime.waitingQuestions = next.waitingQuestions ?? runtime.waitingQuestions;
}

export type DocsTicketKind = 'backlog' | 'plan' | 'review' | 'done' | 'card';

const warned = new Set<string>();

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'content-type': 'application/json' },
  });
}

function ticketFor(kind: DocsTicketKind, waitingQuestions = false) {
  if (kind === 'backlog') return backlogTicket();
  if (kind === 'card') return cardTicket();
  if (kind === 'plan') return planReviewTicket(waitingQuestions);
  if (kind === 'done') return doneTicket();
  return reviewTicket();
}

function ticketsFor(kind: DocsTicketKind, waitingQuestions = false) {
  const story = ticketFor(kind, waitingQuestions);
  const others = supportingTickets.filter((ticket) => ticket.status !== story.status || ticket.id !== story.id);
  return [...others, story];
}

function installDesktopBridge() {
  let state: AgentBrowserState = browserState;
  const listeners = new Set<(next: AgentBrowserState) => void>();
  const emit = () => {
    for (const listener of listeners) listener(state);
  };
  window.coppiceDesktop = {
    pickDirectory: async () => null,
    platform: 'linux',
    agentBrowser: {
      getState: async () => state,
      createTab: async (url) => {
        const tab = {
          id: 'tab-docs-1',
          title: 'Sign in · awesome-app docs',
          url: url ?? 'about:blank',
          loading: false,
          error: null,
          canGoBack: false,
          canGoForward: false,
        };
        state = { ...state, activeTabId: tab.id, tabs: [tab] };
        emit();
        return tab;
      },
      closeTab: async () => {
        state = { ...state, activeTabId: null, tabs: [] };
        emit();
        return state;
      },
      selectTab: async () => state.tabs[0] ?? null,
      navigate: async (_tabId, url) => {
        const tab = state.tabs[0];
        if (!tab) return null;
        const next = { ...tab, url };
        state = { ...state, tabs: [next] };
        emit();
        return next;
      },
      goBack: async () => state.tabs[0] ?? null,
      goForward: async () => state.tabs[0] ?? null,
      reload: async () => state.tabs[0] ?? null,
      setBounds: async (bounds) => bounds,
      show: async () => {},
      hide: async () => {},
      clearData: async () => ({ cleared: true, origin: null }),
      takeOver: async () => {
        state = { ...state, paused: true };
        emit();
        return state;
      },
      handBack: async () => {
        state = { ...state, paused: false };
        emit();
        return state;
      },
      onState: (listener) => {
        listeners.add(listener);
        return () => listeners.delete(listener);
      },
    },
  };
}

function installFetch(kind: DocsTicketKind) {
  if (typeof window === 'undefined') return;
  runtime.kind = kind;
  window.fetch = async (input: RequestInfo | URL) => {
    const raw = typeof input === 'string' ? input : input instanceof URL ? input.href : input.url;
    const url = new URL(raw, 'http://docs.local');
    const path = url.pathname;
    const tickets = ticketsFor(runtime.kind, runtime.waitingQuestions);
    const ticket = ticketFor(runtime.kind, runtime.waitingQuestions);
    const design = path.match(/^\/api\/designs\/[^/]+\/files\/(.+)$/);
    if (design) {
      const file = decodeURIComponent(design[1] ?? '');
      const text = docsDesignFiles.get(file);
      if (text !== undefined) {
        const type = file.endsWith('.css') ? 'text/css' : 'text/html';
        return new Response(text, { status: 200, headers: { 'content-type': type } });
      }
    }
    if (path === `/api/boards/${BOARD_ID}/tickets`) return jsonResponse(tickets);
    if (path === '/api/boards') return jsonResponse([board]);
    if (path === `/api/boards/${BOARD_ID}`) return jsonResponse(reviewCapacity);
    if (path === `/api/tickets/${STORY_ID}`) return jsonResponse(ticket);
    if (path === '/api/agents') return jsonResponse({ items: docsAgents, archived: [] });
    if (path === '/api/agent-presets') return jsonResponse(agentPresets);
    if (path === '/api/connectors') return jsonResponse({ items: connectors });
    if (path === '/api/repos') return jsonResponse([repo]);
    if (path === `/api/tickets/${STORY_ID}/designs`) return jsonResponse([designSet]);
    if (path === `/api/tickets/${STORY_ID}/runs`) return jsonResponse({ runs: ticketRuns });
    if (path === `/api/tickets/${STORY_ID}/git-info`) {
      if (runtime.kind === 'backlog') {
        return jsonResponse({
          ticketBranch: null,
          worktreePath: null,
          worktreeExists: false,
          defaultBranch: 'main',
          branches: ['main'],
          remoteUrl: null,
          canCreatePr: false,
          forgeTokenConfigured: false,
          gitState: 'in_review',
        });
      }
      if (runtime.kind === 'plan' || runtime.kind === 'card') {
        return jsonResponse({
          ticketBranch: 'agent/dark-mode',
          worktreePath: 'workspaces/dark-mode-toggle',
          worktreeExists: true,
          defaultBranch: 'main',
          branches: ['main', 'agent/dark-mode'],
          remoteUrl: null,
          canCreatePr: false,
          forgeTokenConfigured: false,
          gitState: 'in_review',
        });
      }
      return jsonResponse(gitInfo);
    }
    if (path === `/api/tickets/${STORY_ID}/comments`) return jsonResponse(ticketComments);
    if (path === `/api/tickets/${STORY_ID}/children`) return jsonResponse([]);
    if (path === `/api/tickets/${STORY_ID}/dependencies`) return jsonResponse([]);
    if (path === `/api/tickets/${STORY_ID}/browser-sign-ins`) return jsonResponse([]);
    if (path === `/api/tickets/${STORY_ID}/usage`) return jsonResponse(ticketUsage);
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
    if (path === '/api/settings/knowledge') return jsonResponse(knowledgeSettings);
    if (path === '/api/knowledge/compaction') return jsonResponse(compactionStatus);
    if (path.match(/^\/api\/knowledge\/[^/]+\/similar$/)) return jsonResponse({ items: [] });
    if (path.match(/^\/api\/knowledge\/[^/]+\/freshness$/)) {
      return jsonResponse({ state: 'uncited', citations: [] });
    }
    if (path.match(/^\/api\/knowledge\/[^/]+\/flags$/)) return jsonResponse({ items: [] });
    if (path === '/api/knowledge') {
      const status = url.searchParams.get('status') ?? 'pending';
      return jsonResponse({
        items: status === 'pending' ? pendingKnowledge : [],
        nextCursor: null,
      });
    }
    if (path === '/api/wiki/tree') return jsonResponse(wikiTree);
    if (path === '/api/plugin-dirs') return jsonResponse(pluginDirs);
    if (path === '/api/plugins') return jsonResponse(installedPlugins);
    if (path === '/api/marketplace/sources') return jsonResponse(marketplaceSources);
    if (path === '/api/marketplace/entries') {
      const source = url.searchParams.get('source') ?? '';
      return jsonResponse(marketplaceEntries[source] ?? []);
    }
    if (path === '/api/chat/sessions') return jsonResponse({ sessions: [chatSession] });
    if (path === `/api/chat/sessions/${CHAT_SESSION_ID}`) return jsonResponse(chatSession);
    if (path === `/api/chat/sessions/${CHAT_SESSION_ID}/messages`) {
      return jsonResponse({ messages: chatMessages });
    }
    if (path === `/api/chat/sessions/${CHAT_SESSION_ID}/usage`) return jsonResponse(chatUsage);
    if (path === `/api/chat/sessions/${CHAT_SESSION_ID}/designs`) return jsonResponse([]);
    if (path.match(/^\/api\/agents\/[^/]+\/plugins$/)) return jsonResponse({ pluginIds: [] });
    if (path.match(/^\/api\/connectors\/[^/]+\/model-providers$/)) return jsonResponse(modelProviders);
    if (path.includes('/model-providers/cursor/models')) return jsonResponse(cursorModels);
    if (path.includes('/models')) return jsonResponse(claudeModels);
    if (path.startsWith('/api/tickets/') && path.endsWith('/qa-evidence')) return jsonResponse([]);
    if (!warned.has(path)) {
      warned.add(path);
      console.warn(`docs fixture fetch: ${path}`);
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

export function installDocsEnvironment(kind: DocsTicketKind = 'plan', waitingQuestions = false) {
  if (typeof window === 'undefined') return;
  runtime.kind = kind;
  runtime.waitingQuestions = waitingQuestions;
  installReducedMotion();
  installDesktopBridge();
  try {
    localStorage.setItem('coppice.sidebar.collapsed', '0');
    localStorage.setItem('coppice.theme', 'dark');
    localStorage.setItem('coppice.codeReview.viewType', 'unified');
    localStorage.setItem('coppice.plugins.guideOpen', '0');
  } catch {
    /* private mode */
  }
  applyResolvedTheme('dark');
  document.documentElement.setAttribute('data-theme', 'dark');
  installFetch(kind);
}

export function createDocsClient(kind: DocsTicketKind = 'plan', waitingQuestions = false): QueryClient {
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

  runtime.kind = kind;
  runtime.waitingQuestions = waitingQuestions;
  const tickets = ticketsFor(kind, waitingQuestions);
  const ticket = ticketFor(kind, waitingQuestions);
  client.setQueryData(BOARDS_QUERY_KEY, [board]);
  client.setQueryData(['tickets', BOARD_ID, false], tickets);
  client.setQueryData(['tickets', BOARD_ID, true], tickets);
  client.setQueryData(ticketQueryKey(STORY_ID), ticket);
  client.setQueryData(AGENTS_QUERY_KEY, { items: docsAgents, archived: [] });
  client.setQueryData(AGENT_PRESETS_QUERY_KEY, agentPresets.items);
  client.setQueryData(['knowledge', 'compaction'], compactionStatus);
  client.setQueryData(CONNECTORS_QUERY_KEY, connectors);
  client.setQueryData(REPOS_QUERY_KEY, [repo]);
  client.setQueryData(reviewCapacityQueryKey(BOARD_ID), reviewCapacity);
  client.setQueryData(designsQueryKey(STORY_ID), [designSet]);
  client.setQueryData(agentRunsQueryKey(STORY_ID), ticketRuns);
  client.setQueryData(commentsQueryKey(STORY_ID), ticketComments);
  client.setQueryData(childrenQueryKey(STORY_ID), []);
  client.setQueryData(ticketDependenciesQueryKey(STORY_ID), []);
  client.setQueryData(['browser-sign-ins', STORY_ID], []);
  client.setQueryData(ticketUsageQueryKey(STORY_ID), ticketUsage);
  client.setQueryData(
    gitInfoQueryKey(STORY_ID),
    kind === 'backlog' || kind === 'plan' || kind === 'card'
      ? {
          ticketBranch: 'agent/dark-mode',
          worktreePath: 'workspaces/dark-mode-toggle',
          worktreeExists: true,
          defaultBranch: 'main',
          branches: ['main', 'agent/dark-mode'],
          remoteUrl: null,
          canCreatePr: false,
          forgeTokenConfigured: false,
          gitState: 'in_review',
        }
      : gitInfo,
  );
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
  client.setQueryData(['settings', 'knowledge'], knowledgeSettings);
  client.setQueryData([...KNOWLEDGE_QUERY_KEY, { status: 'pending' }], {
    pages: [{ items: pendingKnowledge, nextCursor: null }],
    pageParams: [null],
  });
  client.setQueryData(['wiki', 'tree'], wikiTree);
  client.setQueryData(PLUGIN_DIRS_QUERY_KEY, pluginDirs);
  client.setQueryData(PLUGINS_QUERY_KEY, installedPlugins);
  client.setQueryData(MARKETPLACE_SOURCES_QUERY_KEY, marketplaceSources);
  for (const source of marketplaceSources) {
    client.setQueryData([...MARKETPLACE_ENTRIES_QUERY_KEY, source.id], marketplaceEntries[source.id] ?? []);
  }
  client.setQueryData([...CHAT_SESSIONS_QUERY_KEY, null], [chatSession]);
  client.setQueryData([...CHAT_SESSIONS_QUERY_KEY, 'detail', CHAT_SESSION_ID], chatSession);
  client.setQueryData(chatMessagesQueryKey(CHAT_SESSION_ID), { messages: chatMessages });
  client.setQueryData(chatSessionUsageQueryKey(CHAT_SESSION_ID), chatUsage);
  client.setQueryData(['model-providers', 'cursor'], modelProviders.items);
  client.setQueryData(['models', 'cursor', 'cursor'], cursorModels.items);
  client.setQueryData(['models', 'claude-code', 'anthropic'], claudeModels.items);
  return client;
}
