import '@testing-library/jest-dom/vitest';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MemoryRouter, Route, Routes } from 'react-router-dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ToastProvider } from '../../components/ToastProvider';
import { ConfirmProvider } from '../../components/ui/confirm-dialog';
import { ApiError } from '../../lib/api';
import { selectComboboxOption } from '../../test/combobox';
import { BoardPage } from './BoardPage';

vi.mock('./useReviewCapacity', () => ({
  useReviewCapacity: () => ({
    saved: {
      name: 'Test Board',
      nameLabel: 'Name',
      reviewCap: null,
      countInReview: false,
      waitingOnReview: null,
      boardSettingsLabel: 'Board settings',
      reviewCapLabel: 'Review cap',
      reviewCapHint: 'Leave it empty for no cap.',
      countInReviewLabel: 'Also count In Review',
      reviewCapInvalid: 'Invalid cap.',
    },
    draft: { cap: '', countInReview: false },
    setDraft: () => {},
    error: null,
    commit: () => true,
    isPending: false,
  }),
}));
import type { Ticket } from './useTickets';

// TicketCard calls planCardState once per render: count renders by ticket id.
const cardRenders = vi.hoisted(() => ({ ids: [] as string[] }));
vi.mock('../plan/planCardState', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../plan/planCardState')>();
  return {
    ...actual,
    planCardState: (ticket: Parameters<typeof actual.planCardState>[0]) => {
      cardRenders.ids.push((ticket as { id?: string }).id ?? '');
      return actual.planCardState(ticket);
    },
  };
});

const ticketsState = vi.hoisted(() => ({
  active: [] as Ticket[],
  archived: [] as Ticket[],
  lastIncludeArchived: false,
}));

vi.mock('@dnd-kit/core', () => ({
  DndContext: ({
    children,
    onDragStart,
    onDragEnd,
  }: {
    children: React.ReactNode;
    onDragStart: (event: {
      active: { id: string; data: { current: undefined } };
    }) => void;
    onDragEnd?: (event: {
      active: { id: string };
      over: { id: string } | null;
    }) => void;
  }) => (
    <div>
      <button
        type="button"
        onClick={() =>
          onDragStart({
            active: { id: 'middle', data: { current: undefined } },
          })
        }
      >
        Start test drag
      </button>
      <button
        type="button"
        onClick={() =>
          onDragEnd?.({
            active: { id: 'child-a' },
            over: { id: 'lane:chat-parent:ready' },
          })
        }
      >
        Drop family child on Ready
      </button>
      <button
        type="button"
        onClick={() =>
          onDragEnd?.({
            active: { id: 'waiter' },
            over: { id: 'ready' },
          })
        }
      >
        Drop waiter on Ready
      </button>
      {children}
    </div>
  ),
  DragOverlay: ({ children }: { children: React.ReactNode }) => (
    <div data-testid="drag-overlay">{children}</div>
  ),
  PointerSensor: function PointerSensor() {},
  useSensor: () => ({}),
  useSensors: (...sensors: unknown[]) => sensors,
  useDroppable: () => ({ setNodeRef: vi.fn(), isOver: false }),
  useDraggable: () => ({
    attributes: {},
    listeners: {},
    setNodeRef: vi.fn(),
    transform: null,
    isDragging: false,
  }),
}));

const createTicket = vi.hoisted(() =>
  vi.fn().mockResolvedValue({
    id: 'ticket-new',
    boardId: 'board-1',
    title: 'New from dialog',
    status: 'backlog',
    createdBy: 'user',
    createdAt: '2026-08-03T00:00:00.000Z',
    updatedAt: '2026-08-03T00:00:00.000Z',
    lastActivityAt: '2026-08-03T00:00:00.000Z',
  }),
);

const updateTicketStatus = vi.hoisted(() => vi.fn().mockResolvedValue(undefined));

vi.mock('./useTickets', () => ({
  ticketsQueryKey: (boardId: string) => ['tickets', boardId],
  useTickets: (
    _boardId: string | undefined,
    includeArchived = false,
  ) => {
    ticketsState.lastIncludeArchived = includeArchived;
    return {
      data: includeArchived
        ? [...ticketsState.active, ...ticketsState.archived]
        : ticketsState.active,
      isLoading: false,
      isError: false,
      refetch: vi.fn(),
    };
  },
  useCreateTicket: () => ({ mutateAsync: createTicket, isPending: false }),
  useStartPlanRun: () => ({
    mutateAsync: vi.fn(),
    isPending: false,
    variables: undefined,
  }),
  useUpdateTicketStatus: () => ({ mutateAsync: updateTicketStatus }),
}));

