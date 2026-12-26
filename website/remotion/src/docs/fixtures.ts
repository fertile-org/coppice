import type { AgentRun } from '../../../../web/src/lib/schemas/agentRun';
import type { Comment } from '../../../../web/src/features/tickets/useTicket';
import type { ChatMessage, ChatSession } from '../../../../web/src/lib/schemas/chat';
import type { KnowledgeItem } from '../../../../web/src/lib/schemas/knowledge';
import type { MarketplaceEntry, MarketplaceSource } from '../../../../web/src/lib/schemas/marketplace';
import type { Plugin, PluginDir } from '../../../../web/src/lib/schemas/plugin';
import {
  BOARD_ID,
  CLAUDE_ID,
  CODEX_ID,
  CURSOR_ID,
  PLAN_RUN_ID,
  REPO_ID,
  STORY_ID,
  USER_ID,
  agents,
  storyTicket,
} from '../hero/fixtures';

const STAMP = '2026-12-24T12:00:00.000Z';
import {
  CHAT_MSG_AGENT,
  CHAT_MSG_HUMAN,
  CHAT_SESSION_ID,
  COMMENT_1,
  COMMENT_2,
  KNOW_PENDING_1,
  KNOW_PENDING_2,
  KNOW_PENDING_3,
  PLUGIN_DIR_ID,
  PLUGIN_INSTALLED,
  RUN_BUILD_ID,
  RUN_QA_ID,
  SIGN_IN_ID,
  SOURCE_COPPICE,
  SOURCE_TEAM,
} from './ids';

export const SIGN_IN_HOST = 'docs.awesome-app.example';
export const SIGN_IN_URL = `https://${SIGN_IN_HOST}/login`;

export const agentPresets = {
  items: [
    {
      id: 'presetpm0001',
      key: 'pm',
      role: 'PM',
      responsibilities: ['Write the plan', 'Ask clarifying questions'],
      systemPromptTemplate: 'You write the plan for a ticket and wait for approval.',
    },
    {
      id: 'presettech01',
      key: 'tech-lead',
      role: 'Technical Lead',
      responsibilities: ['Check the plan against the code'],
      systemPromptTemplate: 'You review the approved plan against the repository.',
    },
    {
      id: 'presetfront1',
      key: 'frontend',
      role: 'Frontend Engineer',
      responsibilities: ['Implement the UI change'],
      systemPromptTemplate: 'You implement the approved plan in the ticket worktree.',
    },
  ],
};

export const modelProviders = { items: [{ id: 'cursor' }, { id: 'anthropic' }] };

export const cursorModels = {
  items: [
    { id: 'auto', name: 'Auto' },
    { id: 'composer-2.5', name: 'Composer 2.5' },
    { id: 'composer-2', name: 'Composer 2' },
  ],
};

export const claudeModels = {
  items: [
    { id: 'sonnet', name: 'Sonnet' },
    { id: 'opus', name: 'Opus' },
  ],
};

export const docsAgents = agents.map((agent) =>
  agent.id === CLAUDE_ID
    ? {
        ...agent,
        model: 'sonnet',
        modelProvider: 'anthropic',
        presetSource: 'pm',
        responsibilities: ['Write the plan', 'Ask clarifying questions'],
        systemPrompt: 'You write the plan for a ticket and wait for approval.',
      }
    : agent.id === CURSOR_ID
      ? {
          ...agent,
          model: 'composer-2.5',
          modelProvider: 'cursor',
          presetSource: 'qa',
          responsibilities: ['Verify the change against the plan'],
          systemPrompt: 'You verify the ticket and attach evidence.',
        }
      : {
          ...agent,
          model: null,
          modelProvider: null,
          presetSource: 'frontend',
          responsibilities: ['Implement the UI change'],
          systemPrompt: 'You implement the approved plan in the ticket worktree.',
        },
);

