import {
  useMutation,
  useQuery,
  useQueryClient,
  type QueryClient,
} from '@tanstack/react-query';
import { apiFetch } from '../../lib/api';
import type { CreateCommentInput, UpdateStatusInput, UpdateTicketInput } from '../../lib/schemas/ticket';
import { ticketsQueryKey, type Ticket } from '../board/useTickets';
import type { TicketStatus } from '../board/columns';
import type { TicketGitState } from './gitStateCopy';
import { PLAN_COPY } from '../plan/copy';
import { agentRunsQueryKey, upsertAgentRunInCache } from './useAgentRuns';
import type { AgentRun } from '../../lib/schemas/agentRun';

export { useAgents, type AgentSummary } from '../agents/useAgents';

export interface CommentAttachment {
  id: string;
  filename: string;
  contentType: string;
  sizeBytes: number;
}

export interface Comment {
  id: string;
  ticketId: string;
  authorType: 'human' | 'agent' | 'system';
  authorId?: string;
  body: string;
  intent: string;
  mentions: unknown;
  attachmentIds: string[];
  attachments: CommentAttachment[];
  createdAt: string;
}

export interface AttachmentUpload {
  id: string;
  filename: string;
  contentType: string;
  sizeBytes: number;
}

export interface StartedRunSummary {
  runId: string;
  agentId: string;
  agentKey: string;
  jobType: string;
}

export interface CreateCommentResponse extends Comment {
  startedRuns?: StartedRunSummary[];
}

export function ticketQueryKey(ticketId: string) {
  return ['ticket', ticketId] as const;
}

export function commentsQueryKey(ticketId: string) {
  return ['comments', ticketId] as const;
}

export function gitInfoQueryKey(ticketId: string) {
  return ['ticket-git-info', ticketId] as const;
}

export function childrenQueryKey(ticketId: string) {
  return ['ticket-children', ticketId] as const;
}

export interface TicketGitInfo {
  ticketBranch: string;
  worktreePath: string;
  worktreeExists: boolean;
  defaultBranch: string;
  branches: string[];
  remoteUrl?: string | null;
  prCreateUrl?: string | null;
  prUrl?: string | null;
  forgeTokenConfigured?: boolean;
  pushEnabled?: boolean;
  canPush?: boolean;
  canCreatePr?: boolean;
  pushDisabledReason?: string | null;
  createPrDisabledReason?: string | null;
  githubAccess?: 'saved' | 'gh' | 'none';
  ghInstalled?: boolean;
  githubHost?: string;
  /** Rechecked server-side on every read, so fresher than the ticket's. */
  gitState?: TicketGitState;
  gitStateReason?: string | null;
}

export interface MergeBranchResponse {
  merge: {
    baseBranch: string;
    ticketBranch: string;
    headSha: string;
    message: string;
  };
}

export interface RebaseBranchResponse {
  rebase: {
    baseBranch: string;
    ontoRef: string;
    ticketBranch: string;
    headSha: string;
    message: string;
  };
}

async function fetchTicket(ticketId: string): Promise<Ticket> {
  const res = await apiFetch(`/api/tickets/${ticketId}`);
  return res.json() as Promise<Ticket>;
}

async function patchTicket(
  ticketId: string,
  body: UpdateTicketInput,
): Promise<Ticket> {
  const res = await apiFetch(`/api/tickets/${ticketId}`, {
    method: 'PATCH',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  });
  return res.json() as Promise<Ticket>;
}

async function patchTicketStatus(
  ticketId: string,
  body: UpdateStatusInput,
): Promise<Ticket> {
  const res = await apiFetch(`/api/tickets/${ticketId}/status`, {
    method: 'PATCH',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  });
  return res.json() as Promise<Ticket>;
}

/** Comments per page; the server returns the newest page first. */
export const COMMENTS_PAGE_SIZE = 200;

async function fetchComments(ticketId: string): Promise<Comment[]> {
  const res = await apiFetch(`/api/tickets/${ticketId}/comments?limit=${COMMENTS_PAGE_SIZE}`);
  return res.json() as Promise<Comment[]>;
}

