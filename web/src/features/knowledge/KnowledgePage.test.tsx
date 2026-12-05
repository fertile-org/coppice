import '@testing-library/jest-dom/vitest';
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { selectComboboxOption } from '../../test/combobox';
import {
  item,
  mutation,
  neighbor,
  resetKnowledgePageMocks,
} from './KnowledgePage.test.shared';
import { KnowledgePage } from './KnowledgePage';

const mocks = vi.hoisted(() => ({
  items: [] as typeof item[],
  filter: null as unknown,
  similarItems: [] as typeof neighbor[],
  similarEnabled: null as boolean | null,
  create: vi.fn(),
  approve: vi.fn(),
  reject: vi.fn(),
  edit: vi.fn(),
  supersede: vi.fn(),
  stale: vi.fn(),
  expire: vi.fn(),
  openTicket: vi.fn(),
  fetchKnowledgeItem: vi.fn(),
  role: 'admin' as 'admin' | 'member',
  hasNextPage: false,
  toast: { success: vi.fn(), error: vi.fn() },
}));

vi.mock('../boards/useBoards', () => ({
  useBoards: () => ({
    data: [
      {
        id: '00000000-0000-4000-8000-000000000003',
        name: 'Coppice',
        slug: 'coppice',
        createdAt: '2026-08-03T00:00:00Z',
      },
    ],
  }),
}));

vi.mock('../agents/useAgents', () => ({
  useAgents: () => ({
    data: [
      {
        id: '00000000-0000-4000-8000-000000000010',
        name: 'Backend Agent',
        enabled: true,
      },
    ],
  }),
}));

vi.mock('../auth/useSession', () => ({
  useSession: () => ({ user: { role: mocks.role } }),
}));

vi.mock('../../components/ToastProvider', () => ({
  useToast: () => mocks.toast,
}));

vi.mock('../tickets/useOpenTicket', () => ({
  useOpenTicket: () => mocks.openTicket,
}));

vi.mock('./CompactionStatusStrip', () => ({
  CompactionStatusStrip: () => <div data-testid="compaction-strip-stub" />,
}));

vi.mock('./WikiPanel', () => ({
  WikiPanel: () => <div data-testid="wiki-panel-stub" />,
}));

// Dialogs live in KnowledgePage.dialogs.test.tsx — stub here to drop Radix/cmdk RSS.
vi.mock('./KnowledgeDialogs', () => ({
  KnowledgeFormDialog: () => null,
  RejectKnowledgeDialog: () => null,
}));

function renderInsights() {
  const view = render(<KnowledgePage />);
  fireEvent.click(screen.getByRole('tab', { name: 'Insights' }));
  return view;
}

vi.mock('./useKnowledge', () => ({
  useKnowledge: (filter: unknown) => {
    mocks.filter = filter;
    return {
      data: { pages: [{ items: mocks.items, nextCursor: null }] },
      isLoading: false,
      isError: false,
      hasNextPage: mocks.hasNextPage,
      isFetchingNextPage: false,
      refetch: vi.fn(),
      fetchNextPage: vi.fn(),
    };
  },
  useSimilarKnowledge: (_itemId: string, enabled: boolean) => {
    mocks.similarEnabled = enabled;
    return {
      data: { items: mocks.similarItems },
      isLoading: false,
      isError: false,
      isFetching: false,
    };
  },
  fetchKnowledgeItem: (id: string) => mocks.fetchKnowledgeItem(id),
  useKnowledgeFlags: () => ({
    data: {
      items: [
        {
          verdict: 'wrong',
          reason: 'The command moved.',
          agentName: 'Backend',
          createdAt: '2026-10-30T12:00:00Z',
        },
      ],
    },
    isLoading: false,
    isError: false,
  }),
  useDismissKnowledgeFlags: () => mutation(vi.fn()),
  useCreateKnowledge: () => mutation(mocks.create),
  useApproveKnowledge: () => mutation(mocks.approve),
  useRejectKnowledge: () => mutation(mocks.reject),
  useEditKnowledge: () => mutation(mocks.edit),
  useSupersedeKnowledge: () => mutation(mocks.supersede),
  useMarkKnowledgeStale: () => mutation(mocks.stale),
  useExpireKnowledge: () => mutation(mocks.expire),
}));

