import '@testing-library/jest-dom/vitest';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { ApiError } from '../../lib/api';
import { selectComboboxOption } from '../../test/combobox';
import type { Ticket } from '../board/useTickets';
import { TicketDependenciesSection } from './TicketDependenciesSection';

const depsState = vi.hoisted(() => ({
  data: [] as { id: string; title: string; met: boolean }[],
  isLoading: false,
  isError: false,
  refetch: vi.fn(),
}));

const addMutate = vi.hoisted(() => vi.fn());
const removeMutate = vi.hoisted(() => vi.fn());

const boardTickets = vi.hoisted(() => ({
  data: [] as Ticket[],
}));

vi.mock('./useTicketDependencies', () => ({
  useTicketDependencies: () => ({
    data: depsState.data,
    isLoading: depsState.isLoading,
    isError: depsState.isError,
    refetch: depsState.refetch,
  }),
  useAddDependency: () => ({
    mutateAsync: addMutate,
    isPending: false,
  }),
  useRemoveDependency: () => ({
    mutateAsync: removeMutate,
    isPending: false,
  }),
}));

vi.mock('../board/useTickets', () => ({
  useTickets: () => ({ data: boardTickets.data }),
}));

const ticket: Ticket = {
  id: 'waiter000001',
  boardId: 'board-1',
  title: 'Waiting ticket',
  status: 'backlog',
  createdBy: 'user',
  createdAt: '2026-08-03T00:00:00.000Z',
  updatedAt: '2026-08-03T00:00:00.000Z',
  lastActivityAt: '2026-08-03T00:00:00.000Z',
};

function renderSection(overrides: Partial<Ticket> = {}) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <TicketDependenciesSection ticket={{ ...ticket, ...overrides }} />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

describe('TicketDependenciesSection', () => {
  beforeEach(() => {
    depsState.data = [];
    depsState.isLoading = false;
    depsState.isError = false;
    depsState.refetch.mockReset();
    addMutate.mockReset();
    removeMutate.mockReset();
    boardTickets.data = [
      {
        ...ticket,
        id: 'k3f9abcd1234',
        title: 'Dependency table, API and cycle check',
        status: 'in_progress',
      },
      {
        ...ticket,
        id: 'a71cmerged001',
        title: 'Show Failed instead of Blocked',
        status: 'done',
      },
      ticket,
    ];
  });

  it('shows the exact empty-state copy', () => {
    renderSection();
    expect(
      screen.getByText('No dependencies. This ticket can start any time.'),
    ).toBeVisible();
  });

  it('lists merged and open links and removes a dependency', async () => {
    depsState.data = [
      {
        id: 'k3f9abcd1234',
        title: 'Dependency table, API and cycle check',
        met: false,
      },
      {
        id: 'a71cmerged001',
        title: 'Show Failed instead of Blocked',
        met: true,
      },
    ];
    removeMutate.mockResolvedValue(undefined);
    renderSection();

    expect(screen.getByText('In Progress')).toBeVisible();
    expect(screen.getByText('Merged')).toBeVisible();
    fireEvent.click(
      screen.getByRole('button', { name: 'Remove dependency #k3f9' }),
    );
    await waitFor(() => {
      expect(removeMutate).toHaveBeenCalledWith('k3f9abcd1234');
    });
  });

  it('adds from the board picker and shows cycle errors inline', async () => {
    addMutate
      .mockRejectedValueOnce(
        new ApiError(400, '{"message":"That dependency would create a cycle."}'),
      )
      .mockResolvedValueOnce(undefined);
    renderSection();

    fireEvent.click(screen.getByRole('button', { name: 'Add dependency' }));
    selectComboboxOption(
      screen.getByLabelText('Add dependency'),
      /Dependency table, API and cycle check/,
    );
    await waitFor(() => {
      expect(
        screen.getByText('That dependency would create a cycle.'),
      ).toBeVisible();
    });

    selectComboboxOption(
      screen.getByLabelText('Add dependency'),
      /Show Failed instead of Blocked/,
    );
    await waitFor(() => {
      expect(addMutate).toHaveBeenLastCalledWith('a71cmerged001');
    });
  });

  it('shows a load error with Try again', () => {
    depsState.isError = true;
    renderSection();
    expect(screen.getByText("Couldn't load dependencies. Try again.")).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    expect(depsState.refetch).toHaveBeenCalled();
  });
});