/** Comments older than `before`, newest first, and the cursor for the page after. */
export async function fetchOlderComments(
  ticketId: string,
  before: string,
): Promise<{ comments: Comment[]; nextBefore: string | null }> {
  const res = await apiFetch(
    `/api/tickets/${ticketId}/comments?limit=${COMMENTS_PAGE_SIZE}&before=${before}`,
  );
  return {
    comments: (await res.json()) as Comment[],
    nextBefore: res.headers?.get?.('x-next-before') ?? null,
  };
}

async function postComment(
  ticketId: string,
  body: CreateCommentInput,
): Promise<CreateCommentResponse> {
  const res = await apiFetch(`/api/tickets/${ticketId}/comments`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  });
  return res.json() as Promise<CreateCommentResponse>;
}

async function uploadAttachment(file: File): Promise<AttachmentUpload> {
  const formData = new FormData();
  formData.append('file', file);
  const res = await apiFetch('/api/attachments', {
    method: 'POST',
    body: formData,
  });
  return res.json() as Promise<AttachmentUpload>;
}

async function assignTicketAgent(
  ticketId: string,
  agentId: string | null,
): Promise<Ticket> {
  const res = await apiFetch(`/api/tickets/${ticketId}/assign`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ agentId }),
  });
  return res.json() as Promise<Ticket>;
}

async function postFinalApprove(ticketId: string): Promise<Ticket> {
  const res = await apiFetch(`/api/tickets/${ticketId}/final-approve`, {
    method: 'POST',
  });
  return res.json() as Promise<Ticket>;
}

async function fetchTicketGitInfo(ticketId: string): Promise<TicketGitInfo> {
  const res = await apiFetch(`/api/tickets/${ticketId}/git-info`);
  return res.json() as Promise<TicketGitInfo>;
}

async function postMergeBranch(
  ticketId: string,
  baseBranch: string,
): Promise<MergeBranchResponse> {
  const res = await apiFetch(`/api/tickets/${ticketId}/merge-branch`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ baseBranch }),
  });
  return res.json() as Promise<MergeBranchResponse>;
}

type ResolveConflictBody = {
  baseBranch: string;
  files: string[];
  /** A merge conflict on a Done ticket moves it back to In Progress. */
  operation: 'merge' | 'rebase';
  /** Picker selection. The server uses its preselection rule when omitted. */
  agentId?: string;
};

async function postResolveConflict(
  ticketId: string,
  body: ResolveConflictBody,
): Promise<{ run: { id: string } }> {
  const res = await apiFetch(`/api/tickets/${ticketId}/resolve-conflict`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  });
  return res.json() as Promise<{ run: { id: string } }>;
}

async function postRebaseBranch(
  ticketId: string,
  baseBranch?: string,
): Promise<RebaseBranchResponse> {
  const res = await apiFetch(`/api/tickets/${ticketId}/rebase-branch`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(
      baseBranch && baseBranch.trim() ? { baseBranch: baseBranch.trim() } : {},
    ),
  });
  return res.json() as Promise<RebaseBranchResponse>;
}

async function postRemoveWorktree(ticketId: string): Promise<TicketGitInfo> {
  const res = await apiFetch(`/api/tickets/${ticketId}/remove-worktree`, {
    method: 'POST',
  });
  return res.json() as Promise<TicketGitInfo>;
}

async function postPushBranch(ticketId: string): Promise<{ push: { ticketBranch: string; remote: string; message: string } }> {
  const res = await apiFetch(`/api/tickets/${ticketId}/push-branch`, {
    method: 'POST',
  });
  return res.json();
}

async function postCreatePr(
  ticketId: string,
  body?: { title?: string; body?: string },
): Promise<{ pullRequest: { prUrl: string; number: number; title: string } }> {
  const res = await apiFetch(`/api/tickets/${ticketId}/create-pr`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body ?? {}),
  });
  return res.json();
}

