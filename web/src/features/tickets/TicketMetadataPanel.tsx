import { useEffect, useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { BOARD_COLUMNS, type TicketStatus } from '../board/columns';
import type { HumanReview, Ticket } from '../board/useTickets';
import { useToast } from '../../components/ToastProvider';
import { apiErrorToastMessage, parseApiErrorMessage } from '../../lib/api';
import { Button } from '../../components/ui/button';
import { useConfirm } from '../../components/ui/confirm-dialog';
import { Combobox } from '../../components/ui/combobox';
import { Input } from '../../components/ui/input';
import { Label } from '../../components/ui/label';
import { Switch } from '../../components/ui/switch';
import {
  SUBSTATUSES,
  SUBSTATUS_LABELS,
  substatusMetadataSchema,
  substatusOptionalReason,
  substatusRequiresMetadata,
  type Substatus,
} from '../../lib/schemas/substatus';
import { ticketPrioritySchema } from '../../lib/schemas/ticket';
import { codeReviewHref } from '../code/codeReviewHref';
import { openCodeReview } from '../code/openCodeReview';
import { useRegisterShortcut } from '../keyboard/useKeyboard';
import { PLAN_COPY } from '../plan/copy';
import { useRepos } from '../repos/useRepos';
import { openAssigneeCombobox, subscribeAssigneeOpen } from './assigneeShortcut';
import {
  forceStartDialogCopy,
  isDependencyWaitMessage,
} from './dependencyWait';
import { useAgentRuns } from './useAgentRuns';
import { TicketStatusBadge } from './TicketStatusBadge';
import { TicketGitActions } from './TicketGitActions';
import { TicketTokens } from './TicketTokens';
import {
  useAgents,
  useApproveSplits,
  useAssignAgent,
  useDismissSplits,
  useTicketGitInfo,
  useUpdateTicket,
  useUpdateTicketStatus,
} from './useTicket';

interface TicketMetadataPanelProps {
  ticket: Ticket;
  /** Opens the drawer's Runs tab, where token usage is broken down per run. */
  onViewRuns?: () => void;
}

function ReviewedCommit({ review }: { review: HumanReview }) {
  return (
    <div className="space-y-1">
      <p className="font-body text-xs text-text-muted">
        Reviewed at <code className="font-mono">{review.shortSha}</code>
      </p>
      {review.stale && (
        <p className="font-body text-sm text-text-secondary">
          New commits since your review. Review again before you accept.
        </p>
      )}
    </div>
  );
}

function metadataFromTicket(ticket: Ticket): Record<string, unknown> {
  return ticket.substatusMetadata ?? {};
}

export function TicketMetadataPanel({ ticket, onViewRuns }: TicketMetadataPanelProps) {
  const toast = useToast();
  const confirm = useConfirm();
  const navigate = useNavigate();
  const updateTicket = useUpdateTicket(ticket.id);
  const updateStatus = useUpdateTicketStatus(ticket.id);
  const assignAgent = useAssignAgent(ticket.id);
  const approveSplits = useApproveSplits(ticket.id);
  const dismissSplits = useDismissSplits(ticket.id);
  const { data: agents } = useAgents();
  const { data: repos } = useRepos();
  const { data: runs } = useAgentRuns(ticket.id);
  const latestRunWorktreePath = runs?.[0]?.worktreePath ?? null;
  const selectedRepo = repos?.find((repo) => repo.id === ticket.repoId);
  const repoNotReady = Boolean(
    ticket.repoId && selectedRepo && selectedRepo.verificationStatus !== 'ready',
  );
  const { data: gitInfo } = useTicketGitInfo(ticket.id, Boolean(ticket.repoId));
  const worktreePath =
    latestRunWorktreePath ??
    (gitInfo?.worktreeExists ? gitInfo.worktreePath : null);

  const [assigneeId, setAssigneeId] = useState(ticket.assigneeAgentId ?? '');
  const [assignError, setAssignError] = useState<string | null>(null);
  const [status, setStatus] = useState(ticket.status);
  const [substatus, setSubstatus] = useState<Substatus | ''>(
    (ticket.substatus as Substatus | undefined) ?? '',
  );
  const [metadata, setMetadata] = useState<Record<string, unknown>>(
    metadataFromTicket(ticket),
  );
  const [priority, setPriority] = useState(ticket.priority ?? '');
  const [repoId, setRepoId] = useState(ticket.repoId ?? '');
  const [error, setError] = useState<string | null>(null);
  const [splitError, setSplitError] = useState<string | null>(null);
  const [isSaving, setIsSaving] = useState(false);

  useEffect(() => {
    setAssigneeId(ticket.assigneeAgentId ?? '');
    setStatus(ticket.status);
    setSubstatus((ticket.substatus as Substatus | undefined) ?? '');
    setMetadata(metadataFromTicket(ticket));
    setPriority(ticket.priority ?? '');
    setRepoId(ticket.repoId ?? '');
  }, [ticket]);

  async function handleApproveSplits() {
    const splits = ticket.pendingSplitRecommendation?.splits ?? [];
    if (splits.length === 0) return;

    const label = splits.length === 1 ? '1 child ticket' : `${splits.length} child tickets`;
    if (
      !(await confirm({
        title: `Create ${label} from this split recommendation? The parent ticket will remain unchanged.`,
      }))
    ) {
      return;
    }

    setSplitError(null);
    try {
      await approveSplits.mutateAsync();
      toast.success('Child tickets created');
    } catch {
      setSplitError('Unable to approve splits.');
      toast.error('Unable to approve splits');
    }
  }

  async function handleDismissSplits() {
    setSplitError(null);
    try {
      await dismissSplits.mutateAsync();
      toast.success('Split recommendation dismissed');
    } catch {
      setSplitError('Unable to dismiss split recommendation.');
      toast.error('Unable to dismiss split recommendation');
    }
  }

  function updateMetadataField(key: string, value: string) {
    setMetadata((prev) => ({ ...prev, [key]: value }));
  }

  async function handleSave() {
    setError(null);
    setAssignError(null);

    const parsedPriority = priority
      ? ticketPrioritySchema.safeParse(priority)
      : { success: true as const, data: null };

    if (!parsedPriority.success) {
      setError('Invalid priority.');
      return;
    }

    if (substatus) {
      const validation = substatusMetadataSchema.safeParse({ substatus, metadata });
      if (!validation.success) {
        setError(validation.error.issues[0]?.message ?? 'Invalid substatus metadata.');
        return;
      }
    }

    const nextAssigneeId = assigneeId || null;
    const assigneeChanged =
      nextAssigneeId !== (ticket.assigneeAgentId ?? null);

    setIsSaving(true);
    try {
      if (assigneeChanged) {
        await assignAgent.mutateAsync(nextAssigneeId);
      }

      const saveStatus = async (force = false) => {
        await updateStatus.mutateAsync({
          status,
          substatus: substatus || null,
          substatusMetadata: substatus ? metadata : undefined,
          ...(force ? { force: true } : {}),
        });
      };

      try {
        await saveStatus(false);
      } catch (err) {
        const message = parseApiErrorMessage(err, '');
        if (isDependencyWaitMessage(message)) {
          const copy = forceStartDialogCopy(ticket.waitingOn ?? []);
          const ok = await confirm({
            title: copy.title,
            description: copy.description,
            confirmLabel: 'Force start',
            cancelLabel: 'Keep waiting',
            danger: true,
          });
          if (!ok) {
            setAssigneeId(ticket.assigneeAgentId ?? '');
            setStatus(ticket.status);
            return;
          }
          await saveStatus(true);
        } else {
          throw err;
        }
      }

      const nextRepoId = repoId || null;
      const repoChanged = nextRepoId !== (ticket.repoId ?? null);
      const priorityChanged = parsedPriority.data !== ticket.priority;

      if (repoChanged || priorityChanged) {
        await updateTicket.mutateAsync({
          ...(repoChanged ? { repoId: nextRepoId } : {}),
          ...(priorityChanged ? { priority: parsedPriority.data } : {}),
        });
      }

      toast.success('Metadata saved');
    } catch (err) {
      setAssigneeId(ticket.assigneeAgentId ?? '');
      setStatus(ticket.status);
      const message = parseApiErrorMessage(err, '');
      setError(message || 'Unable to save metadata.');
      setAssignError(assigneeChanged ? 'Unable to update assignee.' : null);
      toast.error(message ? apiErrorToastMessage(message) : 'Unable to save metadata');
    } finally {
      setIsSaving(false);
    }
  }

  const isBusy =
    isSaving ||
    updateStatus.isPending ||
    updateTicket.isPending ||
    assignAgent.isPending ||
    approveSplits.isPending ||
    dismissSplits.isPending;
  const isArchived = Boolean(ticket.archivedAt);
  const formDisabled = isBusy || isArchived;
  const activeSubstatus = substatus || null;
  const codeReviewReady = Boolean(ticket.repoId) && !repoNotReady;

  function handleOpenCodeReview() {
    if (!ticket.repoId || repoNotReady) return;
    openCodeReview(codeReviewHref(ticket.id, ticket.repoId, worktreePath), navigate);
  }

  useEffect(() => subscribeAssigneeOpen(ticket.id, openAssigneeCombobox), [ticket.id]);
  useRegisterShortcut('ticket.assign', openAssigneeCombobox, !formDisabled);
  useRegisterShortcut('review.openCode', handleOpenCodeReview, codeReviewReady);
  const assignedAgent = agents?.find((agent) => agent.id === assigneeId);

  async function assignSuggestedPm() {
    const suggested = ticket.suggestedAssignee;
    if (!suggested) return;
    setAssignError(null);
    try {
      const updated = await assignAgent.mutateAsync(suggested.id);
      setAssigneeId(updated.assigneeAgentId ?? suggested.id);
      toast.success(PLAN_COPY.assignedToPm);
    } catch (err) {
      const message = parseApiErrorMessage(err, PLAN_COPY.assignPmFailed);
      setAssignError(message);
      toast.error(apiErrorToastMessage(message));
    }
  }

  return (
    <div className="space-y-5">
      {isArchived && (
        <p className="rounded-md border border-border bg-paper-200 px-3 py-2 font-body text-xs text-text-secondary">
          Unarchive this ticket to edit metadata, status, or assignment.
        </p>
      )}
      <div className="space-y-2">
        <Label htmlFor="ticket-assignee">Assignee</Label>
        <Combobox
          id="ticket-assignee"
          value={assigneeId}
          onValueChange={(value) => {
            setAssigneeId(value);
            setAssignError(null);
          }}
          disabled={formDisabled}
          placeholder="Unassigned"
          searchPlaceholder="Search agents…"
          clearable
          options={(agents ?? [])
            .filter((agent) => agent.enabled)
            .map((agent) => ({
              value: agent.id,
              label: `${agent.name} (${agent.role})`,
            }))}
        />
        {assignedAgent && (
          <p className="font-body text-xs text-text-muted">
            Assigned to {assignedAgent.name}
          </p>
        )}
        {ticket.suggestedAssignee && !assigneeId && (
          <div className="flex items-center gap-2 font-body text-sm text-text-secondary">
            <span>
              {PLAN_COPY.suggestedPm}{' '}
              <span className="inline-flex items-center rounded-full border border-border bg-surface px-2.5 py-0.5 font-medium text-text-primary">
                {PLAN_COPY.suggestedPmRole}
              </span>
            </span>
            <button
              type="button"
              aria-label={PLAN_COPY.assignPm}
              disabled={formDisabled}
              onClick={() => void assignSuggestedPm()}
              className="rounded-md bg-accent px-2 py-1 font-body text-xs font-medium text-accent-foreground hover:bg-accent-hover disabled:opacity-50"
            >
              {PLAN_COPY.assignSuggested}
            </button>
          </div>
        )}
        {ticket.pendingAssignRecommendation && (
          <p className="font-body text-sm text-text-muted">
            Recommends:{' '}
            <span className="inline-flex items-center rounded-full border border-border bg-surface px-2.5 py-0.5 font-medium text-text-primary">
              {ticket.pendingAssignRecommendation.recommendedAgentKey}
            </span>
          </p>
        )}
      </div>

      {ticket.pendingSplitRecommendation && (
        <div className="space-y-3 rounded-md border border-border bg-surface px-3 py-3">
          <p className="font-body text-xs font-medium text-text-muted">
            Pending split recommendation
          </p>
          <ul className="space-y-1">
            {ticket.pendingSplitRecommendation.splits.map((split, index) => (
              <li
                key={`${split.title}-${index}`}
                className="font-body text-sm text-text-primary"
              >
                {split.title}
              </li>
            ))}
          </ul>
          {ticket.pendingSplitRecommendation.fromPlan ? (
            <p className="font-body text-xs text-text-muted">{PLAN_COPY.splitWithPlan}</p>
          ) : (
            <div className="flex flex-wrap gap-2">
              <Button
                type="button"
                onClick={() => void handleApproveSplits()}
                loading={approveSplits.isPending}
                disabled={formDisabled}
                className="flex-1"
              >
                {approveSplits.isPending ? 'Approving…' : 'Approve splits'}
              </Button>
              <Button
                type="button"
                variant="secondary"
                onClick={() => void handleDismissSplits()}
                loading={dismissSplits.isPending}
                disabled={formDisabled}
                className="flex-1"
              >
                {dismissSplits.isPending ? 'Dismissing…' : 'Dismiss'}
              </Button>
            </div>
          )}
        </div>
      )}

      {assignError && (
        <p className="rounded-md border border-danger-muted bg-danger-muted/40 px-3 py-2 font-body text-sm text-danger">
          {assignError}
        </p>
      )}

      {splitError && (
        <p className="rounded-md border border-danger-muted bg-danger-muted/40 px-3 py-2 font-body text-sm text-danger">
          {splitError}
        </p>
      )}

      {error && (
        <p className="rounded-md border border-danger-muted bg-danger-muted/40 px-3 py-2 font-body text-sm text-danger">
          {error}
        </p>
      )}

      {(ticket.branchName || latestRunWorktreePath) && (
        <dl className="space-y-2 rounded-md border border-border bg-surface px-3 py-3">
          {ticket.branchName && (
            <div className="space-y-1">
              <dt className="font-body text-xs font-medium text-text-muted">Branch</dt>
              <dd
                className="truncate font-mono text-xs text-text-primary"
                title={ticket.branchName}
              >
                {ticket.branchName}
              </dd>
            </div>
          )}
          {latestRunWorktreePath && (
            <div className="space-y-1">
              <dt className="font-body text-xs font-medium text-text-muted">Worktree</dt>
              <dd
                className="truncate font-mono text-xs text-text-primary"
                title={latestRunWorktreePath}
              >
                {latestRunWorktreePath}
              </dd>
            </div>
          )}
        </dl>
      )}

      <TicketTokens ticketId={ticket.id} onViewRuns={onViewRuns} />

      <TicketGitActions ticket={ticket} />

      <div className="space-y-2">
        {ticket.humanReview && (
          <ReviewedCommit review={ticket.humanReview} />
        )}
        <Label htmlFor="ticket-repo">Repository</Label>
        <Combobox
          id="ticket-repo"
          value={repoId}
          onValueChange={setRepoId}
          disabled={formDisabled}
          placeholder="None"
          searchPlaceholder="Search repositories…"
          clearable
          options={(repos ?? []).map((repo) => ({
            value: repo.id,
            label:
              repo.verificationStatus !== 'ready'
                ? `${repo.name} (${repo.verificationStatus.replaceAll('_', ' ')})`
                : repo.name,
          }))}
        />
        <Button
          type="button"
          variant="secondary"
          disabled={!codeReviewReady}
          onClick={handleOpenCodeReview}
          className="w-full"
        >
          Review code
        </Button>
      </div>

      <div className="space-y-2">
        <Label htmlFor="ticket-status">Status</Label>
        <Combobox
          id="ticket-status"
          value={status}
          onValueChange={(value) => setStatus(value as TicketStatus)}
          disabled={formDisabled}
          triggerClassName="h-auto min-h-10 py-2"
          searchPlaceholder="Search statuses…"
          options={BOARD_COLUMNS.map((column) => ({
            value: column.status,
            label: column.label,
          }))}
          renderLabel={(option) => (
            <TicketStatusBadge status={option.value as TicketStatus} />
          )}
        />
      </div>

      <div className="flex items-start justify-between gap-3">
        <div>
          <Label htmlFor="ticket-skip-planning">{PLAN_COPY.skipPlanning}</Label>
          <p className="mt-0.5 font-body text-xs text-text-muted">
            {PLAN_COPY.skipPlanningHelp}
          </p>
        </div>
        <Switch
          id="ticket-skip-planning"
          checked={Boolean(ticket.skipPlanning)}
          disabled={formDisabled}
          onCheckedChange={(checked) => {
            void updateTicket
              .mutateAsync({ skipPlanning: checked })
              .catch((err: unknown) => {
                toast.error(
                  parseApiErrorMessage(err, PLAN_COPY.skipFailed),
                );
              });
          }}
          className="mt-0.5"
        />
      </div>

      <div className="flex items-start justify-between gap-3">
        <div>
          <Label htmlFor="ticket-skip-human-review">{PLAN_COPY.skipHumanReview}</Label>
          <p className="mt-0.5 font-body text-xs text-text-muted">
            {PLAN_COPY.skipHumanReviewHelp}
          </p>
        </div>
        <Switch
          id="ticket-skip-human-review"
          checked={Boolean(ticket.skipHumanReview)}
          disabled={formDisabled}
          onCheckedChange={(checked) => {
            void updateTicket
              .mutateAsync({ skipHumanReview: checked })
              .catch((err: unknown) => {
                toast.error(
                  parseApiErrorMessage(err, PLAN_COPY.skipHumanReviewFailed),
                );
              });
          }}
          className="mt-0.5"
        />
      </div>

      <div className="flex items-start justify-between gap-3">
        <div>
          <Label
            htmlFor="ticket-auto-merge"
            className={ticket.repoId ? undefined : 'text-text-muted'}
          >
            {PLAN_COPY.autoMerge}
          </Label>
          <p className="mt-0.5 font-body text-xs text-text-muted">
            {ticket.repoId ? PLAN_COPY.autoMergeHelp : PLAN_COPY.autoMergeNeedsRepo}
          </p>
        </div>
        <Switch
          id="ticket-auto-merge"
          checked={Boolean(ticket.autoMerge)}
          disabled={formDisabled || !ticket.repoId}
          onCheckedChange={(checked) => {
            void updateTicket
              .mutateAsync({ autoMerge: checked })
              .catch((err: unknown) => {
                toast.error(
                  parseApiErrorMessage(err, PLAN_COPY.autoMergeFailed),
                );
              });
          }}
          className="mt-0.5"
        />
      </div>

      <div className="space-y-2">
        <Label htmlFor="ticket-priority">Priority</Label>
        <Combobox
          id="ticket-priority"
          value={priority}
          onValueChange={setPriority}
          disabled={formDisabled}
          placeholder="None"
          clearable
          options={ticketPrioritySchema.options.map((p) => ({
            value: p,
            label: p.charAt(0).toUpperCase() + p.slice(1),
          }))}
        />
      </div>

      <div className="space-y-2">
        <Label htmlFor="ticket-substatus">Substatus</Label>
        <Combobox
          id="ticket-substatus"
          value={substatus}
          onValueChange={(value) => {
            const next = value as Substatus | '';
            setSubstatus(next);
            if (!next) setMetadata({});
          }}
          disabled={formDisabled}
          placeholder="None"
          searchPlaceholder="Search substatuses…"
          clearable
          options={SUBSTATUSES.map((value) => ({
            value,
            label: SUBSTATUS_LABELS[value],
          }))}
        />
      </div>

      {activeSubstatus === 'waiting_for_agent' && (
        <div className="space-y-2">
          <Label htmlFor="substatus-agent">Agent</Label>
          <Combobox
            id="substatus-agent"
            value={String(metadata.agentId ?? '')}
            onValueChange={(value) => updateMetadataField('agentId', value)}
            disabled={formDisabled}
            placeholder="Select agent…"
            searchPlaceholder="Search agents…"
            clearable
            options={(agents ?? [])
              .filter((agent) => agent.enabled)
              .map((agent) => ({
                value: agent.id,
                label: `${agent.name} (${agent.role})`,
              }))}
          />
        </div>
      )}

      {activeSubstatus === 'blocked_by_missing_capability' && (
        <div className="space-y-2">
          <Label htmlFor="substatus-capability">Capability</Label>
          <Input
            id="substatus-capability"
            value={String(metadata.capability ?? '')}
            onChange={(e) => updateMetadataField('capability', e.target.value)}
          />
        </div>
      )}

      {activeSubstatus === 'blocked_by_missing_secret' && (
        <div className="space-y-2">
          <Label htmlFor="substatus-secret">Secret key</Label>
          <Input
            id="substatus-secret"
            value={String(metadata.secretKey ?? '')}
            onChange={(e) => updateMetadataField('secretKey', e.target.value)}
          />
        </div>
      )}

      {activeSubstatus && substatusOptionalReason(activeSubstatus) && (
        <div className="space-y-2">
          <Label htmlFor="substatus-reason">Reason (optional)</Label>
          <Input
            id="substatus-reason"
            value={String(metadata.reason ?? '')}
            onChange={(e) => updateMetadataField('reason', e.target.value)}
          />
        </div>
      )}

      {activeSubstatus && substatusRequiresMetadata(activeSubstatus) && (
        <p className="font-body text-xs text-text-muted">
          {SUBSTATUS_LABELS[activeSubstatus]} requires additional metadata before
          saving.
        </p>
      )}

      <Button
        type="button"
        onClick={() => void handleSave()}
        loading={isBusy}
        disabled={formDisabled}
        className="w-full"
      >
        {isBusy ? 'Saving…' : 'Save metadata'}
      </Button>
    </div>
  );
}