function knowledgeItem(
  id: string,
  title: string,
  content: string,
  knowledgeType: KnowledgeItem['knowledgeType'],
): KnowledgeItem {
  return {
    id,
    version: 1,
    status: 'pending',
    revisionId: `${id.slice(0, 11)}r`,
    revisionNumber: 1,
    activeRevisionId: null,
    scope: 'board',
    boardId: BOARD_ID,
    boardName: 'awesome-app',
    agentId: CLAUDE_ID,
    agentName: 'Claude Code',
    knowledgeType,
    title,
    content,
    sourceType: 'ticket',
    sourceId: STORY_ID,
    sourceRunId: PLAN_RUN_ID,
    confidence: 'high',
    approvedBy: null,
    approvedAt: null,
    approvalMode: null,
    policyDecision: null,
    policyReason: null,
    rejectionReason: null,
    expiresAt: null,
    supersedesItemId: null,
    supersededBy: null,
    staleAt: null,
    compactionBatchId: null,
    compactionAgentId: null,
    compactionAgentName: null,
    sourceTicketIds: [STORY_ID],
    usageCount: 0,
    openFlagCount: 0,
    lastUsedAt: null,
    createdAt: '2026-12-20T12:00:00.000Z',
    updatedAt: '2026-12-20T12:00:00.000Z',
    webCitations: [],
  };
}

export const pendingKnowledge: KnowledgeItem[] = [
  knowledgeItem(
    KNOW_PENDING_1,
    'Settings theme controls use the existing theme hook',
    'A dark mode toggle in Settings uses the theme hook the rest of the app already uses. Keep the control from storing its own theme.',
    'architecture_rule',
  ),
  knowledgeItem(
    KNOW_PENDING_2,
    'Keep the theme choice on this machine',
    'The Settings switch writes the theme on this computer. A reload should keep the same choice.',
    'human_preference',
  ),
  knowledgeItem(
    KNOW_PENDING_3,
    'Cover the theme switch with a settings test',
    'The settings test toggles dark mode and reloads the page.',
    'test_command',
  ),
];

export const compactionStatus = {
  state: 'idle' as const,
  configured: true,
  agent: { id: CLAUDE_ID, name: 'Claude Code', enabled: true, connector: 'claude-code' },
  queuedCount: 0,
  blockedCount: 0,
  oldestQueuedAt: null,
  oldestPendingAt: '2026-12-24T12:00:00.000Z',
  activeBatch: null,
  lastBatch: null,
  nextScheduledAt: null,
  intervalSecs: 86400,
  batchMaxTickets: 8,
};

export const knowledgeSettings = {
  compactionAgentId: CLAUDE_ID,
  compactionAgent: { id: CLAUDE_ID, name: 'Claude Code', enabled: true, connector: 'claude-code' },
  readOnlyConnectors: [{ id: 'claude-code', displayName: 'Claude Code' }],
};

export const wikiTree = {
  nodes: [
    {
      scope: { kind: 'global' as const },
      name: 'Workspace',
      children: [
        {
          kind: 'page' as const,
          path: 'settings-theme.md',
          title: 'Settings theme',
          mustFollow: true,
        },
      ],
    },
  ],
};

export const pluginDirs: PluginDir[] = [
  { id: PLUGIN_DIR_ID, path: 'plugins', position: 0, isDefault: true },
];

export const installedPlugins: Plugin[] = [
  {
    id: PLUGIN_INSTALLED,
    pluginDirId: PLUGIN_DIR_ID,
    relPath: 'review-checklist',
    name: 'review-checklist',
    version: '1.0.0',
    description: 'Adds a final review skill for ticket diffs.',
    source: 'local',
    gitUrl: null,
    gitRef: null,
    gitCommit: null,
    status: 'ok',
    error: null,
    enabled: true,
    skills: [
      {
        name: 'final-review',
        description: 'Walk the diff before Accept.',
        relPath: 'skills/final-review/SKILL.md',
        error: null,
        enabled: true,
      },
    ],
    mcpServers: [],
    settings: [],
    unsupported: [],
    marketplace: null,
    external: null,
    gitRoot: null,
    agentAccess: 'all',
    agentIds: [],
    builderMade: false,
    publishTarget: null,
  },
];