async function fetchTicketChildren(ticketId: string): Promise<Ticket[]> {
  const res = await apiFetch(`/api/tickets/${ticketId}/children`);
  return res.json() as Promise<Ticket[]>;
}

async function postApproveSplits(ticketId: string): Promise<Ticket[]> {
  const res = await apiFetch(`/api/tickets/${ticketId}/approve-splits`, {
    method: 'POST',
  });
  return res.json() as Promise<Ticket[]>;
}

async function postDismissSplits(ticketId: string): Promise<Ticket> {
  const res = await apiFetch(`/api/tickets/${ticketId}/dismiss-splits`, {
    method: 'POST',
  });
  return res.json() as Promise<Ticket>;
}

async function postArchiveTicket(ticketId: string): Promise<Ticket> {
  const res = await apiFetch(`/api/tickets/${ticketId}/archive`, {
    method: 'POST',
  });
  return res.json() as Promise<Ticket>;
}

async function postUnarchiveTicket(ticketId: string): Promise<Ticket> {
  const res = await apiFetch(`/api/tickets/${ticketId}/unarchive`, {
    method: 'POST',
  });
  return res.json() as Promise<Ticket>;
}

/**
 * The ticket from any cached board list (`['tickets', boardId, includeArchived]`).
 * List tickets lack detail-only fields such as `description`.
 */
export function findListTicket(
  queryClient: QueryClient,
  ticketId: string,
): Ticket | undefined {
  for (const [, tickets] of queryClient.getQueriesData<Ticket[]>({
    queryKey: ['tickets'],
  })) {
    const found = Array.isArray(tickets)
      ? tickets.find((ticket) => ticket.id === ticketId)
      : undefined;
    if (found) return found;
  }
  return undefined;
}

interface UseTicketOptions {
  /**
   * Show the board list's copy of the ticket while the detail loads. Check
   * `isPlaceholderData` before mounting anything that edits the ticket.
   */
  placeholderFromList?: boolean;
  /** Speculative ID lookups (deeplink chips) pass `false` so 404s stay quiet. */
  retry?: boolean | number;
}

export function useTicket(
  ticketId: string | undefined,
  { placeholderFromList = false, retry }: UseTicketOptions = {},
) {
  const queryClient = useQueryClient();
  return useQuery({
    queryKey: ticketQueryKey(ticketId ?? ''),
    queryFn: () => fetchTicket(ticketId!),
    enabled: Boolean(ticketId),
    ...(retry !== undefined ? { retry } : {}),
    placeholderData:
      placeholderFromList && ticketId
        ? () => findListTicket(queryClient, ticketId)
        : undefined,
  });
}

export function useComments(ticketId: string | undefined) {
  return useQuery({
    queryKey: commentsQueryKey(ticketId ?? ''),
    queryFn: () => fetchComments(ticketId!),
    enabled: Boolean(ticketId),
  });
}

function cacheAssignedTicket(queryClient: QueryClient, ticket: Ticket) {
  queryClient.setQueryData(ticketQueryKey(ticket.id), ticket);
  void queryClient.invalidateQueries({
    queryKey: ['tickets', ticket.boardId],
  });
  // Auto-start may have queued a run; the drawer's Stop reads this list.
  void queryClient.invalidateQueries({
    queryKey: agentRunsQueryKey(ticket.id),
  });
}

export function useAssignAgent(ticketId: string) {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (agentId: string | null) =>
      assignTicketAgent(ticketId, agentId),
    onSuccess: (ticket) => {
      cacheAssignedTicket(queryClient, ticket);
    },
  });
}

/** One board-level assign, so a card can assign without a per-ticket hook. */
export function useAssignSuggested(boardId: string) {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: ({ ticketId, agentId }: { ticketId: string; agentId: string }) =>
      assignTicketAgent(ticketId, agentId),
    onSuccess: (ticket) => {
      queryClient.setQueryData(ticketQueryKey(ticket.id), ticket);
      void queryClient.invalidateQueries({ queryKey: ['tickets', boardId] });
      void queryClient.invalidateQueries({
        queryKey: agentRunsQueryKey(ticket.id),
      });
    },
  });
}

