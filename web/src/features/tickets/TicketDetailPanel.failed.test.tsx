import '@testing-library/jest-dom/vitest';
import { describe, expect, it, vi } from 'vitest';
import { render, screen } from '@testing-library/react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { MemoryRouter } from 'react-router-dom';
import { ToastProvider } from '../../components/ToastProvider';
import { KeyboardProvider } from '../keyboard/KeyboardProvider';
import type { Ticket } from '../board/useTickets';
import { TicketDetailPanel } from './TicketDetailPanel';

vi.mock('../agents/useAgents', () => ({
  useAgents: () => ({ data: [] }),
}));

vi.mock('./useTicket', () => ({
  useTicketChildren: () => ({ data: [] }),
  useUpdateTicket: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useUploadAttachment: () => ({ mutateAsync: vi.fn(), isPending: false }),
  COMMENTS_PAGE_SIZE: 200,
  fetchOlderComments: vi.fn(),
  useComments: () => ({ data: [], isLoading: false, isError: false }),
  useCreateComment: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useTicketGitInfo: () => ({ data: undefined, isLoading: false }),
  ticketQueryKey: (ticketId: string) => ['ticket', ticketId],
  commentsQueryKey: (ticketId: string) => ['comments', ticketId],
}));

vi.mock('../designs/useDesigns', () => ({
  useDesigns: () => ({ data: [] }),
}));

vi.mock('./useAgentRuns', () => ({
  isActiveRunStatus: () => false,
  useAgentRuns: () => ({ data: [] }),
}));

vi.mock('./RestartChoice', () => ({
  RestartChoice: () => <div data-testid="restart-choice">Restart</div>,
}));

vi.mock('./TicketDependenciesSection', () => ({
  TicketDependenciesSection: () => null,
}));

const baseTicket: Ticket = {
  id: '00000000-0000-0000-0000-000000000001',
  boardId: '00000000-0000-0000-0000-000000000002',
  title: 'Test ticket',
  description: 'Ticket description',
  status: 'in_progress',
  createdBy: 'user',
  createdAt: '2026-06-08T00:00:00.000Z',
  updatedAt: '2026-06-08T00:00:00.000Z',
  lastActivityAt: '2026-06-08T00:00:00.000Z',
};

function renderPanel(ticket: Ticket) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <KeyboardProvider>
          <ToastProvider>
            <TicketDetailPanel ticket={ticket} />
          </ToastProvider>
        </KeyboardProvider>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

describe('TicketDetailPanel failed callout', () => {
  it('shows the failure callout above restart when the last run failed', () => {
    renderPanel({
      ...baseTicket,
      substatus: 'blocked_by_error',
      substatusDisplay: {
        label: 'Failed',
        detail: 'Tests failed: 3 of 41',
        tone: 'failed',
      },
    });

    expect(screen.getByText('The last run failed')).toBeVisible();
    expect(screen.getByText('Tests failed: 3 of 41')).toBeVisible();
    expect(screen.getByTestId('restart-choice')).toBeVisible();
    expect(screen.queryByText('Blocked')).toBeNull();
  });
});
