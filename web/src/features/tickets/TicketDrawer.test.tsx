import '@testing-library/jest-dom/vitest';
import { afterEach, beforeEach, describe, it, expect, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { MemoryRouter, useLocation } from 'react-router-dom';
import { ToastProvider } from '../../components/ToastProvider';
import { ConfirmProvider } from '../../components/ui/confirm-dialog';
import { KeyboardProvider } from '../keyboard/KeyboardProvider';
import { useKeyboardEnvironment } from '../keyboard/useKeyboard';
import { ApiError } from '../../lib/api';
import { PLAN_COPY } from '../plan/copy';
import { TicketDrawer } from './TicketDrawer';
import type { Ticket } from '../board/useTickets';
import type { TicketParentSummary } from '../board/ticketHierarchy';
import type { AgentRun } from '../../lib/schemas/agentRun';
import type { Connector } from '../../lib/schemas/connector';
import type { Agent } from '../agents/useAgents';

const ticketState: { ticket: Ticket; placeholder?: boolean; loading?: boolean } = {
  ticket: {
    id: '00000000-0000-0000-0000-000000000001',
    boardId: '00000000-0000-0000-0000-000000000002',
    title: 'Test ticket',
    description: 'Ticket description',
    status: 'backlog',
    createdBy: 'user',
    createdAt: '2026-06-08T00:00:00.000Z',
    updatedAt: '2026-06-08T00:00:00.000Z',
    lastActivityAt: '2026-06-08T00:00:00.000Z',
  },
};

const agentsState: { agents: Agent[] } = {
  agents: [],
};

const runsState: { runs: AgentRun[] } = {
  runs: [],
};

const childrenState: { children: Ticket[] } = {
  children: [],
};

const ALL_CONNECTORS: Connector[] = [
  {
    id: 'mock',
    displayName: 'Mock',
    console: 'plain',
    caps: { readOnlyTools: true, chatResume: true },
  },
  {
    id: 'cursor',
    displayName: 'Cursor',
    console: 'structured',
    caps: { readOnlyTools: true, chatResume: true },
  },
  {
    id: 'kilo-code',
    displayName: 'Kilo Code',
    console: 'structured',
    caps: { readOnlyTools: false, chatResume: false },
  },
  {
    id: 'opencode',
    displayName: 'OpenCode',
    console: 'openCodeSession',
    caps: { readOnlyTools: false, chatResume: true },
  },
];

const connectorsState: { connectors: Connector[] | undefined } = {
  connectors: ALL_CONNECTORS,
};

vi.mock('../auth/useSession', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../auth/useSession')>()),
  useSession: () => ({
    user: { id: 'user-1', email: 'ada@example.com', role: 'member' },
    loading: false,
    desktopMode: false,
  }),
}));

vi.mock('../agents/useAgents', () => ({
  useConnectors: () => ({ data: connectorsState.connectors }),
  useAgents: () => ({ data: agentsState.agents }),
}));

const archiveMocks = vi.hoisted(() => ({
  archive: vi.fn(),
  unarchive: vi.fn(),
}));

const finalApprove = vi.hoisted(() => vi.fn());
const mergeBranch = vi.hoisted(() => vi.fn());
const approveTicketPlan = vi.hoisted(() => vi.fn());
const gitInfoState = vi.hoisted(() => ({
  current: undefined as
    | {
        ticketBranch: string;
        worktreePath: string;
        worktreeExists: boolean;
        defaultBranch: string;
        branches: string[];
        gitState?: string;
      }
    | undefined,
}));
const reposState = vi.hoisted(() => ({
  data: [] as { id: string; name: string; verificationStatus: string }[],
}));

const runMocks = vi.hoisted(() => ({
  runAgent: vi.fn(),
}));