const boardsState = vi.hoisted(() => ({
  data: [{ id: 'board-1', name: 'Launch plan' }] as { id: string; name: string }[] | undefined,
  isPending: false,
}));

vi.mock('../boards/useBoards', () => ({
  setLastBoardId: vi.fn(),
  useBoards: () => boardsState,
  useCreateBoard: () => ({ mutateAsync: vi.fn(), isPending: false }),
}));

vi.mock('../agents/useAgents', () => ({
  useAgents: () => ({
    data: [{ id: 'agent-fe', name: 'Frontend Engineer' }],
  }),
}));

vi.mock('../repos/useRepos', () => ({
  useRepos: () => ({
    data: [{ id: 'repo-1', name: 'coppice', verificationStatus: 'ready' }],
  }),
}));

vi.mock('../tickets/TicketDrawer', () => ({
  TicketDrawer: ({
    open,
    ticketId,
    parentTicket,
  }: {
    open: boolean;
    ticketId?: string | null;
    parentTicket?: { id: string; title: string } | null;
  }) => (
    <div
      data-testid="ticket-drawer-parent"
      data-open={String(open)}
      data-ticket-id={ticketId ?? ''}
    >
      {parentTicket?.title ?? 'No parent'}
    </div>
  ),
}));

function makeTicket(
  overrides: Pick<Ticket, 'id' | 'title' | 'status'> & Partial<Ticket>,
): Ticket {
  return {
    boardId: 'board-1',
    description: '',
    createdBy: 'user',
    createdAt: '2026-08-03T00:00:00.000Z',
    updatedAt: '2026-08-03T00:00:00.000Z',
    lastActivityAt: '2026-08-03T00:00:00.000Z',
    ...overrides,
  };
}

function renderBoard(initialEntry = '/boards/board-1') {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <MemoryRouter initialEntries={[initialEntry]}>
      <QueryClientProvider client={client}>
        <ToastProvider>
          <ConfirmProvider>
            <Routes>
              <Route path="/boards/:boardId" element={<BoardPage />} />
            </Routes>
          </ConfirmProvider>
        </ToastProvider>
      </QueryClientProvider>
    </MemoryRouter>,
  );
}

