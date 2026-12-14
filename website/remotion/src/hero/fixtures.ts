import { getChangeKey, parseDiff } from 'react-diff-view';
import {
  DESIGN_OPTIONS,
  DESIGN_SET_TITLE,
  RECOMMENDED_OPTION_ID,
} from '../../../../e2e/screenshot/design-options.mjs';
import type { DesignSet } from '../../../../web/src/lib/schemas/design';
import type { Ticket } from '../../../../web/src/features/board/useTickets';
import type { TicketStatus } from '../../../../web/src/features/board/columns';
import type { Agent } from '../../../../web/src/features/agents/useAgents';
import type { Repo } from '../../../../web/src/lib/schemas/repo';
import type { Connector } from '../../../../web/src/lib/schemas/connector';
import { NAMED_CONNECTORS } from './connectors';

export const STAMP = '2026-06-01T12:00:00.000Z';
export const BOARD_ID = 'boardhero0001';
export const REPO_ID = 'repohero0001';
export const STORY_ID = 'ticketdark01';
export const USER_ID = 'userhero0001';
export const DESIGN_SET_ID = 'dset00000001';
export const PLAN_RUN_ID = 'runplan00001';
export const HEAD_SHA = 'a1b2c3d4e5';
export const WORKTREE = 'workspaces/dark-mode-toggle';
export const BRANCH = 'agent/dark-mode';
export const FILE_PATH = 'src/settings/ThemeToggle.tsx';

export const CLAUDE_ID = 'agentclaude01';
export const CODEX_ID = 'agentcodex01';
export const CURSOR_ID = 'agentcursor1';

const PLAN_MARKDOWN = `## Plan

### Approach
Build design option A: a switch in the Settings row. Keep the choice on this machine and apply it through the theme hook the rest of the app already uses.

### Steps
- [ ] Add the Settings toggle
- [ ] Use the existing theme hook
- [ ] Add a settings test

### Risks
None.

### Out of scope
A new color palette.`;

export const THEME_PATCH = `diff --git a/${FILE_PATH} b/${FILE_PATH}
index 1111111..2222222 100644
--- a/${FILE_PATH}
+++ b/${FILE_PATH}
@@ -1,5 +1,8 @@
 import { useTheme } from '../theme/useTheme';
 
 export function ThemeToggle() {
-  return null;
+  const { theme, setTheme } = useTheme();
+  return (
+    <button type="button">Dark mode</button>
+  );
 }
`;

export const THEME_BEFORE = `import { useTheme } from '../theme/useTheme';

export function ThemeToggle() {
  return null;
}
`;

function commentChangeKey(): string {
  const file = parseDiff(THEME_PATCH)[0];
  const change = file?.hunks
    .flatMap((hunk) => hunk.changes)
    .find((item) => item.content.includes('useTheme()'));
  if (!change) return 'I4';
  return getChangeKey(change);
}

export const COMMENT_CHANGE_KEY = commentChangeKey();

type DesignSource = {
  id: string;
  title: string;
  entry: string;
  html: string;
  files?: { path: string; content: string }[];
};

const designSources = DESIGN_OPTIONS as DesignSource[];

export const designFiles = new Map<string, string>();
for (const option of designSources) {
  designFiles.set(option.entry, option.html);
  for (const file of option.files ?? []) designFiles.set(file.path, file.content);
}

const labels = ['A', 'B', 'C'] as const;

export const designSet: DesignSet = {
  id: DESIGN_SET_ID,
  title: DESIGN_SET_TITLE,
  kind: 'ui',
  runId: PLAN_RUN_ID,
  options: designSources.map((option, index) => ({
    id: option.id,
    title: option.title,
    entry: option.entry,
    label: labels[index] ?? 'A',
    displayTitle: option.title,
  })),
  chosen: null,
  recommended: {
    id: RECOMMENDED_OPTION_ID,
    title: designSources[0]?.title ?? DESIGN_SET_TITLE,
    label: 'A',
    displayTitle: designSources[0]?.title ?? DESIGN_SET_TITLE,
  },
  recommendedReason: 'A switch matches the other Settings rows.',
  selected: null,
  superseded: false,
  fromPlanRun: true,
  fromChat: false,
  inherited: false,
  choice: { mode: 'update_plan', planOutOfDate: false },
};