export const marketplaceSources: MarketplaceSource[] = [
  {
    id: SOURCE_COPPICE,
    name: 'coppice',
    kind: 'builtin',
    gitUrl: null,
    gitRef: null,
    commitSha: null,
    refreshedAt: STAMP,
    lastError: null,
    position: 0,
  },
  {
    id: SOURCE_TEAM,
    name: 'awesome-app',
    kind: 'git',
    gitUrl: 'https://git.awesome-app.example/plugins.git',
    gitRef: 'main',
    commitSha: 'c0ffee1234ab',
    refreshedAt: STAMP,
    lastError: null,
    position: 1,
  },
];

function entry(
  sourceId: string,
  sourceName: string,
  name: string,
  description: string,
  category: string,
): MarketplaceEntry {
  return {
    sourceId,
    sourceName,
    name,
    description,
    version: '1.2.0',
    kind: 'path',
    installable: true,
    category,
    installedPluginId: null,
    updateAvailable: false,
  };
}

export const marketplaceEntries: Record<string, MarketplaceEntry[]> = {
  [SOURCE_COPPICE]: [
    entry(SOURCE_COPPICE, 'coppice', 'review-checklist', 'Adds a final review skill for ticket diffs.', 'review'),
    entry(SOURCE_COPPICE, 'coppice', 'docs-search', 'Lets an agent search the workspace wiki.', 'docs'),
    entry(SOURCE_COPPICE, 'coppice', 'theme-preview', 'Captures Settings screenshots during QA.', 'qa'),
    entry(SOURCE_COPPICE, 'coppice', 'commit-notes', 'Writes a short note after each successful run.', 'workflow'),
  ],
  [SOURCE_TEAM]: [
    entry(SOURCE_TEAM, 'awesome-app', 'settings-lint', 'Checks Settings copy against the wiki.', 'lint'),
    entry(SOURCE_TEAM, 'awesome-app', 'board-report', 'Summarises tickets waiting on a person.', 'workflow'),
  ],
};

export const chatSession: ChatSession = {
  id: CHAT_SESSION_ID,
  boardId: BOARD_ID,
  ownerUserId: USER_ID,
  agentId: CLAUDE_ID,
  repoId: REPO_ID,
  parentSessionId: null,
  status: 'active',
  lastMessagePreview: 'Sign in to docs.awesome-app.example so I can read the staging notes.',
  lastMessageAt: STAMP,
  lastMessageRole: 'agent',
  hasActiveRun: false,
  activeRunId: null,
  title: 'Staging notes',
  createdAt: STAMP,
  updatedAt: STAMP,
};

export const chatMessages: ChatMessage[] = [
  {
    id: CHAT_MSG_HUMAN,
    sessionId: CHAT_SESSION_ID,
    seq: 1,
    role: 'human',
    body: 'Open the staging notes and list the Settings tickets.',
    agentRunId: null,
    actionMetadata: null,
    attachmentIds: [],
    attachments: [],
    createdAt: STAMP,
  },
  {
    id: CHAT_MSG_AGENT,
    sessionId: CHAT_SESSION_ID,
    seq: 2,
    role: 'agent',
    body: 'The staging notes need a sign-in. Open the browser, sign in, then choose Done.',
    agentRunId: null,
    actionMetadata: {
      proposals: [
        {
          id: SIGN_IN_ID,
          type: 'browser_sign_in',
          status: 'pending',
          summary: 'Sign in to docs.awesome-app.example',
          reason: 'The staging notes are behind a login.',
          url: SIGN_IN_URL,
          host: SIGN_IN_HOST,
          tabId: 'tab-docs-1',
        },
      ],
    },
    attachmentIds: [],
    attachments: [],
    createdAt: STAMP,
  },
];

export const chatUsage = {
  key: CHAT_SESSION_ID,
  runs: 1,
  runsWithUsage: 1,
  runsNotReported: 0,
  partialRuns: 0,
  tokens: { input: 820, cacheRead: 0, cacheWrite: 0, output: 140, reasoning: 0 },
  subagentTokens: 0,
};