export function useTicketChildren(ticketId: string | undefined) {
  return useQuery({
    queryKey: childrenQueryKey(ticketId ?? ''),
    queryFn: () => fetchTicketChildren(ticketId!),
    enabled: Boolean(ticketId),
  });
}

export function useApproveSplits(ticketId: string) {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: () => postApproveSplits(ticketId),
    onSuccess: (children) => {
      queryClient.setQueryData(childrenQueryKey(ticketId), children);
      void queryClient.invalidateQueries({ queryKey: ticketQueryKey(ticketId) });
      const boardId = children[0]?.boardId;
      if (boardId) {
        void queryClient.invalidateQueries({
          queryKey: ticketsQueryKey(boardId),
        });
      }
    },
  });
}

export function useDismissSplits(ticketId: string) {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: () => postDismissSplits(ticketId),
    onSuccess: (ticket) => {
      queryClient.setQueryData(ticketQueryKey(ticketId), ticket);
    },
  });
}

export function useArchiveTicket(ticketId: string) {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: () => postArchiveTicket(ticketId),
    onSuccess: (ticket) => {
      queryClient.setQueryData(ticketQueryKey(ticketId), ticket);
      void queryClient.invalidateQueries({
        queryKey: ticketsQueryKey(ticket.boardId),
      });
    },
  });
}

export function useUnarchiveTicket(ticketId: string) {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: () => postUnarchiveTicket(ticketId),
    onSuccess: (ticket) => {
      queryClient.setQueryData(ticketQueryKey(ticketId), ticket);
      void queryClient.invalidateQueries({
        queryKey: ticketsQueryKey(ticket.boardId),
      });
    },
  });
}

export function useFinalApprove(ticketId: string) {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: () => postFinalApprove(ticketId),
    onSuccess: (ticket) => {
      queryClient.setQueryData(ticketQueryKey(ticketId), ticket);
      void queryClient.invalidateQueries({
        queryKey: ['tickets', ticket.boardId],
      });
      void queryClient.invalidateQueries({
        queryKey: commentsQueryKey(ticketId),
      });
      void queryClient.invalidateQueries({
        queryKey: gitInfoQueryKey(ticketId),
      });
    },
  });
}

export function useTicketGitInfo(ticketId: string, enabled: boolean) {
  return useQuery({
    queryKey: gitInfoQueryKey(ticketId),
    queryFn: () => fetchTicketGitInfo(ticketId),
    enabled,
  });
}

export function useMergeTicketBranch(ticketId: string) {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (baseBranch: string) => postMergeBranch(ticketId, baseBranch),
    onSettled: () => {
      void queryClient.invalidateQueries({ queryKey: ticketQueryKey(ticketId) });
      void queryClient.invalidateQueries({ queryKey: gitInfoQueryKey(ticketId) });
      void queryClient.invalidateQueries({ queryKey: commentsQueryKey(ticketId) });
      void queryClient.invalidateQueries({ queryKey: agentRunsQueryKey(ticketId) });
      void queryClient.invalidateQueries({ queryKey: ['tickets'] });
    },
  });
}

export function useResolveConflict(ticketId: string) {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (body: ResolveConflictBody) => postResolveConflict(ticketId, body),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ticketQueryKey(ticketId) });
      void queryClient.invalidateQueries({ queryKey: agentRunsQueryKey(ticketId) });
      void queryClient.invalidateQueries({ queryKey: commentsQueryKey(ticketId) });
      void queryClient.invalidateQueries({ queryKey: ['tickets'] });
    },
  });
}

export function useRebaseTicketBranch(ticketId: string) {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (baseBranch?: string) => postRebaseBranch(ticketId, baseBranch),
    onSettled: () => {
      void queryClient.invalidateQueries({ queryKey: ticketQueryKey(ticketId) });
      void queryClient.invalidateQueries({ queryKey: gitInfoQueryKey(ticketId) });
      void queryClient.invalidateQueries({ queryKey: commentsQueryKey(ticketId) });
    },
  });
}

