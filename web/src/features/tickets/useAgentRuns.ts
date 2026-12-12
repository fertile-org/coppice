import {
  useMutation,
  useQuery,
  useQueryClient,
  type QueryClient,
} from '@tanstack/react-query';
import { ApiError, apiFetch } from '../../lib/api';
import {
  agentRunSchema,
  type AgentRun,
  type RunStatus,
} from '../../lib/schemas/agentRun';
import { commentsQueryKey, ticketQueryKey } from './useTicket';
import { z } from 'zod';

export function agentRunsQueryKey(ticketId: string) {
  return ['agent-runs', ticketId] as const;
}

const runsListSchema = z.object({
  runs: z.array(agentRunSchema),
});

const singleRunSchema = z.object({
  run: agentRunSchema,
});

async function fetchAgentRuns(ticketId: string): Promise<AgentRun[]> {
  const res = await apiFetch(`/api/tickets/${ticketId}/runs`);
  const data = runsListSchema.parse(await res.json());
  return data.runs;
}

async function postRunAgent(
  ticketId: string,
  options: { force?: boolean } = {},
): Promise<AgentRun> {
  const res = await apiFetch(`/api/tickets/${ticketId}/run-agent`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(options.force ? { force: true } : {}),
  });
  const data = singleRunSchema.parse(await res.json());
  return data.run;
}

async function postStopRun(runId: string): Promise<AgentRun> {
  const res = await apiFetch(`/api/agent-runs/${runId}/stop`, {
    method: 'POST',
  });
  const data = singleRunSchema.parse(await res.json());
  return data.run;
}

async function postRetryRun(runId: string): Promise<AgentRun> {
  const res = await apiFetch(`/api/agent-runs/${runId}/retry`, {
    method: 'POST',
  });
  const data = singleRunSchema.parse(await res.json());
  return data.run;
}

export function isActiveRunStatus(status: RunStatus): boolean {
  return status === 'queued' || status === 'running';
}

export function shouldPollRunForReconciliation(run: AgentRun): boolean {
  return isActiveRunStatus(run.status) || run.endedAt == null;
}

/**
 * Poll while a run is active. `ticketSaysActive` is the ticket's
 * `hasActiveRun`: when it disagrees with a cached list that has no active
 * run, keep polling until the list catches up.
 */
export function agentRunsRefetchInterval(
  runs: AgentRun[] | undefined,
  ticketSaysActive = false,
): number | false {
  if (runs?.some(shouldPollRunForReconciliation)) {
    return 3000;
  }
  if (ticketSaysActive) {
    return 3000;
  }
  return false;
}

function invalidateRunRelated(queryClient: QueryClient, ticketId: string) {
  void queryClient.invalidateQueries({ queryKey: agentRunsQueryKey(ticketId) });
  void queryClient.invalidateQueries({ queryKey: ticketQueryKey(ticketId) });
  void queryClient.invalidateQueries({ queryKey: commentsQueryKey(ticketId) });
}

export function useAgentRuns(
  ticketId: string | undefined,
  options: { ticketSaysActive?: boolean } = {},
) {
  const ticketSaysActive = options.ticketSaysActive ?? false;
  return useQuery({
    queryKey: agentRunsQueryKey(ticketId ?? ''),
    queryFn: () => fetchAgentRuns(ticketId!),
    enabled: Boolean(ticketId),
    refetchInterval: (query) => {
      return agentRunsRefetchInterval(query.state.data, ticketSaysActive);
    },
  });
}

/** run-agent answers 409 when the ticket already has an active run. */
export function isActiveRunConflict(error: unknown): boolean {
  return error instanceof ApiError && error.status === 409;
}

export function patchAgentRunStatusInCache(
  queryClient: QueryClient,
  ticketId: string,
  runId: string,
  status: RunStatus,
) {
  queryClient.setQueryData<AgentRun[]>(agentRunsQueryKey(ticketId), (old) => {
    if (!old) return old;
    const index = old.findIndex((item) => item.id === runId);
    if (index === -1) return old;
    const next = [...old];
    next[index] = { ...next[index], status };
    return next;
  });
}

export function upsertAgentRunInCache(
  queryClient: QueryClient,
  ticketId: string,
  run: AgentRun,
) {
  queryClient.setQueryData<AgentRun[]>(agentRunsQueryKey(ticketId), (old) => {
    const prev = old ?? [];
    const index = prev.findIndex((item) => item.id === run.id);
    if (index === -1) {
      return [run, ...prev];
    }
    const next = [...prev];
    next[index] = run;
    return next;
  });
}

export function useRunAgent(ticketId: string) {
  const queryClient = useQueryClient();

  return useMutation({
    // Optional arg so mutateAsync() / mutate() stay valid without force.
    mutationFn: (options?: { force?: boolean }) =>
      postRunAgent(ticketId, options ?? {}),
    onSuccess: (run) => {
      upsertAgentRunInCache(queryClient, ticketId, run);
      invalidateRunRelated(queryClient, ticketId);
      void queryClient.invalidateQueries({ queryKey: ['tickets'] });
    },
    // The cached runs list missed a run the server already has: refetch so
    // the drawer shows Stop instead of waiting for a reload.
    onError: (error) => {
      if (isActiveRunConflict(error)) {
        invalidateRunRelated(queryClient, ticketId);
        void queryClient.invalidateQueries({ queryKey: ['tickets'] });
      }
    },
  });
}

export function useStopRun(ticketId: string) {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (runId: string) => postStopRun(runId),
    onSuccess: () => {
      invalidateRunRelated(queryClient, ticketId);
      void queryClient.invalidateQueries({ queryKey: ['tickets'] });
    },
  });
}

export function useRetryRun(ticketId: string) {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (runId: string) => postRetryRun(runId),
    onSuccess: () => invalidateRunRelated(queryClient, ticketId),
  });
}