export const ticketComments: Comment[] = [
  {
    id: COMMENT_1,
    ticketId: STORY_ID,
    authorType: 'human',
    body: 'Keep the switch on the Settings row. Do not add a new palette.',
    intent: 'comment',
    mentions: [],
    attachmentIds: [],
    attachments: [],
    createdAt: STAMP,
  },
  {
    id: COMMENT_2,
    ticketId: STORY_ID,
    authorType: 'agent',
    authorId: CLAUDE_ID,
    body: 'Plan is ready. Option A puts the switch on the Settings row.',
    intent: 'comment',
    mentions: [],
    attachmentIds: [],
    attachments: [],
    createdAt: STAMP,
  },
];

function run(
  id: string,
  jobType: string,
  agentId: string,
  startedAt: string,
): AgentRun {
  return {
    id,
    ticketId: STORY_ID,
    agentId,
    jobType,
    status: 'succeeded',
    sandboxProfileId: 'default',
    worktreePath: 'workspaces/dark-mode-toggle',
    branchName: 'agent/dark-mode',
    startedAt,
    endedAt: STAMP,
    createdAt: startedAt,
    errorMessage: null,
    sessionId: null,
    connector: agentId === CLAUDE_ID ? 'claude-code' : agentId === CODEX_ID ? 'codex' : 'cursor',
    reportedModel: null,
  };
}

export const ticketRuns: AgentRun[] = [
  run(PLAN_RUN_ID, 'plan', CLAUDE_ID, '2026-12-24T10:00:00.000Z'),
  run(RUN_BUILD_ID, 'implement', CODEX_ID, '2026-12-24T10:20:00.000Z'),
  run(RUN_QA_ID, 'qa', CURSOR_ID, '2026-12-24T10:40:00.000Z'),
];

const reportedUsage = {
  status: 'reported' as const,
  tokens: { input: 820, cacheRead: 120, cacheWrite: 0, output: 140, reasoning: 0 },
  subagentTokens: null,
  requestCount: 4,
  subagentCount: 0,
};

export const ticketUsage = {
  runs: ticketRuns.map((item) => ({
    runId: item.id,
    agentId: item.agentId,
    jobType: item.jobType,
    usage: reportedUsage,
  })),
  own: {
    key: STORY_ID,
    runs: 3,
    runsWithUsage: 3,
    runsNotReported: 0,
    partialRuns: 0,
    tokens: { input: 2460, cacheRead: 360, cacheWrite: 0, output: 420, reasoning: 0 },
    subagentTokens: null,
  },
  subtickets: null,
  byAgent: [],
  byJobType: [],
};

export const planQuestions = {
  questions: [
    {
      question: 'Where should the dark mode control sit?',
      choices: ['Settings row', 'Header menu', 'Account page'],
      recommended: 'Settings row',
    },
    {
      question: 'Should the choice follow the system theme?',
      choices: ['This machine only', 'Follow the system'],
      recommended: 'This machine only',
    },
  ],
  answers: ['Settings row', 'This machine only'],
  waiting: false,
  round: 1,
};

export const waitingPlanQuestions = {
  ...planQuestions,
  answers: [],
  waiting: true,
};

export function planReviewTicket(waiting = false) {
  return {
    ...storyTicket('plan_review', CLAUDE_ID, false),
    repoId: REPO_ID,
    planQuestions: waiting ? waitingPlanQuestions : planQuestions,
  };
}

export function backlogTicket() {
  return {
    ...storyTicket('backlog', CLAUDE_ID, false),
    repoId: REPO_ID,
    skipPlanning: false,
    hasPlan: false,
    pendingPlan: undefined,
    latestPlanRunStatus: null,
  };
}

export function reviewTicket() {
  return storyTicket('wait_for_final_review', CURSOR_ID, false);
}

export function cardTicket() {
  return storyTicket('in_progress', CODEX_ID, true);
}

export function doneTicket() {
  return storyTicket('done', CURSOR_ID, false);
}

export const browserTab = {
  id: 'tab-docs-1',
  title: 'Sign in · awesome-app docs',
  url: SIGN_IN_URL,
  loading: false,
  error: null,
  canGoBack: false,
  canGoForward: false,
};

export const browserState = {
  activeTabId: browserTab.id,
  tabs: [browserTab],
  holder: {
    agentName: 'Claude Code',
    contextLabel: 'Chat · Staging notes',
    mode: 'Read only',
  },
  paused: true,
};
