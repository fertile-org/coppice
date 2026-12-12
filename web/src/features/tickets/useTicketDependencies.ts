import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { apiFetch } from '../../lib/api';
import { ticketsQueryKey } from '../board/useTickets';
import { ticketQueryKey } from './useTicket';

export interface DependencyLink {
  id: string;
  title: string;
  met: boolean;
}

export function ticketDependenciesQueryKey(ticketId: string) {
  return ['ticket-dependencies', ticketId] as const;
}

async function fetchDependencies(ticketId: string): Promise<DependencyLink[]> {
  const res = await apiFetch(`/api/tickets/${ticketId}/dependencies`);
  return res.json() as Promise<DependencyLink[]>;
}

async function addDependency(
  ticketId: string,
  dependsOnTicketId: string,
): Promise<void> {
  await apiFetch(`/api/tickets/${ticketId}/dependencies`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ dependsOnTicketId }),
  });
}

async function removeDependency(
  ticketId: string,
  dependsOnTicketId: string,
): Promise<void> {
  await apiFetch(`/api/tickets/${ticketId}/dependencies/${dependsOnTicketId}`, {
    method: 'DELETE',
  });
}

function invalidateDependencyViews(
  queryClient: ReturnType<typeof useQueryClient>,
  ticketId: string,
  boardId: string,
) {
  void queryClient.invalidateQueries({
    queryKey: ticketDependenciesQueryKey(ticketId),
  });
  void queryClient.invalidateQueries({ queryKey: ticketQueryKey(ticketId) });
  void queryClient.invalidateQueries({ queryKey: ticketsQueryKey(boardId) });
}

export function useTicketDependencies(ticketId: string) {
  return useQuery({
    queryKey: ticketDependenciesQueryKey(ticketId),
    queryFn: () => fetchDependencies(ticketId),
  });
}

export function useAddDependency(ticketId: string, boardId: string) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (dependsOnTicketId: string) =>
      addDependency(ticketId, dependsOnTicketId),
    onSuccess: () => invalidateDependencyViews(queryClient, ticketId, boardId),
  });
}

export function useRemoveDependency(ticketId: string, boardId: string) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (dependsOnTicketId: string) =>
      removeDependency(ticketId, dependsOnTicketId),
    onSuccess: () => invalidateDependencyViews(queryClient, ticketId, boardId),
  });
}