export function useRemoveWorktree(ticketId: string) {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: () => postRemoveWorktree(ticketId),
    onSuccess: (info) => {
      queryClient.setQueryData(gitInfoQueryKey(ticketId), info);
      void queryClient.invalidateQueries({ queryKey: ticketQueryKey(ticketId) });
      void queryClient.invalidateQueries({ queryKey: commentsQueryKey(ticketId) });
      void queryClient.invalidateQueries({ queryKey: ['tickets'] });
    },
  });
}

export function usePushTicketBranch(ticketId: string) {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: () => postPushBranch(ticketId),
    onSettled: () => {
      void queryClient.invalidateQueries({ queryKey: ticketQueryKey(ticketId) });
      void queryClient.invalidateQueries({ queryKey: gitInfoQueryKey(ticketId) });
      void queryClient.invalidateQueries({ queryKey: commentsQueryKey(ticketId) });
    },
  });
}

export function useCreateTicketPr(ticketId: string) {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (body?: { title?: string; body?: string }) =>
      postCreatePr(ticketId, body),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: gitInfoQueryKey(ticketId) });
      void queryClient.invalidateQueries({ queryKey: commentsQueryKey(ticketId) });
      void queryClient.invalidateQueries({ queryKey: ticketQueryKey(ticketId) });
    },
  });
}

export function useUpdateTicket(ticketId: string) {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (body: UpdateTicketInput) => patchTicket(ticketId, body),
    onSuccess: (ticket) => {
      queryClient.setQueryData(ticketQueryKey(ticketId), ticket);
    },
  });
}

export function useUpdateTicketStatus(ticketId: string) {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (body: UpdateStatusInput) => patchTicketStatus(ticketId, body),
    onSuccess: (ticket) => {
      queryClient.setQueryData(ticketQueryKey(ticketId), ticket);
      void queryClient.invalidateQueries({
        queryKey: ticketsQueryKey(ticket.boardId),
      });
      // Entering Ready can start the Tech Lead.
      void queryClient.invalidateQueries({
        queryKey: agentRunsQueryKey(ticketId),
      });
    },
  });
}

export function useCreateComment(ticketId: string) {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (body: CreateCommentInput) => postComment(ticketId, body),
    onMutate: async () => {
      await queryClient.cancelQueries({ queryKey: commentsQueryKey(ticketId) });
    },
    onSuccess: (data) => {
      const { startedRuns, ...comment } = data;
      queryClient.setQueryData<Comment[]>(commentsQueryKey(ticketId), (old) => {
        const withoutDuplicate = (old ?? []).filter((item) => item.id !== comment.id);
        return [comment, ...withoutDuplicate];
      });
      void queryClient.invalidateQueries({ queryKey: commentsQueryKey(ticketId) });

      if (startedRuns?.length) {
        const now = new Date().toISOString();
        for (const started of startedRuns) {
          const placeholder: AgentRun = {
            id: started.runId,
            ticketId,
            agentId: started.agentId,
            jobType: started.jobType,
            status: 'queued',
            sandboxProfileId: 'permissive-default',
            worktreePath: null,
            branchName: null,
            startedAt: null,
            endedAt: null,
            createdAt: now,
            errorMessage: null,
            sessionId: null,
          };
          upsertAgentRunInCache(queryClient, ticketId, placeholder);
        }
        void queryClient.invalidateQueries({
          queryKey: agentRunsQueryKey(ticketId),
        });
      }
    },
  });
}

export function useUploadAttachment() {
  return useMutation({
    mutationFn: uploadAttachment,
  });
}

export function statusLabel(status: TicketStatus): string {
  const labels: Record<TicketStatus, string> = {
    backlog: 'Backlog',
    ready: 'Ready',
    plan_review: PLAN_COPY.column,
    in_progress: 'In Progress',
    in_review: 'In Review',
    in_qa: 'In QA',
    wait_for_final_review: 'Wait for Human Review',
    done: 'Done',
  };
  return labels[status];
}