vi.mock('./useTicket', () => ({
  ticketQueryKey: (ticketId: string) => ['ticket', ticketId],
  useTicket: () => ({
    data: ticketState.loading ? undefined : ticketState.ticket,
    isPlaceholderData: ticketState.placeholder ?? false,
    isLoading: ticketState.loading ?? false,
    isError: false,
    refetch: vi.fn(),
  }),
  statusLabel: (status: string) => status,
  useUpdateTicket: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useUploadAttachment: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useAssignAgent: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useAgents: () => ({ data: [] }),
  useUpdateTicketStatus: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useFinalApprove: () => ({ mutateAsync: finalApprove, isPending: false }),
  useArchiveTicket: () => ({
    mutateAsync: archiveMocks.archive,
    isPending: false,
  }),
  useUnarchiveTicket: () => ({
    mutateAsync: archiveMocks.unarchive,
    isPending: false,
  }),
  useTicketChildren: () => ({ data: childrenState.children }),
  useApproveSplits: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useDismissSplits: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useTicketGitInfo: () => ({
    data: gitInfoState.current,
    isLoading: false,
  }),
  useMergeTicketBranch: () => ({ mutateAsync: mergeBranch, isPending: false }),
  useRebaseTicketBranch: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useResolveConflict: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useRemoveWorktree: () => ({ mutateAsync: vi.fn(), isPending: false }),
  usePushTicketBranch: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useCreateTicketPr: () => ({ mutateAsync: vi.fn(), isPending: false }),
}));

vi.mock('./useAgentRuns', () => ({
  agentRunsQueryKey: (ticketId: string) => ['agent-runs', ticketId],
  useAgentRuns: () => ({ data: runsState.runs, isLoading: false, isError: false }),
  useRunAgent: () => ({ mutateAsync: runMocks.runAgent, isPending: false }),
  useStopRun: () => ({ mutateAsync: vi.fn(), isPending: false }),
  isActiveRunStatus: (status: string) => status === 'running' || status === 'queued',
  agentRunsRefetchInterval: () => false,
  shouldPollRunForReconciliation: (run: AgentRun) =>
    run.status === 'running' || run.status === 'queued' || run.endedAt == null,
}));

vi.mock('../repos/useRepos', () => ({
  useRepos: () => ({ data: reposState.data }),
  usePushDefaultBranch: () => ({ mutateAsync: vi.fn(), isPending: false }),
}));

vi.mock('../plan/approvePlan', () => ({
  approveTicketPlan: (...args: unknown[]) => approveTicketPlan(...args),
}));

vi.mock('../runs/LiveConsole', () => ({
  LiveConsole: () => <div>Live console</div>,
}));

vi.mock('../runs/LiveSession', () => ({
  LiveSession: () => <div>Live session</div>,
}));

vi.mock('../runs/ClaudeLiveConsole', () => ({
  ClaudeLiveConsole: () => <div>Claude live console</div>,
}));

vi.mock('./TicketCommentsTab', () => ({
  TicketCommentsTab: () => <div>Comments</div>,
}));

vi.mock('./TicketDependenciesSection', () => ({
  TicketDependenciesSection: () => null,
}));

vi.mock('./TicketTokens', () => ({
  TicketTokens: ({ onViewRuns }: { onViewRuns?: () => void }) => (
    <button type="button" onClick={onViewRuns}>
      View runs →
    </button>
  ),
}));

function LocationProbe() {
  const location = useLocation();
  return <output data-testid="location-search">{location.search}</output>;
}

function renderDrawer(
  parentTicket: TicketParentSummary | null = null,
  client: QueryClient = new QueryClient(),
) {
  return render(
    <MemoryRouter initialEntries={[`/?ticket=${ticketState.ticket.id}`]}>
      <QueryClientProvider client={client}>
        <ToastProvider>
          <ConfirmProvider>
            <TicketDrawer
              ticketId="00000000-0000-0000-0000-000000000001"
              parentTicket={parentTicket}
              onClose={() => {}}
            />
            <LocationProbe />
          </ConfirmProvider>
        </ToastProvider>
      </QueryClientProvider>
    </MemoryRouter>,
  );
}

function resetShortcutMocks() {
  finalApprove.mockReset();
  finalApprove.mockResolvedValue(undefined);
  mergeBranch.mockReset();
  mergeBranch.mockResolvedValue(undefined);
  approveTicketPlan.mockReset();
  approveTicketPlan.mockResolvedValue(undefined);
  gitInfoState.current = undefined;
  reposState.data = [];
}