describe('BoardPage ticket hierarchy', () => {
  afterEach(() => {
    boardsState.data = [{ id: 'board-1', name: 'Launch plan' }];
    boardsState.isPending = false;
  });
  beforeEach(() => {
    ticketsState.lastIncludeArchived = false;
    ticketsState.archived = [];
    // Done parent: no family swimlane, so both hierarchy cues stay on the card.
    ticketsState.active = [
      makeTicket({
        id: 'root',
        title: 'Root ticket',
        status: 'done',
      }),
      makeTicket({
        id: 'middle',
        title: 'Middle ticket',
        status: 'in_progress',
        parentTicketId: 'root',
      }),
      makeTicket({
        id: 'leaf',
        title: 'Leaf ticket',
        status: 'done',
        parentTicketId: 'middle',
      }),
    ];
  });

  it('keeps cross-column cards independent and repeats both cues in the drag overlay', () => {
    renderBoard();

    expect(
      within(screen.getByRole('region', { name: 'Done' })).getByText('Root ticket'),
    ).toBeVisible();
    const inProgressColumn = screen.getByRole('region', {
      name: 'In Progress',
    });
    expect(within(inProgressColumn).getByText('Middle ticket')).toBeVisible();
    expect(within(inProgressColumn).getByText('Child of Root ticket')).toBeVisible();
    expect(
      within(inProgressColumn).getByText('Parent · 1 children · 1/1 done'),
    ).toBeVisible();

    fireEvent.click(screen.getByRole('button', { name: 'Start test drag' }));

    const overlay = screen.getByTestId('drag-overlay');
    expect(within(overlay).getByText('Child of Root ticket')).toBeVisible();
    expect(
      within(overlay).getByText('Parent · 1 children · 1/1 done'),
    ).toBeVisible();
  });

  it('passes the selected child parent from the existing board data to the drawer', () => {
    renderBoard('/boards/board-1?ticket=middle');

    expect(screen.getByTestId('ticket-drawer-parent')).toHaveTextContent(
      'Root ticket',
    );
  });

  it('keeps one of the ticket, filter and settings panels open at a time', () => {
    renderBoard('/boards/board-1?ticket=middle');
    expect(screen.getByTestId('ticket-drawer-parent')).toHaveAttribute(
      'data-open',
      'true',
    );

    fireEvent.click(screen.getByRole('button', { name: 'Board settings' }));
    expect(
      screen.getByRole('dialog', { name: 'Board settings' }),
    ).toBeInTheDocument();
    expect(
      screen.getByTestId('ticket-drawer-parent'),
    ).toHaveAttribute('data-open', 'false');

    fireEvent.click(
      screen.getByRole('button', { name: 'Filters', hidden: true }),
    );
    expect(screen.getByRole('dialog', { name: 'Board filters' })).toBeInTheDocument();
    expect(screen.queryByRole('dialog', { name: 'Board settings' })).toBeNull();

    fireEvent.click(
      screen.getByRole('button', { name: 'Board settings', hidden: true }),
    );
    expect(screen.getByRole('dialog', { name: 'Board settings' })).toBeInTheDocument();
    expect(screen.queryByRole('dialog', { name: 'Board filters' })).toBeNull();

    fireEvent.click(screen.getByText('Middle ticket'));
    expect(screen.queryByRole('dialog', { name: 'Board settings' })).toBeNull();
    expect(screen.getByTestId('ticket-drawer-parent')).toHaveAttribute(
      'data-open',
      'true',
    );
  });

  it('hides archived tickets by default and shows them via the filter drawer', () => {
    ticketsState.active = [
      makeTicket({
        id: 'active-1',
        title: 'Active ticket',
        status: 'backlog',
      }),
    ];
    ticketsState.archived = [
      makeTicket({
        id: 'archived-1',
        title: 'Archived ticket',
        status: 'done',
        archivedAt: '2026-09-20T00:00:00.000Z',
      }),
    ];

    renderBoard();

    expect(screen.getByText('Active ticket')).toBeVisible();
    expect(screen.queryByText('Archived ticket')).toBeNull();
    expect(ticketsState.lastIncludeArchived).toBe(false);

    fireEvent.click(screen.getByRole('button', { name: 'Filters' }));
    fireEvent.click(screen.getByRole('radio', { name: 'Include archived' }));

    expect(ticketsState.lastIncludeArchived).toBe(true);
    expect(screen.getByText('Archived ticket')).toBeVisible();
    expect(
      within(screen.getByRole('region', { name: 'Done', hidden: true })).getByText('Archived'),
    ).toBeVisible();
    expect(
      screen.getByRole('button', { name: 'Filters, 1 active', hidden: true }),
    ).toBeVisible();
  });

  it('filters cards by search and status without hiding columns', () => {
    ticketsState.active = [
      makeTicket({
        id: 'auth',
        title: 'Auth login',
        status: 'backlog',
      }),
      makeTicket({
        id: 'billing',
        title: 'Billing export',
        status: 'ready',
      }),
    ];

    renderBoard();

    fireEvent.click(screen.getByRole('button', { name: 'Filters' }));
    fireEvent.change(screen.getByLabelText('Search'), {
      target: { value: 'auth' },
    });
    fireEvent.click(screen.getByRole('checkbox', { name: 'Backlog' }));

    expect(screen.getByText('Auth login')).toBeVisible();
    expect(screen.queryByText('Billing export')).toBeNull();
    expect(screen.getByRole('region', { name: 'Ready', hidden: true })).toBeVisible();
    expect(
      screen.getByRole('button', { name: 'Filters, 2 active', hidden: true }),
    ).toBeVisible();
  });
});

function doneTickets(count: number, titlePrefix = 'Done'): Ticket[] {
  return Array.from({ length: count }, (_, index) =>
    makeTicket({
      id: `${titlePrefix}-${String(index).padStart(2, '0')}`,
      title: `${titlePrefix} ${String(index).padStart(2, '0')}`,
      status: 'done',
      updatedAt: new Date(Date.UTC(2026, 9, 31, 12, 0, 0) - index * 60_000).toISOString(),
    }),
  );
}

