import '@testing-library/jest-dom/vitest';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MemoryRouter, Route, Routes, useLocation } from 'react-router-dom';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ApiError } from '../lib/api';
import { TicketMarkdown } from './TicketMarkdown';

const apiFetch = vi.hoisted(() => vi.fn());
const openTicket = vi.hoisted(() => vi.fn());

vi.mock('../lib/api', async () => {
  const actual = await vi.importActual<typeof import('../lib/api')>('../lib/api');
  return {
    ...actual,
    apiFetch: (...args: unknown[]) => apiFetch(...args),
  };
});

vi.mock('../features/tickets/useOpenTicket', () => ({
  useOpenTicket: () => openTicket,
}));

function LocationProbe() {
  const location = useLocation();
  return <div data-testid="location">{`${location.pathname}${location.search}`}</div>;
}

function renderMarkdown(markdown: string) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <MemoryRouter initialEntries={['/boards/board-1']}>
      <QueryClientProvider client={client}>
        <LocationProbe />
        <Routes>
          <Route path="/boards/:boardId" element={<TicketMarkdown>{markdown}</TicketMarkdown>} />
          <Route path="/settings/usage" element={<p>Usage</p>} />
        </Routes>
      </QueryClientProvider>
    </MemoryRouter>,
  );
}

function ticketJson(id: string, title: string, status = 'ready') {
  return {
    id,
    boardId: 'board-1',
    title,
    status,
    createdBy: 'human',
    createdAt: '2026-01-01T00:00:00.000Z',
    updatedAt: '2026-01-01T00:00:00.000Z',
    lastActivityAt: '2026-01-01T00:00:00.000Z',
  };
}

afterEach(() => {
  apiFetch.mockReset();
  openTicket.mockReset();
});

describe('TicketMarkdown ticket deeplinks', () => {
  it('renders a resolved ID as Option B chip and opens on click', async () => {
    apiFetch.mockResolvedValue(
      new Response(JSON.stringify(ticketJson('h7qc6q5l235m', 'Browser fixtures')), {
        status: 200,
        headers: { 'Content-Type': 'application/json' },
      }),
    );

    renderMarkdown('Depends on h7qc6q5l235m next.');

    const chip = await screen.findByTestId('ticket-reference-chip');
    expect(chip).toHaveAttribute('href', '/tickets/h7qc6q5l235m');
    expect(chip).toHaveTextContent('h7qc6q5l235m');
    expect(chip).toHaveTextContent('Browser fixtures');

    fireEvent.click(chip);
    expect(openTicket).toHaveBeenCalledWith('h7qc6q5l235m');
  });

  it('keeps verification and 404 ids as plain text with no error UI', async () => {
    apiFetch.mockRejectedValue(new ApiError(404, 'missing'));

    renderMarkdown('Run verification on `zz00zz00zz00` first.');

    expect(screen.getByText(/verification/)).toBeInTheDocument();
    expect(screen.queryByTestId('ticket-reference-chip')).not.toBeInTheDocument();
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();

    await waitFor(() => {
      expect(apiFetch).toHaveBeenCalledWith('/api/tickets/zz00zz00zz00');
    });
    expect(screen.getByText('zz00zz00zz00').tagName).toBe('CODE');
  });

  it('navigates same-origin markdown links in-app and keeps external blank', async () => {
    renderMarkdown(
      'See [Usage](/settings/usage) and [docs](https://example.com/a).',
    );

    const usage = screen.getByRole('link', { name: 'Usage' });
    expect(usage).toHaveAttribute('href', '/settings/usage');
    expect(usage).not.toHaveAttribute('target');

    const external = screen.getByRole('link', { name: 'docs' });
    expect(external).toHaveAttribute('href', 'https://example.com/a');
    expect(external).toHaveAttribute('target', '_blank');
    expect(external).toHaveAttribute('rel', 'noreferrer');

    fireEvent.click(usage);
    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent('/settings/usage');
    });
    expect(screen.getByText('Usage')).toBeInTheDocument();
  });
});