function agent(
  id: string,
  name: (typeof NAMED_CONNECTORS)[number],
  role: string,
  connector: string,
): Agent {
  return {
    id,
    name,
    role,
    responsibilities: [],
    systemPrompt: '',
    connector,
    model: null,
    modelProvider: null,
    health: 'healthy',
    enabled: true,
    createdAt: STAMP,
    updatedAt: STAMP,
    connectorTurnedOn: { id: connector, displayName: name },
  };
}

export const agents: Agent[] = [
  agent(CLAUDE_ID, 'Claude Code', 'PM', 'claude-code'),
  agent(CODEX_ID, 'Codex', 'Frontend Engineer', 'codex'),
  agent(CURSOR_ID, 'Cursor', 'QA', 'cursor'),
];

export const agentsById = new Map(agents.map((item) => [item.id, item.name]));

const connector = (
  id: string,
  displayName: string,
): Connector => ({
  id,
  displayName,
  console: 'structured',
  caps: { readOnlyTools: true, chatResume: true },
  enabled: true,
  readiness: 'ready',
});

/** Cached for the drawer. The tour does not open a connector list. */
export const connectors: Connector[] = [
  connector('claude-code', 'Claude Code'),
  connector('codex', 'Codex'),
  connector('cursor', 'Cursor'),
  connector('kilo-code', 'Kilo Code'),
  connector('opencode', 'OpenCode'),
  connector('copilot', 'GitHub Copilot'),
  connector('qwen-code', 'Qwen Code'),
  connector('kimi', 'Kimi Code'),
  connector('grok', 'Grok'),
];

export const repo: Repo = {
  id: REPO_ID,
  name: 'awesome-app',
  localPath: 'awesome-app',
  remoteUrl: null,
  defaultBranch: 'main',
  verificationStatus: 'ready',
  verificationError: null,
  lastVerifiedAt: STAMP,
  forgeTokenConfigured: false,
  createdAt: STAMP,
  updatedAt: STAMP,
};

export const board = {
  id: BOARD_ID,
  name: 'awesome-app',
  slug: 'awesome-app',
  createdAt: STAMP,
};

export const reviewCapacity = {
  name: 'awesome-app',
  nameLabel: 'Name',
  reviewCap: null,
  countInReview: false,
  waitingOnReview: null,
  boardSettingsLabel: 'Board settings',
  reviewCapLabel: 'Review cap',
  reviewCapHint: 'How many tickets can wait for your review at once. Leave it empty for no cap.',
  countInReviewLabel: 'Also count In Review',
  reviewCapInvalid: 'Enter a whole number of 1 or more, or leave it empty for no cap.',
  defaultRepoId: REPO_ID,
};

export const gitInfo = {
  ticketBranch: BRANCH,
  worktreePath: WORKTREE,
  worktreeExists: true,
  defaultBranch: 'main',
  branches: ['main', BRANCH],
  remoteUrl: null,
  canCreatePr: false,
  forgeTokenConfigured: false,
  gitState: 'not_merged' as const,
};

const approvedPlan = {
  planId: 'plan00000001',
  markdown: PLAN_MARKDOWN,
  steps: ['Add the Settings toggle', 'Use the existing theme hook', 'Add a settings test'],
  criteriaCommitSha: HEAD_SHA,
  criteria: [
    {
      text: 'Settings shows a dark mode switch',
      status: 'met' as const,
      evidence: 'Opened Settings and toggled the switch.',
    },
    {
      text: 'The choice stays on this machine',
      status: 'met' as const,
      evidence: 'Reloaded Settings and the switch stayed on.',
    },
    {
      text: 'A settings test covers the toggle',
      status: 'met' as const,
      evidence: 'The settings test switches the theme and reloads.',
    },
  ],
};

function baseTicket(partial: Pick<Ticket, 'id' | 'title' | 'status'> & Partial<Ticket>): Ticket {
  return {
    boardId: BOARD_ID,
    description: partial.description ?? '',
    createdBy: 'operator',
    createdAt: STAMP,
    updatedAt: STAMP,
    lastActivityAt: STAMP,
    priority: 'medium',
    ...partial,
  };
}

