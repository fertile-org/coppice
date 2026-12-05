import '@testing-library/jest-dom/vitest';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen, waitFor } from '@testing-library/react';
import { MemoryRouter, Route, Routes, useLocation } from 'react-router-dom';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ApiError } from '../../lib/api';
import { TicketDeepLinkPage } from './TicketDeepLinkPage';

const apiFetch = vi.hoisted(() => vi.fn());

vi.mock('../../lib/api', async () => {
  const actual = await vi.importActual<typeof import('../../lib/api')>('../../lib/api');
  return {
    ...actual,
    apiFetch: (...args: unknown[]) => apiFetch(...args),
  };
});

function LocationProbe() {
  const location = useLocation();
  return (
    <div data-testid="location">
      {location.pathname}
      {location.search}
    </div>
  );
}

function renderDeepLink(ticketId: string) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <MemoryRouter initialEntries={[`/tickets/${ticketId}`]}>
      <QueryClientProvider client={client}>
        <LocationProbe />
        <Routes>
          <Route path="/tickets/:ticketId" element={<TicketDeepLinkPage />} />
          <Route path="/boards/:boardId" element={<p>Board</p>} />
        </Routes>
      </QueryClientProvider>
    </MemoryRouter>,
  );
}

afterEach(() => {
  apiFetch.mockReset();
});

describe('TicketDeepLinkPage', () => {
  it('redirects to the board drawer when the ticket exists', async () => {
    apiFetch.mockResolvedValue(
      new Response(
        JSON.stringify({
          id: 'h7qc6q5l235m',
          boardId: 'board-1',
          title: 'Browser fixtures',
          status: 'backlog',
          createdBy: 'human',
          createdAt: '2026-01-01T00:00:00.000Z',
          updatedAt: '2026-01-01T00:00:00.000Z',
          lastActivityAt: '2026-01-01T00:00:00.000Z',
        }),
        { status: 200, headers: { 'Content-Type': 'application/json' } },
      ),
    );

    renderDeepLink('h7qc6q5l235m');

    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent(
        '/boards/board-1?ticket=h7qc6q5l235m',
      );
    });
    expect(apiFetch).toHaveBeenCalledWith('/api/tickets/h7qc6q5l235m');
  });

  it('shows Ticket not found on 404', async () => {
    apiFetch.mockRejectedValue(new ApiError(404, 'missing'));

    renderDeepLink('zz00zz00zz00');

    expect(await screen.findByRole('alert')).toHaveTextContent('Ticket not found');
    expect(screen.getByTestId('location')).toHaveTextContent('/tickets/zz00zz00zz00');
  });
});
