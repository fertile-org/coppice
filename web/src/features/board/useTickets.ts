import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { isEventSocketOpen } from '../ws/socketState';
import { apiFetch } from '../../lib/api';
import type {
  PendingRecommendation,
  PendingSplitRecommendation,
} from '../../lib/schemas/ticket';
import type { TicketStatus } from './columns';
import type { TicketGitState } from '../tickets/gitStateCopy';

/** Mirrors server `status_requires_clear_deps` (Ready+ / work columns). */
function statusRequiresClearDeps(status: TicketStatus): boolean {
  return (
    status === 'ready' ||
    status === 'in_progress' ||
    status === 'in_review' ||
    status === 'in_qa' ||
    status === 'wait_for_final_review' ||
    status === 'done'
  );
}

export type SubstatusTone = 'waiting' | 'blocked' | 'failed';

export interface SubstatusDisplay {
  label: string;
  detail?: string;
  tone: SubstatusTone;
}

export interface HumanReview {
  headSha: string;
  shortSha: string;
  stale: boolean;
  /** True after the accepted commit has been merged. */
  merged?: boolean;
  /** Where the ticket's branch stands, from accept to merge and push. */
  gitState: TicketGitState;
  gitStateReason?: string | null;
  /** The merge happened automatically after a clean agent review. */
  acceptedByCoppice: boolean;
  mergedSha?: string | null;
  /** The branch the accepted commit was merged into. */
  mergedBaseBranch?: string | null;
  commentIds: string[];
  runIds: string[];
}

export interface ReviewerBrief {
  howItWorks?: string | null;
  changesFromPlan?: string | null;
  lookHereFirst?: string | null;
  commitSha?: string | null;
}

export type CriterionStatus = 'met' | 'not_met' | 'not_checked';

export interface PlanCriterion {
  text: string;
  status: CriterionStatus;
  evidence?: string | null;
  /** Stable filenames under /api/tickets/{id}/qa-evidence/. */
  screenshots?: string[];
  /** Captions paired with screenshots by index when lengths match. */
  steps?: string[];
}

export interface ApprovedPlan {
  planId: string;
  markdown: string;
  steps: string[];
  /** Commit SHA the stored criteria were written for, when a row exists. */
  criteriaCommitSha?: string | null;
  /** Acceptance criteria with the result for the reviewed commit. */
  criteria?: PlanCriterion[];
}

export interface PendingPlan {
  planId: string;
  revision: number;
  markdown: string;
  changeRequests: string[];
  /** The planner judged the change trivial enough to skip Human Review. */
  suggestSkipHumanReview?: boolean;
}

export interface PlanQuestion {
  question: string;
  choices?: string[];
  /** The answer the planner would pick. */
  recommended?: string | null;
}

export interface PlanQuestions {
  questions: PlanQuestion[];
  answers: string[];
  /** True until the answers are sent. */
  waiting: boolean;
  /** 1-based set. Missing on older responses means the first set. */
  round?: number;
}

/** One sub-ticket in a plan split, in run order. */
export interface SplitChildProgress {
  id: string;
  title: string;
  status: TicketStatus;
  position: number;
  archived: boolean;
  merged: boolean;
}

/** Shared by the parent and each sub-ticket. `position` is set only on a child. */
export interface SplitProgress {
  parentTicketId: string;
  parentTitle: string;
  position?: number | null;
  count: number;
  mergedCount: number;
  autoStart: boolean;
  activeChildId?: string | null;
  nextActor: string;
  children: SplitChildProgress[];
}

/** Unmet dependency shown on board cards and ticket detail. */
export interface WaitingOnTicket {
  id: string;
  title: string;
}

export interface Ticket {
  id: string;
  boardId: string;
  repoId?: string;
  title: string;
  /** Absent in board lists; the ticket view loads it. */
  description?: string;
  status: TicketStatus;
  substatus?: string;
  substatusMetadata?: Record<string, unknown>;
  priority?: string;
  /** Unmet dependencies only; omitted or empty when clear. */
  waitingOn?: WaitingOnTicket[];
  assigneeAgentId?: string;
  /** PM offered on an unassigned Backlog ticket. Absent once anyone is assigned. */
  suggestedAssignee?: { id: string; name: string } | null;
  ownerUserId?: string;
  branchName?: string;
  createdBy: string;
  createdById?: string;
  createdAt: string;
  updatedAt: string;
  lastActivityAt: string;
  substatusDisplay?: SubstatusDisplay;
  pendingAssignRecommendation?: PendingRecommendation | null;
  parentTicketId?: string | null;
  pendingSplitRecommendation?: PendingSplitRecommendation | null;
  clarificationRound?: number;
  hasActiveRun?: boolean;
  skipPlanning?: boolean;
  skipHumanReview?: boolean;
  autoMerge?: boolean;
  planApproved?: boolean;
  latestPlanRunStatus?: string | null;
  approvedPlan?: ApprovedPlan | null;
  /** In Plan Review: the plan waiting for approval. */
  pendingPlan?: PendingPlan | null;
  planQuestions?: PlanQuestions | null;
  /** In Plan Review: a plan exists to approve. */
  hasPlan?: boolean;
  /** Split into sub-tickets at Plan Review. */
  splitParent?: boolean;
  /** Ordered sub-tickets. Present on the parent and on each child. */
  splitProgress?: SplitProgress | null;
  /** Every sub-ticket is Done and merged. */
  verifyAvailable?: boolean;
  archivedAt?: string | null;
  attachmentIds?: string[];
  attachments?: {
    id: string;
    filename: string;
    contentType: string;
    sizeBytes: number;
  }[];
  humanReview?: HumanReview | null;
  reviewerBrief?: ReviewerBrief | null;
}