const supporting: Ticket[] = [
  ['Remember the last open settings tab', 'backlog', 'low', CLAUDE_ID],
  ['Choose the theme tokens the toggle should read', 'plan_review', 'medium', CLAUDE_ID],
  ['List the screens that follow the theme', 'plan_review', 'low', CLAUDE_ID],
  ['Keep the theme choice on this machine', 'ready', 'medium', CODEX_ID],
  ['Tighten spacing on the settings form', 'in_progress', 'high', CODEX_ID, true],
  ['Shorten the settings form on a laptop', 'in_progress', 'medium', CODEX_ID],
  ['Match the settings labels to the theme names', 'in_progress', 'low', CODEX_ID],
  ['Review the settings page at a narrow width', 'in_review', 'medium', CURSOR_ID],
  ['Cover theme switching with a smoke test', 'in_qa', 'medium', CURSOR_ID],
  ['Read the settings page with a screen reader', 'in_qa', 'medium', CURSOR_ID],
  ['Check contrast of the theme control', 'wait_for_final_review', 'medium', CURSOR_ID],
  ['Restore the last used theme after reload', 'ready', 'medium', CODEX_ID],
  ['Publish the theme token notes', 'done', 'low', CODEX_ID],
  ['Record where the theme choice is stored', 'done', 'low', CLAUDE_ID],
].map(([title, status, priority, assignee, live], index) =>
  baseTicket({
    id: `sup${String(index + 1).padStart(9, '0')}`,
    title: String(title),
    status: status as TicketStatus,
    priority: String(priority),
    assigneeAgentId: String(assignee),
    hasActiveRun: Boolean(live),
    skipPlanning: status !== 'backlog' && status !== 'plan_review',
    hasPlan: status === 'plan_review',
    pendingPlan:
      status === 'plan_review'
        ? { planId: 'plan00000002', revision: 1, markdown: PLAN_MARKDOWN, changeRequests: [] }
        : undefined,
  }),
);

export function storyTicket(status: TicketStatus, assigneeId: string, live: boolean): Ticket {
  const planning = status === 'plan_review';
  const done = status === 'done';
  const pastPlan = status !== 'backlog' && status !== 'plan_review';
  return baseTicket({
    id: STORY_ID,
    repoId: pastPlan ? REPO_ID : undefined,
    title: 'Add a dark mode toggle to Settings',
    description: 'Add a dark mode switch to Settings. Keep the choice on this machine.',
    status,
    priority: 'high',
    assigneeAgentId: assigneeId,
    hasActiveRun: live,
    skipPlanning: false,
    hasPlan: planning || pastPlan,
    planApproved: pastPlan,
    latestPlanRunStatus: planning || pastPlan ? 'succeeded' : null,
    pendingPlan: planning
      ? { planId: 'plan00000001', revision: 1, markdown: PLAN_MARKDOWN, changeRequests: [] }
      : undefined,
    approvedPlan: pastPlan ? approvedPlan : undefined,
    branchName: pastPlan ? BRANCH : undefined,
    humanReview: done
      ? {
          headSha: HEAD_SHA,
          shortSha: HEAD_SHA.slice(0, 7),
          stale: false,
          merged: false,
          gitState: 'not_merged',
          acceptedByCoppice: false,
          commentIds: [],
          runIds: [],
        }
      : undefined,
    reviewerBrief: pastPlan
      ? {
          howItWorks: 'Settings uses the theme hook the rest of the app already uses.',
          changesFromPlan: null,
          lookHereFirst: FILE_PATH,
          commitSha: HEAD_SHA,
        }
      : undefined,
  });
}

export const supportingTickets = supporting;

export const planCacheTicket = storyTicket('plan_review', CLAUDE_ID, false);
export const reviewCacheTicket = storyTicket('wait_for_final_review', CURSOR_ID, false);

export function assigneeForColumn(column: number): string {
  if (column < 2.5) return CLAUDE_ID;
  if (column < 3.5) return CODEX_ID;
  return CURSOR_ID;
}

export const diffSummary = {
  baseBranch: 'main',
  baseSha: 'b0b0b0b0b0',
  headSha: HEAD_SHA,
  headBranch: BRANCH,
  files: [
    {
      path: FILE_PATH,
      status: 'modified',
      additions: 4,
      deletions: 1,
    },
  ],
};

export const worktrees = [
  {
    path: WORKTREE,
    branch: BRANCH,
    headSha: HEAD_SHA,
    ticketId: STORY_ID,
    ticketTitle: 'Add a dark mode toggle to Settings',
  },
];

export const branches = {
  defaultBranch: 'main',
  branches: ['main', BRANCH],
};