describe('BoardPage Done column limit', () => {
  beforeEach(() => {
    ticketsState.lastIncludeArchived = false;
    ticketsState.archived = [];
  });

  it('paginates Done when more than 10 tickets, otherwise shows every card', () => {
    ticketsState.active = [
      ...doneTickets(32).reverse(),
      makeTicket({ id: 'backlog-1', title: 'Backlog card', status: 'backlog' }),
    ];

    const view = renderBoard();

    const done = screen.getByRole('region', { name: 'Done' });
    expect(
      screen.getByRole('heading', { name: 'Done', level: 2 }).closest('header'),
    ).toHaveTextContent('32');
    expect(within(done).getByText('Showing 10 of 32')).toBeVisible();
    expect(within(done).getByRole('button', { name: 'Show 10 more' })).toBeVisible();
    expect(within(done).getByText('Done 00')).toBeVisible();
    expect(within(done).getByText('Done 09')).toBeVisible();
    expect(within(done).queryByText('Done 10')).toBeNull();

    const backlog = screen.getByRole('region', { name: 'Backlog' });
    expect(within(backlog).getByText('Backlog card')).toBeVisible();
    expect(within(backlog).queryByText(/Showing \d+ of \d+/)).toBeNull();
    expect(within(backlog).queryByRole('button', { name: /Show \d+ more/ })).toBeNull();

    view.unmount();
    ticketsState.active = doneTickets(8);
    renderBoard();

    const doneSmall = screen.getByRole('region', { name: 'Done' });
    expect(
      screen.getByRole('heading', { name: 'Done', level: 2 }).closest('header'),
    ).toHaveTextContent('8');
    expect(within(doneSmall).getAllByText(/^Done \d+$/)).toHaveLength(8);
    expect(within(doneSmall).queryByText(/Showing \d+ of \d+/)).toBeNull();
    expect(within(doneSmall).queryByRole('button', { name: /Show \d+ more/ })).toBeNull();
  });

  it('adds up to 10 cards per click and removes the button when all are shown', () => {
    ticketsState.active = doneTickets(22);

    renderBoard();

    const done = screen.getByRole('region', { name: 'Done' });
    fireEvent.click(within(done).getByRole('button', { name: 'Show 10 more' }));
    expect(within(done).getByText('Showing 20 of 22')).toBeVisible();
    expect(within(done).getByRole('button', { name: 'Show 2 more' })).toBeVisible();
    expect(within(done).getByText('Done 19')).toBeVisible();
    expect(within(done).queryByText('Done 20')).toBeNull();

    fireEvent.click(within(done).getByRole('button', { name: 'Show 2 more' }));
    expect(within(done).getByText('Done 21')).toBeVisible();
    expect(within(done).queryByText(/Showing \d+ of \d+/)).toBeNull();
    expect(within(done).queryByRole('button', { name: /Show \d+ more/ })).toBeNull();
  });

  it('applies the page limit and header count to matching tickets only', () => {
    ticketsState.active = [
      ...doneTickets(12, 'Keep'),
      ...doneTickets(12, 'Hide'),
    ];

    renderBoard();

    fireEvent.click(screen.getByRole('button', { name: 'Filters' }));
    fireEvent.change(screen.getByLabelText('Search'), {
      target: { value: 'Keep' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Done' }));

    const done = screen.getByRole('region', { name: 'Done' });
    expect(
      screen.getByRole('heading', { name: 'Done', level: 2 }).closest('header'),
    ).toHaveTextContent('12');
    expect(within(done).getByText('Showing 10 of 12')).toBeVisible();
    expect(within(done).getByRole('button', { name: 'Show 2 more' })).toBeVisible();
    expect(within(done).getByText('Keep 00')).toBeVisible();
    expect(within(done).queryByText('Keep 10')).toBeNull();
    expect(within(done).queryByText('Hide 00')).toBeNull();
  });
});

describe('BoardPage split swimlanes', () => {
  const family = {
    parentTicketId: 'parent',
    parentTitle: 'Ship the gate',
    count: 3,
    mergedCount: 1,
    autoStart: true,
    activeChildId: 'child-ready',
    nextActor: 'you' as const,
    children: [],
  };

  beforeEach(() => {
    ticketsState.lastIncludeArchived = false;
    ticketsState.archived = [];
    ticketsState.active = [
      makeTicket({
        id: 'plain',
        title: 'Plain ticket',
        status: 'backlog',
      }),
      makeTicket({
        id: 'parent',
        title: 'Ship the gate',
        status: 'in_progress',
        splitProgress: family,
      }),
      makeTicket({
        id: 'child-ready',
        title: 'Open the gate',
        status: 'ready',
        parentTicketId: 'parent',
        splitProgress: { ...family, position: 1 },
      }),
      makeTicket({
        id: 'child-backlog',
        title: 'Write the notice',
        status: 'backlog',
        parentTicketId: 'parent',
        splitProgress: { ...family, position: 2 },
      }),
      makeTicket({
        id: 'child-done',
        title: 'Survey the site',
        status: 'done',
        parentTicketId: 'parent',
        splitProgress: { ...family, position: 3 },
      }),
    ];
  });

  it('renders the parent in the lane header and children only in the columns', () => {
    ticketsState.active = ticketsState.active.map((ticket) =>
      ticket.id === 'parent'
        ? {
            ...ticket,
            priority: 'medium',
            assigneeAgentId: 'agent-fe',
          }
        : ticket,
    );
    renderBoard();

    const lane = screen.getByRole('region', { name: 'Ship the gate' });
    expect(within(lane).getByText('Parent')).toBeVisible();
    expect(within(lane).getByText('In Progress')).toBeVisible();
    expect(within(lane).getByText('Frontend Engineer')).toBeVisible();
    expect(within(lane).getByText('medium')).toBeVisible();
    expect(within(lane).getByText('1/3 merged')).toBeVisible();
    expect(within(lane).getByText('Needs review')).toBeVisible();
    expect(within(lane).getByRole('button', { name: 'Open parent →' })).toBeVisible();

    const row = within(lane).getByTestId('swimlane-row');
    expect(within(row).getByTestId('swimlane-cell-in_progress')).toBeEmptyDOMElement();
    expect(within(row).getByTestId('swimlane-cell-ready')).toHaveTextContent(
      'Open the gate',
    );
    expect(within(row).getByTestId('swimlane-cell-backlog')).toHaveTextContent(
      'Write the notice',
    );
    expect(within(row).getByTestId('swimlane-cell-done')).toHaveTextContent(
      'Survey the site',
    );
    expect(within(row).getByText('↳ 2 of 3')).toBeVisible();
    expect(within(row).getByText('↳ 1 of 3')).toBeVisible();
    expect(within(row).getByText('↳ 3 of 3')).toBeVisible();
    expect(within(row).queryByText('Ship the gate')).toBeNull();

    const backlog = screen.getByRole('region', { name: 'Backlog' });
    expect(within(backlog).getByText('Plain ticket')).toBeVisible();
    expect(within(backlog).queryByText('Write the notice')).toBeNull();
    const backlogHead = screen
      .getByRole('heading', { name: 'Backlog', level: 2 })
      .closest('header');
    expect(backlogHead).toHaveTextContent('1');
    expect(
      within(screen.getByRole('region', { name: 'Done' })).queryByText('Survey the site'),
    ).toBeNull();
  });

  it('collapses and expands the lane without moving an ordinary ticket', () => {
    renderBoard();

    fireEvent.click(screen.getByRole('button', { name: 'Collapse Ship the gate' }));

    expect(
      screen.getByRole('button', { name: 'Expand Ship the gate' }),
    ).toHaveAttribute('aria-expanded', 'false');
    expect(screen.queryByTestId('swimlane-row')).toBeNull();
    expect(screen.queryByText('Open the gate')).toBeNull();
    expect(screen.getByText('Plain ticket')).toBeVisible();

    fireEvent.click(screen.getByRole('button', { name: 'Expand Ship the gate' }));

    expect(screen.getByTestId('swimlane-row')).toBeVisible();
    expect(screen.getByText('Open the gate')).toBeVisible();
    expect(screen.getByText('Plain ticket')).toBeVisible();
  });

  it('omits the needs-review badge when an agent acts next', () => {
    ticketsState.active = ticketsState.active.map((ticket) =>
      ticket.splitProgress
        ? { ...ticket, splitProgress: { ...ticket.splitProgress, nextActor: 'agent' } }
        : ticket,
    );

    renderBoard();

    expect(screen.getByText('1/3 merged')).toBeVisible();
    expect(screen.queryByText('Needs review')).toBeNull();
  });

  it('drops the swimlane when the split parent is archived and shows children in columns', () => {
    const parent = ticketsState.active.find((ticket) => ticket.id === 'parent');
    expect(parent).toBeDefined();
    ticketsState.active = ticketsState.active.filter((ticket) => ticket.id !== 'parent');
    ticketsState.archived = [
      {
        ...parent!,
        archivedAt: '2026-11-22T00:00:00.000Z',
      },
    ];

    renderBoard();

    expect(screen.queryByRole('region', { name: 'Ship the gate' })).toBeNull();
    expect(screen.queryByTestId('swimlane-row')).toBeNull();
    expect(
      within(screen.getByRole('region', { name: 'Ready' })).getByText('Open the gate'),
    ).toBeVisible();
    expect(
      within(screen.getByRole('region', { name: 'Backlog' })).getByText('Write the notice'),
    ).toBeVisible();
    expect(
      within(screen.getByRole('region', { name: 'Done' })).getByText('Survey the site'),
    ).toBeVisible();
    expect(screen.getByText('Plain ticket')).toBeVisible();
  });
});

describe('BoardPage family swimlanes', () => {
  beforeEach(() => {
    updateTicketStatus.mockClear();
    ticketsState.lastIncludeArchived = false;
    ticketsState.archived = [];
    ticketsState.active = [
      makeTicket({
        id: 'plain',
        title: 'CLI session expired',
        status: 'in_progress',
      }),
      makeTicket({
        id: 'chat-parent',
        title: 'Research before planning',
        status: 'in_progress',
        priority: 'medium',
      }),
      makeTicket({
        id: 'child-a',
        title: 'Widen ticket_search',
        status: 'backlog',
        parentTicketId: 'chat-parent',
      }),
      makeTicket({
        id: 'child-b',
        title: 'knowledge_propose URLs',
        status: 'backlog',
        parentTicketId: 'chat-parent',
      }),
      makeTicket({
        id: 'child-c',
        title: 'Planning citations',
        status: 'ready',
        parentTicketId: 'chat-parent',
      }),
    ];
  });

  it('renders the chat parent in the lane header without split-only chrome', () => {
    renderBoard();

    const lane = screen.getByRole('region', { name: 'Research before planning' });
    expect(within(lane).getByText('Parent')).toBeVisible();
    expect(within(lane).getByText('In Progress')).toBeVisible();
    expect(within(lane).getByText('medium')).toBeVisible();
    expect(within(lane).getByText('0/3 done')).toBeVisible();
    expect(within(lane).getByRole('button', { name: 'Open parent →' })).toBeVisible();
    expect(within(lane).queryByText('Needs review')).toBeNull();
    expect(within(lane).queryByText(/merged/)).toBeNull();

    const row = within(lane).getByTestId('swimlane-row');
    expect(within(row).getByTestId('swimlane-cell-backlog')).toHaveTextContent(
      'Widen ticket_search',
    );
    expect(within(row).getByTestId('swimlane-cell-backlog')).toHaveTextContent(
      'knowledge_propose URLs',
    );
    expect(within(row).getByTestId('swimlane-cell-ready')).toHaveTextContent(
      'Planning citations',
    );
    expect(within(row).getByTestId('swimlane-cell-in_progress')).toBeEmptyDOMElement();
    expect(within(row).queryByText(/Child of/)).toBeNull();
    expect(within(row).queryByText('Research before planning')).toBeNull();

    expect(screen.getByText('Other tickets')).toBeVisible();
    expect(
      within(screen.getByRole('region', { name: 'In Progress' })).getByText(
        'CLI session expired',
      ),
    ).toBeVisible();
    expect(
      within(screen.getByRole('region', { name: 'Backlog' })).queryByText(
        'Widen ticket_search',
      ),
    ).toBeNull();
  });

  it('moves a family child when dropped on another lane status cell', async () => {
    renderBoard();

    fireEvent.click(screen.getByRole('button', { name: 'Drop family child on Ready' }));

    await waitFor(() => {
      expect(updateTicketStatus).toHaveBeenCalledWith({
        ticketId: 'child-a',
        status: 'ready',
      });
    });
  });
});

describe('BoardPage Force start on unmet deps', () => {
  beforeEach(() => {
    updateTicketStatus.mockReset();
    ticketsState.lastIncludeArchived = false;
    ticketsState.archived = [];
    ticketsState.active = [
      makeTicket({
        id: 'waiter',
        title: 'Board indicator and detail editor',
        status: 'backlog',
        waitingOn: [
          { id: 'k3f9abcd1234', title: 'Dependency table, API and cycle check' },
        ],
      }),
    ];
  });

  it('opens Force start on a refused Ready move and retries with force', async () => {
    updateTicketStatus
      .mockRejectedValueOnce(
        new ApiError(
          400,
          JSON.stringify({
            message: 'This ticket is waiting on #k3f9 Dependency table.',
          }),
        ),
      )
      .mockResolvedValueOnce(
        makeTicket({
          id: 'waiter',
          title: 'Board indicator and detail editor',
          status: 'ready',
        }),
      );

    renderBoard();
    fireEvent.click(screen.getByRole('button', { name: 'Drop waiter on Ready' }));

    expect(
      await screen.findByRole('heading', { name: 'Start before #k3f9 merges?' }),
    ).toBeVisible();
    expect(screen.getByRole('button', { name: 'Keep waiting' })).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Force start' }));

    await waitFor(() => {
      expect(updateTicketStatus).toHaveBeenLastCalledWith({
        ticketId: 'waiter',
        status: 'ready',
        force: true,
      });
    });
  });

  it('keeps waiting when Force start is cancelled', async () => {
    updateTicketStatus.mockRejectedValueOnce(
      new ApiError(
        400,
        JSON.stringify({
          message: 'This ticket is waiting on #k3f9 Dependency table.',
        }),
      ),
    );

    renderBoard();
    fireEvent.click(screen.getByRole('button', { name: 'Drop waiter on Ready' }));
    expect(
      await screen.findByRole('heading', { name: 'Start before #k3f9 merges?' }),
    ).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Keep waiting' }));

    await waitFor(() => {
      expect(updateTicketStatus).toHaveBeenCalledTimes(1);
    });
    expect(updateTicketStatus).toHaveBeenCalledWith({
      ticketId: 'waiter',
      status: 'ready',
    });
    expect(screen.queryByRole('heading', { name: 'Start before #k3f9 merges?' })).toBeNull();
  });
});

describe('BoardPage new ticket button', () => {
  beforeEach(() => {
    createTicket.mockClear();
    createTicket.mockResolvedValue({
      id: 'ticket-new',
      boardId: 'board-1',
      title: 'New from dialog',
      status: 'backlog',
      createdBy: 'user',
      createdAt: '2026-08-03T00:00:00.000Z',
      updatedAt: '2026-08-03T00:00:00.000Z',
      lastActivityAt: '2026-08-03T00:00:00.000Z',
    });
    ticketsState.lastIncludeArchived = false;
    ticketsState.archived = [];
    ticketsState.active = [
      makeTicket({
        id: 'root',
        title: 'Root ticket',
        status: 'backlog',
      }),
    ];
    boardsState.data = [{ id: 'board-1', name: 'Launch plan' }];
    boardsState.isPending = false;
  });

  it('opens the New ticket dialog with the title focused', () => {
    renderBoard();
    fireEvent.click(screen.getByRole('button', { name: '+ New ticket' }));
    const dialog = screen.getByRole('dialog', { name: 'New ticket' });
    expect(dialog).toBeInTheDocument();
    expect(within(dialog).getByLabelText('Title')).toHaveFocus();
  });

  it('creates with the full payload and opens the new ticket drawer', async () => {
    renderBoard();
    fireEvent.click(screen.getByRole('button', { name: '+ New ticket' }));
    const dialog = within(screen.getByRole('dialog', { name: 'New ticket' }));

    fireEvent.change(dialog.getByLabelText('Title'), {
      target: { value: 'Ship the dialog' },
    });
    fireEvent.change(dialog.getByLabelText('Description'), {
      target: { value: 'Full create payload' },
    });
    selectComboboxOption(dialog.getByLabelText('Repository'), 'coppice');
    selectComboboxOption(dialog.getByLabelText('Priority'), 'Critical');
    fireEvent.click(dialog.getByRole('button', { name: 'Create ticket' }));

    await waitFor(() => {
      expect(createTicket).toHaveBeenCalledWith({
        title: 'Ship the dialog',
        description: 'Full create payload',
        repoId: 'repo-1',
        priority: 'critical',
      });
    });
    await waitFor(() => {
      expect(screen.getByTestId('ticket-drawer-parent')).toHaveAttribute(
        'data-ticket-id',
        'ticket-new',
      );
    });
  });
});