/**
 * Run start/finish and ticket updates arrive over the event socket, so the
 * board polls only while that socket is down and a run is live.
 */
export function boardRefetchInterval(
  tickets: Pick<Ticket, 'hasActiveRun'>[] | undefined,
  socketOpen: boolean,
): number | false {
  if (socketOpen) return false;
  return tickets?.some((ticket) => ticket.hasActiveRun) ? 3000 : false;
}

/** Prefix for all ticket-list queries for a board (any includeArchived variant). */
export function ticketsQueryKey(boardId: string) {
  return ['tickets', boardId] as const;
}

function ticketsListQueryKey(boardId: string, includeArchived: boolean) {
  return [...ticketsQueryKey(boardId), includeArchived] as const;
}

async function fetchTickets(
  boardId: string,
  includeArchived: boolean,
): Promise<Ticket[]> {
  const params = includeArchived ? '?includeArchived=true' : '';
  const res = await apiFetch(`/api/boards/${boardId}/tickets${params}`);
  return res.json() as Promise<Ticket[]>;
}

export type CreateTicketInput = {
  title: string;
  description?: string;
  repoId?: string | null;
  priority?: string;
};

async function createTicket(
  boardId: string,
  input: CreateTicketInput,
): Promise<Ticket> {
  const body: Record<string, unknown> = { title: input.title };
  if (input.description !== undefined) body.description = input.description;
  if (input.repoId !== undefined) body.repoId = input.repoId;
  if (input.priority !== undefined) body.priority = input.priority;
  const res = await apiFetch(`/api/boards/${boardId}/tickets`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  });
  return res.json() as Promise<Ticket>;
}

async function patchTicketStatus(
  ticketId: string,
  status: TicketStatus,
  force = false,
): Promise<Ticket> {
  const body: { status: TicketStatus; force?: boolean } = { status };
  if (force) body.force = true;
  const res = await apiFetch(`/api/tickets/${ticketId}/status`, {
    method: 'PATCH',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  });
  return res.json() as Promise<Ticket>;
}

export function useTickets(
  boardId: string | undefined,
  includeArchived = false,
) {
  return useQuery({
    queryKey: ticketsListQueryKey(boardId ?? '', includeArchived),
    queryFn: () => fetchTickets(boardId!, includeArchived),
    enabled: Boolean(boardId),
    refetchInterval: (query) => boardRefetchInterval(query.state.data, isEventSocketOpen()),
  });
}

export function useCreateTicket(boardId: string) {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (input: CreateTicketInput) => createTicket(boardId, input),
    onSuccess: () => {
      void queryClient.invalidateQueries({
        queryKey: ticketsQueryKey(boardId),
      });
    },
  });
}

export function useStartPlanRun(boardId: string) {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: async (ticketId: string) => {
      const res = await apiFetch(`/api/tickets/${ticketId}/plan-runs`, {
        method: 'POST',
      });
      return res.json() as Promise<Ticket>;
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({
        queryKey: ticketsQueryKey(boardId),
      });
    },
  });
}

export function useUpdateTicketStatus(
  boardId: string,
  includeArchived = false,
) {
  const queryClient = useQueryClient();
  const listKey = ticketsListQueryKey(boardId, includeArchived);

  return useMutation({
    mutationFn: ({
      ticketId,
      status,
      force,
    }: {
      ticketId: string;
      status: TicketStatus;
      force?: boolean;
    }) => patchTicketStatus(ticketId, status, force),
    onMutate: async ({ ticketId, status, force }) => {
      await queryClient.cancelQueries({ queryKey: ticketsQueryKey(boardId) });
      const previous = queryClient.getQueryData<Ticket[]>(listKey);
      const current = previous?.find((ticket) => ticket.id === ticketId);
      // Skip optimistic paint when unmet deps may trigger the Force-start dialog.
      const mayForceDialog =
        !force &&
        Boolean(current?.waitingOn?.length) &&
        statusRequiresClearDeps(status);
      if (!mayForceDialog) {
        const updatedAt = new Date().toISOString();
        queryClient.setQueryData<Ticket[]>(listKey, (old) =>
          old?.map((ticket) =>
            ticket.id === ticketId ? { ...ticket, status, updatedAt } : ticket,
          ),
        );
      }
      return { previous };
    },
    onError: (_error, _variables, context) => {
      if (context?.previous) {
        queryClient.setQueryData(listKey, context.previous);
      }
    },
    onSettled: () => {
      void queryClient.invalidateQueries({
        queryKey: ticketsQueryKey(boardId),
      });
    },
  });
}