describe('TicketDrawer', () => {
  beforeEach(() => {
    resetShortcutMocks();
    runsState.runs = [];
    childrenState.children = [];
    agentsState.agents = [];
    connectorsState.connectors = ALL_CONNECTORS;
    archiveMocks.archive.mockReset();
    archiveMocks.unarchive.mockReset();
    archiveMocks.archive.mockResolvedValue(undefined);
    archiveMocks.unarchive.mockResolvedValue(undefined);
    runMocks.runAgent.mockReset();
    runMocks.runAgent.mockResolvedValue(undefined);
    ticketState.ticket = {
      ...ticketState.ticket,
      status: 'backlog',
      parentTicketId: undefined,
      archivedAt: null,
      hasActiveRun: false,
      splitParent: false,
      splitProgress: undefined,
      assigneeAgentId: undefined,
      repoId: undefined,
    };
  });

  it('hides a stale signed-out health banner once the connector is ready again', () => {
    ticketState.ticket = {
      ...ticketState.ticket,
      assigneeAgentId: '00000000-0000-0000-0000-0000000000a1',
      repoId: '00000000-0000-0000-0000-0000000000r1',
    };
    agentsState.agents = [
      {
        id: '00000000-0000-0000-0000-0000000000a1',
        name: 'Cursor Bot',
        role: 'Developer',
        responsibilities: [],
        systemPrompt: 'x',
        connector: 'cursor',
        health: 'missing_config',
        healthDetail: 'Cursor is signed out. Its sign-in may have expired.',
        enabled: true,
        createdAt: '2026-06-08T00:00:00.000Z',
        updatedAt: '2026-06-08T00:00:00.000Z',
      },
    ];
    connectorsState.connectors = ALL_CONNECTORS.map((connector) =>
      connector.id === 'cursor'
        ? {
            ...connector,
            enabled: true,
            readiness: 'ready',
            signInCommand: 'cursor-agent login',
          }
        : connector,
    );
    reposState.data = [
      {
        id: '00000000-0000-0000-0000-0000000000r1',
        name: 'demo',
        verificationStatus: 'ready',
      },
    ];

    renderDrawer();
    expect(
      screen.queryByText(/Cursor is signed out\. Its sign-in may have expired\./),
    ).toBeNull();
  });

  it('shows a signed-out banner from health while the connector is still out', () => {
    ticketState.ticket = {
      ...ticketState.ticket,
      assigneeAgentId: '00000000-0000-0000-0000-0000000000a1',
      repoId: '00000000-0000-0000-0000-0000000000r1',
    };
    agentsState.agents = [
      {
        id: '00000000-0000-0000-0000-0000000000a1',
        name: 'Cursor Bot',
        role: 'Developer',
        responsibilities: [],
        systemPrompt: 'x',
        connector: 'cursor',
        health: 'missing_config',
        healthDetail: 'Cursor is signed out. Its sign-in may have expired.',
        enabled: true,
        createdAt: '2026-06-08T00:00:00.000Z',
        updatedAt: '2026-06-08T00:00:00.000Z',
      },
    ];
    connectorsState.connectors = ALL_CONNECTORS.map((connector) =>
      connector.id === 'cursor'
        ? {
            ...connector,
            enabled: false,
            readiness: 'found_not_signed_in',
            signInCommand: 'cursor-agent login',
          }
        : connector,
    );
    reposState.data = [
      {
        id: '00000000-0000-0000-0000-0000000000r1',
        name: 'demo',
        verificationStatus: 'ready',
      },
    ];

    renderDrawer();
    expect(
      screen.getByText(/Cursor is signed out\. Its sign-in may have expired\./),
    ).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'How to sign in' })).toBeInTheDocument();
  });

  it('says when new commits arrived after review', () => {
    ticketState.ticket = {
      ...ticketState.ticket,
      status: 'in_review',
      humanReview: {
        headSha: 'abc1234deadbeef',
        shortSha: 'abc1234',
        stale: true,
        gitState: 'changed_after_review' as const,
        acceptedByCoppice: false,
        commentIds: [],
        runIds: [],
      },
    };
    renderDrawer();

    expect(screen.getByText('abc1234').closest('p')).toHaveTextContent(
      'Reviewed at abc1234',
    );
    expect(
      screen.getByText(
        'New commits since your review. Review again before you accept.',
      ),
    ).toBeVisible();
  });

  it('shows Accept only when status is wait_for_final_review', async () => {
    ticketState.ticket = { ...ticketState.ticket, status: 'backlog' };
    const { unmount } = renderDrawer();
    expect(screen.queryByRole('button', { name: 'Accept' })).toBeNull();
    unmount();

    ticketState.ticket = {
      ...ticketState.ticket,
      status: 'wait_for_final_review',
      reviewerBrief: {
        howItWorks: 'Reads the header.',
        lookHereFirst: 'src/parser.rs',
      },
    };
    renderDrawer();
    const headerAccept = screen.getByRole('button', { name: 'Accept' });
    expect(headerAccept).toBeEnabled();
    fireEvent.click(headerAccept);
    expect(finalApprove).not.toHaveBeenCalled();
    const dialog = screen.getByRole('dialog', { name: 'Accept this ticket?' });
    await act(async () => {
      fireEvent.click(within(dialog).getByRole('button', { name: 'Accept' }));
    });
    expect(finalApprove).toHaveBeenCalledTimes(1);
  });

  it('archives an active ticket from the drawer header', async () => {
    renderDrawer();

    fireEvent.click(screen.getByRole('button', { name: 'Archive' }));

    expect(archiveMocks.archive).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole('button', { name: 'Unarchive' })).toBeNull();
  });

  it('disables archive while an agent run is active', () => {
    ticketState.ticket = {
      ...ticketState.ticket,
      hasActiveRun: true,
    };
    renderDrawer();

    expect(screen.getByRole('button', { name: 'Archive' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Archive' })).toHaveAttribute(
      'title',
      'Stop or wait for the active agent run before archiving.',
    );
  });

  it('disables Run Agent while the ticket has a queued or running run', () => {
    ticketState.ticket = {
      ...ticketState.ticket,
      status: 'in_progress',
      assigneeAgentId: '00000000-0000-0000-0000-000000000010',
      repoId: '00000000-0000-0000-0000-000000000011',
      hasActiveRun: true,
    };
    renderDrawer();

    const runButton = screen.getByRole('button', { name: 'Run Agent' });
    expect(runButton).toBeDisabled();
    expect(runButton).toHaveAttribute('title', 'An agent run is already queued or running.');
  });

  it('refetches runs when the ticket has an active run the cached list is missing', () => {
    ticketState.ticket = {
      ...ticketState.ticket,
      status: 'in_progress',
      assigneeAgentId: '00000000-0000-0000-0000-000000000010',
      repoId: '00000000-0000-0000-0000-000000000011',
      hasActiveRun: true,
    };
    runsState.runs = [];
    const client = new QueryClient();
    const invalidate = vi.spyOn(client, 'invalidateQueries');
    renderDrawer(null, client);

    expect(invalidate).toHaveBeenCalledWith({
      queryKey: ['agent-runs', ticketState.ticket.id],
    });
  });

  it('heals a stale hasActiveRun after the only run failed', () => {
    ticketState.ticket = {
      ...ticketState.ticket,
      status: 'in_progress',
      assigneeAgentId: '00000000-0000-0000-0000-000000000010',
      repoId: '00000000-0000-0000-0000-000000000011',
      hasActiveRun: true,
    };
    runsState.runs = [
      {
        id: '00000000-0000-0000-0000-0000000000bb',
        ticketId: ticketState.ticket.id,
        agentId: '00000000-0000-0000-0000-000000000010',
        jobType: 'work_on_ticket',
        status: 'failed',
        sandboxProfileId: 'permissive-default',
        worktreePath: null,
        branchName: null,
        startedAt: '2026-06-08T00:00:00.000Z',
        endedAt: '2026-06-08T00:01:00.000Z',
        createdAt: '2026-06-08T00:00:00.000Z',
        errorMessage: 'boom',
        connector: 'mock',
      },
    ];
    const client = new QueryClient();
    const invalidate = vi.spyOn(client, 'invalidateQueries');
    const { rerender } = renderDrawer(null, client);

    expect(invalidate).toHaveBeenCalledWith({ queryKey: ['ticket', ticketState.ticket.id] });
    expect(invalidate).toHaveBeenCalledWith({
      queryKey: ['agent-runs', ticketState.ticket.id],
    });
    expect(screen.getByRole('button', { name: 'Run Agent' })).toBeDisabled();

    // The ticket refetch reports no active run.
    ticketState.ticket = { ...ticketState.ticket, hasActiveRun: false };
    rerender(
      <MemoryRouter initialEntries={[`/?ticket=${ticketState.ticket.id}`]}>
        <QueryClientProvider client={client}>
          <ConfirmProvider>
            <ToastProvider>
              <TicketDrawer
                ticketId="00000000-0000-0000-0000-000000000001"
                parentTicket={null}
                onClose={() => {}}
              />
            </ToastProvider>
          </ConfirmProvider>
        </QueryClientProvider>
      </MemoryRouter>,
    );

    expect(screen.getByRole('button', { name: 'Run Agent' })).toBeEnabled();
  });

  it('shows unarchive and banner for archived tickets', async () => {
    ticketState.ticket = {
      ...ticketState.ticket,
      archivedAt: '2026-09-20T12:00:00.000Z',
      status: 'wait_for_final_review',
    };
    renderDrawer();

    expect(screen.queryByRole('button', { name: 'Archive' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Accept' })).toBeNull();
    expect(
      screen.getByText(/This ticket is archived/i),
    ).toBeVisible();

    fireEvent.click(screen.getByRole('button', { name: 'Unarchive' }));
    expect(archiveMocks.unarchive).toHaveBeenCalledTimes(1);
  });
  function runOn(connector: string): AgentRun {
    return {
      id: '00000000-0000-0000-0000-000000000010',
      ticketId: ticketState.ticket.id,
      agentId: '00000000-0000-0000-0000-000000000011',
      jobType: 'agent_run',
      status: 'running',
      sandboxProfileId: 'default',
      errorMessage: null,
      worktreePath: null,
      branchName: null,
      startedAt: '2026-06-08T00:00:00.000Z',
      endedAt: null,
      createdAt: '2026-06-08T00:00:00.000Z',
      connector,
    };
  }

  function descriptor(id: string, console: Connector['console']): Connector {
    return {
      id,
      displayName: id,
      console,
      caps: { readOnlyTools: false, chatResume: false },
    };
  }

  it('routes Live Console by connector console kind', () => {
    connectorsState.connectors = [descriptor('acme-structured', 'structured')];
    runsState.runs = [runOn('acme-structured')];
    renderDrawer();
    fireEvent.click(screen.getByRole('tab', { name: 'Live Console' }));
    expect(screen.getByText('Claude live console')).toBeInTheDocument();
  });

  it('links a sub-ticket back to its parent with its place in the order', () => {
    const parent = {
      id: '00000000-0000-0000-0000-000000000020',
      title: 'Re-design the subticket UIUX',
    };
    ticketState.ticket = {
      ...ticketState.ticket,
      parentTicketId: parent.id,
      splitProgress: {
        parentTicketId: parent.id,
        parentTitle: parent.title,
        position: 2,
        count: 3,
        mergedCount: 1,
        autoStart: true,
        nextActor: 'agent',
        children: [],
      },
    };

    renderDrawer(parent);

    const parentButton = screen.getByRole('button', {
      name: PLAN_COPY.splitChildLink(2, 3, parent.title),
    });
    expect(parentButton).toHaveAttribute('title', parent.title);
    fireEvent.click(parentButton);
    expect(screen.getByTestId('location-search')).toHaveTextContent(
      `?ticket=${parent.id}`,
    );
  });

  it('shows the sub-ticket stepper and hides Run agent on a split parent', () => {
    const reviewId = '00000000-0000-0000-0000-000000000021';
    ticketState.ticket = {
      ...ticketState.ticket,
      status: 'in_progress',
      splitParent: true,
      repoId: '00000000-0000-0000-0000-000000000011',
      assigneeAgentId: '00000000-0000-0000-0000-000000000010',
      splitProgress: {
        parentTicketId: ticketState.ticket.id,
        parentTitle: ticketState.ticket.title,
        count: 2,
        mergedCount: 0,
        autoStart: false,
        activeChildId: reviewId,
        nextActor: 'you',
        children: [
          {
            id: reviewId,
            title: 'Plan Review shows proposed sub-tickets',
            status: 'wait_for_final_review',
            position: 2,
            archived: false,
            merged: false,
          },
          {
            id: '00000000-0000-0000-0000-000000000022',
            title: 'Parent tracker panel',
            status: 'backlog',
            position: 3,
            archived: false,
            merged: false,
          },
        ],
      },
    };

    renderDrawer();

    expect(screen.queryByRole('button', { name: 'Run Agent' })).toBeNull();
    expect(screen.getByText(PLAN_COPY.yourTurnReview(2))).toBeVisible();
    expect(screen.getByRole('link', { name: PLAN_COPY.reviewCode })).toHaveAttribute(
      'href',
      expect.stringContaining(`ticketId=${reviewId}`),
    );
    expect(screen.getByText('Plan Review shows proposed sub-tickets')).toBeVisible();
    expect(screen.getByText('Parent tracker panel')).toBeVisible();
    expect(screen.getByRole('button', { name: PLAN_COPY.splitResume })).toBeVisible();
    expect(screen.getByRole('button', { name: PLAN_COPY.splitStartNext })).toBeVisible();
    expect(screen.getByRole('button', { name: PLAN_COPY.splitMergedElsewhere })).toBeVisible();
  });

  it('preserves navigation from a parent to its child tickets', () => {
    const child = {
      ...ticketState.ticket,
      id: '00000000-0000-0000-0000-000000000021',
      title: 'Existing child ticket',
      parentTicketId: ticketState.ticket.id,
    };
    childrenState.children = [child];

    renderDrawer();

    const childButton = screen.getByText(child.title).closest('button');
    expect(childButton).not.toBeNull();
    fireEvent.click(childButton!);

    expect(screen.getByTestId('location-search')).toHaveTextContent(
      `?ticket=${child.id}`,
    );
  });

  it('shows the server plan-required message when a run cannot start', async () => {
    const message =
      'Approve the plan, or turn on Skip planning, before moving this ticket to In Progress.';
    ticketState.ticket = {
      ...ticketState.ticket,
      status: 'ready',
      assigneeAgentId: '00000000-0000-0000-0000-000000000010',
      repoId: '00000000-0000-0000-0000-000000000011',
    };
    runMocks.runAgent.mockRejectedValue(
      new ApiError(400, JSON.stringify({ message })),
    );

    renderDrawer();
    fireEvent.click(screen.getByRole('button', { name: 'Run Agent' }));

    expect(await screen.findByText(message)).toBeVisible();
    expect(screen.queryByText('Unable to start agent run.')).toBeNull();
  });

  it('opens Force start when Run Agent is refused for unmet deps', async () => {
    ticketState.ticket = {
      ...ticketState.ticket,
      status: 'ready',
      assigneeAgentId: '00000000-0000-0000-0000-000000000010',
      repoId: '00000000-0000-0000-0000-000000000011',
      waitingOn: [
        { id: 'k3f9abcd1234', title: 'Dependency table, API and cycle check' },
      ],
    };
    runMocks.runAgent
      .mockRejectedValueOnce(
        new ApiError(
          400,
          JSON.stringify({
            message: 'Cannot start work while waiting on #k3f9 Dependency table.',
          }),
        ),
      )
      .mockResolvedValueOnce(undefined);

    renderDrawer();
    fireEvent.click(screen.getByRole('button', { name: 'Run Agent' }));

    expect(
      await screen.findByRole('heading', { name: 'Start before #k3f9 merges?' }),
    ).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Force start' }));

    await waitFor(() => {
      expect(runMocks.runAgent).toHaveBeenLastCalledWith({ force: true });
    });
  });
});

function DrawerKeyboardEnvironment() {
  useKeyboardEnvironment({ drawerOpen: true, modalOpen: false });
  return null;
}

describe('TicketDrawer keyboard sections', () => {
  beforeEach(() => {
    resetShortcutMocks();
    runsState.runs = [];
    childrenState.children = [];
    connectorsState.connectors = ALL_CONNECTORS;
    ticketState.ticket = {
      ...ticketState.ticket,
      status: 'backlog',
      parentTicketId: undefined,
      archivedAt: undefined,
      assigneeAgentId: undefined,
      repoId: undefined,
      hasActiveRun: false,
      splitParent: false,
      splitProgress: undefined,
    };
  });

  function renderKeyboardDrawer() {
    const client = new QueryClient();
    return render(
      <MemoryRouter initialEntries={['/boards/board-1']}>
        <KeyboardProvider>
          <QueryClientProvider client={client}>
            <ToastProvider>
              <ConfirmProvider>
                <DrawerKeyboardEnvironment />
                <LocationProbe />
                <TicketDrawer
                  ticketId="00000000-0000-0000-0000-000000000001"
                  onClose={() => {}}
                />
              </ConfirmProvider>
            </ToastProvider>
          </QueryClientProvider>
        </KeyboardProvider>
      </MemoryRouter>,
    );
  }

  it('moves across Detail, Live Console, and Agent Runs with ] and [', () => {
    renderKeyboardDrawer();

    const detail = screen.getByRole('tab', { name: 'Detail' });
    const live = screen.getByRole('tab', { name: 'Live Console' });
    const runs = screen.getByRole('tab', { name: 'Agent Runs' });
    expect(detail).toHaveAttribute('aria-selected', 'true');

    fireEvent.keyDown(document, { key: '[' });
    expect(detail).toHaveAttribute('aria-selected', 'true');

    fireEvent.keyDown(document, { key: ']' });
    expect(live).toHaveAttribute('aria-selected', 'true');
    expect(document.activeElement).toBe(live);

    fireEvent.keyDown(document, { key: ']' });
    expect(runs).toHaveAttribute('aria-selected', 'true');
    fireEvent.keyDown(document, { key: ']' });
    expect(runs).toHaveAttribute('aria-selected', 'true');

    fireEvent.keyDown(document, { key: '[' });
    expect(live).toHaveAttribute('aria-selected', 'true');
  });

  it('opens the assignee combobox with A unless the ticket is archived', () => {
    const { unmount } = renderKeyboardDrawer();
    const assignee = screen.getByRole('combobox', { name: 'Assignee' });
    fireEvent.keyDown(document, { key: 'a' });
    expect(assignee).toHaveAttribute('aria-expanded', 'true');
    unmount();

    ticketState.ticket = {
      ...ticketState.ticket,
      archivedAt: '2026-06-08T00:00:00.000Z',
    };
    renderKeyboardDrawer();
    fireEvent.keyDown(document, { key: 'a' });
    expect(screen.getByRole('combobox', { name: 'Assignee' })).toHaveAttribute(
      'aria-expanded',
      'false',
    );
  });

  it('approves the plan with R then P and does not approve on R alone', async () => {
    ticketState.ticket = { ...ticketState.ticket, status: 'plan_review' };
    renderKeyboardDrawer();

    fireEvent.keyDown(document, { key: 'r' });
    expect(approveTicketPlan).not.toHaveBeenCalled();
    fireEvent.keyDown(document, { key: 'p' });
    await waitFor(() => {
      expect(approveTicketPlan).toHaveBeenCalledWith(ticketState.ticket.id, false, false);
    });
  });

  it('opens Merge ticket branch with R then M and does not merge', () => {
    ticketState.ticket = {
      ...ticketState.ticket,
      status: 'wait_for_final_review',
      repoId: 'repo-1',
    };
    gitInfoState.current = {
      ticketBranch: 'ticket/alpha',
      worktreePath: '/tmp/alpha',
      worktreeExists: true,
      defaultBranch: 'main',
      branches: ['main'],
      gitState: 'not_merged',
    };
    renderKeyboardDrawer();

    fireEvent.keyDown(document, { key: 'r' });
    fireEvent.keyDown(document, { key: 'm' });
    expect(screen.getByRole('dialog', { name: 'Merge ticket branch' })).toBeVisible();
    expect(mergeBranch).not.toHaveBeenCalled();
  });

  it('opens code review with D when the repository can be reviewed', () => {
    const open = vi.spyOn(window, 'open').mockImplementation(() => null);
    ticketState.ticket = {
      ...ticketState.ticket,
      status: 'in_progress',
      repoId: 'repo-1',
    };
    renderKeyboardDrawer();

    fireEvent.keyDown(document, { key: 'd' });
    expect(open).toHaveBeenCalledWith(
      '/code?repoId=repo-1&ticketId=00000000-0000-0000-0000-000000000001',
      '_blank',
      'noopener,noreferrer',
    );
    open.mockRestore();
  });

  it('opens code review inside the desktop app instead of a browser tab', () => {
    const open = vi.spyOn(window, 'open').mockImplementation(() => null);
    window.coppiceDesktop = { pickDirectory: async () => null };
    ticketState.ticket = {
      ...ticketState.ticket,
      status: 'in_progress',
      repoId: 'repo-1',
    };
    renderKeyboardDrawer();

    fireEvent.keyDown(document, { key: 'd' });
    expect(open).not.toHaveBeenCalled();
    expect(screen.getByTestId('location-search')).toHaveTextContent(
      '?repoId=repo-1&ticketId=00000000-0000-0000-0000-000000000001',
    );
    delete window.coppiceDesktop;
    open.mockRestore();
  });

  it('does not open code review when repository verification is not ready', () => {
    const open = vi.spyOn(window, 'open').mockImplementation(() => null);
    ticketState.ticket = {
      ...ticketState.ticket,
      status: 'in_progress',
      repoId: 'repo-1',
    };
    reposState.data = [
      { id: 'repo-1', name: 'Coppice', verificationStatus: 'path_missing' },
    ];
    renderKeyboardDrawer();

    fireEvent.keyDown(document, { key: 'd' });
    expect(open).not.toHaveBeenCalled();
    expect(screen.getByRole('button', { name: 'Review code' })).toBeDisabled();
    open.mockRestore();
  });

  it('opens Accept… with Ctrl+Shift+Enter and accepts only from the dialog', async () => {
    ticketState.ticket = {
      ...ticketState.ticket,
      status: 'wait_for_final_review',
    };
    renderKeyboardDrawer();

    fireEvent.keyDown(document, { key: 'Enter', ctrlKey: true, shiftKey: true });
    const dialog = screen.getByRole('dialog', { name: 'Accept this ticket?' });
    expect(
      screen.getByText('This accepts the work currently in Wait for Human Review.'),
    ).toBeVisible();
    expect(finalApprove).not.toHaveBeenCalled();
    await waitFor(() => {
      expect(within(dialog).getByRole('button', { name: 'Cancel' })).toHaveFocus();
    });

    await act(async () => {
      fireEvent.click(within(dialog).getByRole('button', { name: 'Accept' }));
    });
    expect(finalApprove).toHaveBeenCalledTimes(1);
  });

});

function stubReducedMotion(reduce: boolean) {
  vi.stubGlobal(
    'matchMedia',
    (query: string) => ({
      matches: reduce && query === '(prefers-reduced-motion: reduce)',
      media: query,
      addEventListener: () => {},
      removeEventListener: () => {},
    }),
  );
}

function fireAnimationEnd(node: Element, animationName: string) {
  const event = new Event('animationend', { bubbles: true });
  Object.defineProperty(event, 'animationName', { value: animationName });
  act(() => {
    node.dispatchEvent(event);
  });
}

describe('TicketDrawer first frame', () => {
  beforeEach(() => {
    resetShortcutMocks();
    runsState.runs = [];
    childrenState.children = [];
    ticketState.placeholder = false;
    ticketState.loading = false;
    ticketState.ticket = {
      ...ticketState.ticket,
      status: 'backlog',
      description: 'Ticket description',
      archivedAt: null,
      hasActiveRun: false,
    };
  });

  afterEach(() => {
    ticketState.placeholder = false;
    ticketState.loading = false;
    vi.unstubAllGlobals();
    vi.useRealTimers();
  });

  it('shows the board-list title and status while the detail loads, without the body', () => {
    ticketState.placeholder = true;
    ticketState.ticket = { ...ticketState.ticket, description: undefined };
    renderDrawer();

    const dialog = screen.getByRole('dialog', { name: 'Ticket detail' });
    expect(within(dialog).getByRole('heading', { name: 'Test ticket' })).toBeVisible();
    expect(within(dialog).queryByText('Loading…')).toBeNull();
    const skeleton = screen.getByTestId('ticket-detail-skeleton');
    expect(skeleton).toBeInTheDocument();
    expect(skeleton).toHaveAttribute('aria-busy', 'true');
    expect(within(skeleton).getByText('Loading ticket…')).toBeInTheDocument();
    // No editable description or metadata panel on list data.
    expect(screen.queryByRole('button', { name: 'Edit' })).toBeNull();
    expect(screen.queryByText('Comments')).toBeNull();
    expect(screen.getByRole('button', { name: 'Run Agent' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Archive' })).toBeDisabled();
  });

  it('skips the skeleton when detail data is already warm', () => {
    ticketState.placeholder = false;
    ticketState.loading = false;
    renderDrawer();

    expect(screen.queryByTestId('ticket-detail-skeleton')).toBeNull();
    expect(screen.getByText('Ticket description')).toBeInTheDocument();
  });

  it('defers comments until the sheet settles or reduced motion skips deferral', () => {
    stubReducedMotion(false);
    renderDrawer();
    expect(screen.getByTestId('ticket-comments-deferred')).toBeInTheDocument();
    const dialog = screen.getByRole('dialog', { name: 'Ticket detail' });
    fireAnimationEnd(screen.getByText('Ticket description'), 'sheet-in');
    fireAnimationEnd(dialog, 'sheet-in');
    expect(screen.queryByTestId('ticket-comments-deferred')).toBeNull();
    expect(screen.getByText('Comments', { selector: 'div' })).toBeInTheDocument();

    cleanup();
    vi.unstubAllGlobals();
    stubReducedMotion(true);
    renderDrawer();
    expect(screen.queryByTestId('ticket-comments-deferred')).toBeNull();
    expect(screen.getByText('Comments', { selector: 'div' })).toBeInTheDocument();
  });
});