describe('KnowledgePage', () => {
  afterEach(() => {
    cleanup();
  });

  beforeEach(() => {
    resetKnowledgePageMocks(mocks);
  });

  it('lists approved items with open flags on the Flagged tab', () => {
    mocks.items = [{ ...item, status: 'approved', openFlagCount: 1 }];
    renderInsights();
    expect(mocks.filter).toEqual({ status: 'pending' });

    fireEvent.click(screen.getByRole('tab', { name: 'Flagged' }));

    expect(screen.getByRole('tab', { name: 'Flagged' })).toHaveAttribute(
      'aria-selected',
      'true',
    );
    expect(mocks.filter).toEqual({ status: 'approved', flagged: true });
    expect(screen.getByText('Flagged by agents (1)')).toBeVisible();
    expect(screen.getByText('The command moved.')).toBeVisible();
    expect(screen.getByRole('button', { name: 'Dismiss flags' })).toBeVisible();

    mocks.items = [];
    fireEvent.click(screen.getByRole('tab', { name: 'Pending' }));
    fireEvent.click(screen.getByRole('tab', { name: 'Flagged' }));
    expect(screen.getByRole('heading', { name: 'No flagged knowledge' })).toBeVisible();
  });

  it('shows compaction provenance with openable source tickets', () => {
    mocks.items = [
      {
        ...item,
        compactionBatchId: '00000000-0000-4000-8000-000000000020',
        compactionAgentId: '00000000-0000-4000-8000-000000000010',
        compactionAgentName: 'Backend Agent',
        sourceTicketIds: [
          '00000000-0000-4000-8000-000000000004',
          'aaaaaaaa-0000-4000-8000-000000000021',
        ],
      },
    ];
    renderInsights();

    const provenance = screen.getByTestId('compaction-provenance');
    expect(provenance).toHaveTextContent('From 2 tickets');
    expect(provenance).toHaveTextContent('Proposed by Backend Agent');
    fireEvent.click(
      within(provenance).getByRole('button', { name: 'Open source ticket aaaaaaaa' }),
    );
    expect(mocks.openTicket).toHaveBeenCalledWith('aaaaaaaa-0000-4000-8000-000000000021');
  });

  it('shows a main Approve button on pending cards that approves with expectedVersion', async () => {
    renderInsights();

    fireEvent.click(screen.getByRole('button', { name: 'Approve' }));
    await waitFor(() => {
      expect(mocks.approve).toHaveBeenCalledWith({
        id: item.id,
        expectedVersion: item.version,
      });
    });
  });

  it.each([
    { similar: [] as typeof neighbor[], expectAnyway: false },
    { similar: [neighbor], expectAnyway: true },
  ])(
    'Approve anyway visibility depends on near-duplicates',
    ({ similar, expectAnyway }) => {
      mocks.similarItems = similar;
      renderInsights();

      expect(screen.getByRole('button', { name: 'Approve' })).toBeVisible();
      const anyway = screen.queryByRole('button', { name: 'Approve anyway' });
      if (expectAnyway) {
        expect(
          within(screen.getByRole('region', { name: 'Near-duplicate assist' })).getByRole(
            'button',
            { name: 'Approve anyway' },
          ),
        ).toBeVisible();
      } else {
        expect(anyway).not.toBeInTheDocument();
      }
    },
  );

  it('keeps the rejection reason on rejected cards', () => {
    mocks.items = [
      {
        ...item,
        status: 'rejected',
        policyReason: 'Manual candidates require review.',
        rejectionReason: 'One-off for this ticket; not reusable next month.',
      },
    ];
    renderInsights();

    expect(screen.getByText('Rejected:').parentElement).toHaveTextContent(
      'One-off for this ticket; not reusable next month.',
    );
    expect(screen.getByText('Policy:')).toBeVisible();
  });

  it('near-duplicate assist neighbors, approve-anyway mutation, and empty state', async () => {
    mocks.similarItems = [neighbor];
    mocks.items = [item];
    renderInsights();

    const assist = screen.getByRole('region', { name: 'Near-duplicate assist' });
    expect(within(assist).getByText(neighbor.title)).toBeVisible();
    expect(mocks.similarEnabled).toBe(true);

    fireEvent.click(screen.getByRole('tab', { name: 'Rejected' }));
    fireEvent.click(screen.getByRole('button', { name: 'Approve anyway' }));
    await waitFor(() => {
      expect(mocks.approve).toHaveBeenCalledWith({
        id: item.id,
        expectedVersion: item.version,
      });
    });

    cleanup();
    mocks.similarItems = [];
    renderInsights();
    expect(screen.getByRole('region', { name: 'Near-duplicate assist' })).toHaveTextContent(
      'No close matches',
    );
  });

  it('opens the approved neighbor from near-duplicate assist', async () => {
    const approvedNeighbor = {
      ...item,
      id: neighbor.itemId,
      status: 'approved' as const,
      title: neighbor.title,
      activeRevisionId: neighbor.revisionId,
    };
    mocks.similarItems = [neighbor];
    mocks.items = [item];
    renderInsights();

    mocks.items = [approvedNeighbor];
    const assist = screen.getByRole('region', { name: 'Near-duplicate assist' });
    fireEvent.click(within(assist).getByRole('button', { name: /Open/i }));
    await waitFor(() => {
      expect(mocks.filter).toMatchObject({ status: 'approved' });
    });
    expect(screen.getByText(neighbor.title)).toBeVisible();
  });

  it('rejects as duplicate with cited neighbor and expectedVersion', async () => {
    mocks.similarItems = [neighbor];
    renderInsights();

    fireEvent.click(screen.getByRole('button', { name: 'Reject as duplicate' }));
    await waitFor(() => {
      expect(mocks.reject).toHaveBeenCalledWith({
        id: item.id,
        expectedVersion: item.version,
        reason: expect.stringMatching(
          /Duplicate of existing approved knowledge.*Existing feedback loop.*00000000/,
        ),
      });
    });
  });

  it('starts supersede against neighbor then rejects pending as duplicate', async () => {
    mocks.similarItems = [neighbor];
    mocks.supersede.mockResolvedValue({
      ...item,
      id: '00000000-0000-4000-8000-000000000088',
      status: 'pending',
    });
    mocks.reject.mockResolvedValue({ ...item, status: 'rejected' });
    renderInsights();

    fireEvent.click(screen.getByRole('button', { name: 'Start supersede' }));
    await waitFor(() => {
      expect(mocks.fetchKnowledgeItem).toHaveBeenCalledWith(neighbor.itemId);
    });
    await waitFor(() => {
      expect(mocks.supersede).toHaveBeenCalledWith({
        id: neighbor.itemId,
        expectedVersion: 7,
        citationsFromItemId: item.id,
        replacement: {
          scope: item.scope,
          boardId: item.boardId,
          agentId: item.agentId,
          knowledgeType: item.knowledgeType,
          title: item.title,
          content: item.content,
          sourceType: item.sourceType,
          sourceId: item.sourceId,
          sourceRunId: item.sourceRunId,
          confidence: item.confidence,
        },
      });
    });
    await waitFor(() => {
      expect(mocks.reject).toHaveBeenCalledWith({
        id: item.id,
        expectedVersion: item.version,
        reason: expect.stringMatching(
          /Duplicate of existing approved knowledge.*Existing feedback loop.*00000000/,
        ),
      });
    });
  });

  it('filters by board and type comboboxes and searches loaded items', () => {
    mocks.items = [
      item,
      {
        ...item,
        id: '00000000-0000-4000-8000-000000000031',
        title: 'Security header rule',
        content: 'Always set CSP.',
        knowledgeType: 'security_rule',
      },
    ];
    renderInsights();

    const board = screen.getByRole('combobox', { name: 'Filter by board' });
    selectComboboxOption(board, 'Coppice');
    expect(board).toHaveTextContent('Coppice');
    expect(mocks.filter).toMatchObject({ boardId: '00000000-0000-4000-8000-000000000003' });

    const type = screen.getByRole('combobox', { name: 'Filter by type' });
    selectComboboxOption(type, 'Test command');
    expect(type).toHaveTextContent('Test command');
    expect(mocks.filter).toMatchObject({ knowledgeType: 'test_command' });

    fireEvent.change(screen.getByRole('searchbox', { name: 'Search knowledge' }), {
      target: { value: 'csp' },
    });
    expect(screen.getByText('Security header rule')).toBeVisible();
    expect(screen.queryByText('Fast feedback loop')).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Clear filters' }));
    expect(screen.getByText('Fast feedback loop')).toBeVisible();
    expect(board).toHaveTextContent('All scopes');
    expect(mocks.filter).toMatchObject({ boardId: undefined, knowledgeType: undefined });
  });

  it('is read-only for non-admins', () => {
    mocks.role = 'member';
    renderInsights();

    expect(screen.queryByRole('button', { name: 'Add knowledge' })).not.toBeInTheDocument();
    expect(screen.getByText(/Read-only/)).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Edit' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Approve' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Reject' })).not.toBeInTheDocument();
  });

  it('exposes stale and expire actions for approved knowledge', async () => {
    const approved = {
      ...item,
      status: 'approved' as const,
      activeRevisionId: item.revisionId,
      expiresAt: null,
    };
    mocks.items = [approved];
    renderInsights();

    fireEvent.click(screen.getByRole('button', { name: 'Mark stale' }));
    await waitFor(() => {
      expect(mocks.stale).toHaveBeenCalledWith({
        id: approved.id,
        expectedVersion: approved.version,
      });
    });

    fireEvent.click(screen.getByRole('button', { name: 'Expire now' }));
    await waitFor(() => {
      expect(mocks.expire).toHaveBeenCalledWith({
        id: approved.id,
        expectedVersion: approved.version,
      });
    });
  });
});
