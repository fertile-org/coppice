import { useEffect, useRef, useState, type AnimationEvent } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import type { TicketParentSummary } from '../board/ticketHierarchy';
import { useAgents, useConnectors } from '../agents/useAgents';
import { SignInHelpDialog } from '../connectors/SignInHelpDialog';
import {
  connectorLooksSignedIn,
  signedOutConnectorName,
} from '../connectors/signInHelp';
import { LiveRunView } from '../runs/LiveRunView';
import { FilePreviewProvider } from '../files/FilePreviewProvider';
import { signInBlocksRun, TicketBrowserSignIns, useTicketBrowserSignIns } from '../browser/BrowserSignInCard';
import { TicketDetailPanel } from './TicketDetailPanel';
import { TicketMetadataPanel } from './TicketMetadataPanel';
import { TicketRunsTab } from './TicketRunsTab';
import { useRepos } from '../repos/useRepos';
import {
  agentRunsQueryKey,
  isActiveRunStatus,
  shouldPollRunForReconciliation,
  useAgentRuns,
  useRunAgent,
  useStopRun,
} from './useAgentRuns';
import { TicketStatusBadge } from './TicketStatusBadge';
import { Button } from '../../components/ui/button';
import { useConfirm } from '../../components/ui/confirm-dialog';
import { Sheet, SheetContent, SheetTitle } from '../../components/ui/sheet';
import { acceptShortcutEnabled } from '../board/ticketShortcutRules';
import {
  DRAWER_SECTION_LABELS,
  stepDrawerSection,
  type DrawerSection,
} from '../keyboard/drawerSections';
import {
  useKeyboardLayer,
  useRegisterShortcut,
} from '../keyboard/useKeyboard';
import { parseApiErrorMessage } from '../../lib/api';
import { AcceptTicketDialog } from './AcceptTicketDialog';
import {
  forceStartDialogCopy,
  isDependencyWaitMessage,
} from './dependencyWait';
import {
  useArchiveTicket,
  ticketQueryKey,
  useTicket,
  useUnarchiveTicket,
} from './useTicket';

type DrawerTab = DrawerSection;

const skeletonBar = (className: string) => (
  <div className={`motion-safe:animate-pulse bg-border ${className}`} />
);

function TicketDetailSkeleton() {
  return (
    <div
      data-testid="ticket-detail-skeleton"
      aria-busy="true"
      className="grid h-full min-h-64 gap-0 md:grid-cols-[minmax(0,1fr)_minmax(0,calc(16rem+50px))]"
    >
      <span className="sr-only">Loading ticket…</span>
      <div className="min-h-0 space-y-2.5 overflow-y-auto px-6 py-5">
        {skeletonBar('h-3 w-full rounded-md')}
        {skeletonBar('h-3 w-[96%] rounded-md')}
        {skeletonBar('h-3 w-[88%] rounded-md')}
        {skeletonBar('h-3 w-[60%] rounded-md')}
        <div className="mt-6 flex gap-2.5">
          {skeletonBar('h-7 w-7 shrink-0 rounded-full')}
          <div className="min-w-0 flex-1 space-y-2.5">
            {skeletonBar('h-2.5 w-[30%] rounded-md')}
            {skeletonBar('h-3 w-[92%] rounded-md')}
            {skeletonBar('h-3 w-[70%] rounded-md')}
          </div>
        </div>
        <div className="mt-6 flex gap-2.5">
          {skeletonBar('h-7 w-7 shrink-0 rounded-full')}
          <div className="min-w-0 flex-1 space-y-2.5">
            {skeletonBar('h-2.5 w-[24%] rounded-md')}
            {skeletonBar('h-3 w-[84%] rounded-md')}
          </div>
        </div>
      </div>
      <div className="min-h-0 space-y-4 overflow-y-auto border-border px-4 py-5 md:border-l">
        {skeletonBar('mb-2 h-3 w-[90px] rounded-md')}
        {[
          ['w-[72px]', 'w-[110px]'],
          ['w-[72px]', 'w-20'],
          ['w-[72px]', 'w-[130px]'],
          ['w-[72px]', 'w-[60px]'],
        ].map(([label, value]) => (
          <div key={value} className="flex items-center justify-between gap-3">
            {skeletonBar(`h-2.5 ${label} rounded-md`)}
            {skeletonBar(`h-3 ${value} rounded-md`)}
          </div>
        ))}
      </div>
    </div>
  );
}

interface TicketDrawerProps {
  /** Keep the drawer mounted and toggle this so the exit animation plays. */
  open?: boolean;
  ticketId: string;
  parentTicket?: TicketParentSummary | null;
  onClose: () => void;
  /** Focus the card that opened the drawer. */
  onRestoreFocus?: () => void;
}

const TAB_ORDER: DrawerTab[] = ['detail', 'live', 'runs'];

/** The fade is 150ms; settle anyway if `animationend` never arrives. */
const SETTLE_FALLBACK_MS = 200;

function expectsFade(): boolean {
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
    return false;
  }
  return !window.matchMedia('(prefers-reduced-motion: reduce)').matches;
}

/**
 * False while the sheet fades in, so heavy content (comments, the TipTap
 * composer) mounts after the fade instead of competing with it. Switching
 * tickets while open has no fade, so it settles right away.
 */
function useSheetSettled(open: boolean, ticketId: string) {
  const [settled, setSettled] = useState(() => !open || !expectsFade());
  const [prevOpen, setPrevOpen] = useState(open);
  const [prevTicketId, setPrevTicketId] = useState(ticketId);
  if (open !== prevOpen || ticketId !== prevTicketId) {
    const opening = open && !prevOpen;
    setPrevOpen(open);
    setPrevTicketId(ticketId);
    if (opening) setSettled(!expectsFade());
    else if (open) setSettled(true);
  }

  useEffect(() => {
    if (!open || settled) return;
    const timer = window.setTimeout(() => setSettled(true), SETTLE_FALLBACK_MS);
    return () => window.clearTimeout(timer);
  }, [open, settled]);

  function onAnimationEnd(event: AnimationEvent<HTMLDivElement>) {
    // Child animations (fade-in, spinners) bubble up here too.
    if (event.target !== event.currentTarget) return;
    if (event.animationName !== 'sheet-in') return;
    setSettled(true);
  }

  return { settled, onAnimationEnd };
}

export function TicketDrawer({
  open = true,
  onRestoreFocus,
  ...panelProps
}: TicketDrawerProps) {
  const { settled, onAnimationEnd } = useSheetSettled(open, panelProps.ticketId);
  return (
    <Sheet open={open} onOpenChange={(next) => !next && panelProps.onClose()}>
      <SheetContent
        aria-label="Ticket detail"
        aria-labelledby={undefined}
        aria-describedby={undefined}
        className="w-[90%] max-w-[90vw]"
        data-shortcut-layer="ticket"
        onAnimationEnd={onAnimationEnd}
        onCloseAutoFocus={(event) => {
          if (!onRestoreFocus) return;
          event.preventDefault();
          onRestoreFocus();
        }}
      >
        <TicketDrawerPanel {...panelProps} settled={settled} />
      </SheetContent>
    </Sheet>
  );
}

function TicketDrawerPanel({
  ticketId,
  parentTicket = null,
  onClose,
  settled,
}: Omit<TicketDrawerProps, 'open' | 'onRestoreFocus'> & { settled: boolean }) {
  const {
    data: ticket,
    isLoading,
    isError,
    isPlaceholderData,
    refetch,
  } = useTicket(ticketId, { placeholderFromList: true });
  // List data lacks the description and detail fields: show the header only.
  const detailLoaded = Boolean(ticket) && !isPlaceholderData;
  const { data: repos } = useRepos();
  const { data: runs } = useAgentRuns(ticketId, {
    ticketSaysActive: Boolean(ticket?.hasActiveRun),
  });
  const queryClient = useQueryClient();
  const { data: connectors } = useConnectors();
  const { data: agents } = useAgents();
  const confirm = useConfirm();
  const runAgent = useRunAgent(ticketId);
  const stopRun = useStopRun(ticketId);
  const archiveTicket = useArchiveTicket(ticketId);
  const unarchiveTicket = useUnarchiveTicket(ticketId);
  const [tab, setTab] = useState<DrawerTab>('detail');
  const [tabTicketId, setTabTicketId] = useState(ticketId);
  const [sectionFocusTick, setSectionFocusTick] = useState(0);
  const [actionError, setActionError] = useState<string | null>(null);
  const [signInOpen, setSignInOpen] = useState(false);
  const [acceptOpen, setAcceptOpen] = useState(false);
  if (ticketId !== tabTicketId) {
    setTabTicketId(ticketId);
    setTab('detail');
    setActionError(null);
  }
  const tabRefs = useRef<Record<DrawerTab, HTMLButtonElement | null>>({
    detail: null,
    live: null,
    runs: null,
  });

  const selectedRepo = repos?.find((repo) => repo.id === ticket?.repoId);
  const repoNotReady = Boolean(
    ticket?.repoId && selectedRepo && selectedRepo.verificationStatus !== 'ready',
  );
  const isArchived = Boolean(ticket?.archivedAt);
  const canRunAgent = Boolean(
    ticket?.assigneeAgentId &&
      ticket?.repoId &&
      !repoNotReady &&
      !isArchived,
  );
  const activeRun = runs?.find((run) => isActiveRunStatus(run.status));
  const hasActiveRun = Boolean(activeRun || ticket?.hasActiveRun);
  // The ticket and the cached runs disagree: either the list missed a run (a
  // dropped or early event) or the ticket kept a stale hasActiveRun after the
  // run ended. Refetch both once on the mismatch; the 3s poll covers the rest
  // and stops once the ticket reports no active run.
  const runsMissActiveRun = Boolean(ticket?.hasActiveRun && runs && !activeRun);
  const reconnectableRun = runs?.find(shouldPollRunForReconciliation);
  const latestRun = runs?.[0] ?? null;
  const liveRun = activeRun ?? reconnectableRun ?? latestRun;
  const shouldReconnectLiveRun = liveRun
    ? shouldPollRunForReconciliation(liveRun)
    : false;
  // A run's own format wins: OpenCode 1.x and 2.x runs render differently.
  const liveConsole =
    liveRun?.consoleKind ??
    connectors?.find((c) => c.id === liveRun?.connector)?.console;
  const assignee = agents?.find((agent) => agent.id === ticket?.assigneeAgentId);
  const assigneeConnector = connectors?.find(
    (connector) => connector.id === assignee?.connector,
  );
  // After Check again, connectors can be Ready before agent health catches up.
  // Trust the live connector row over a stale signed-out healthDetail.
  const signedOutFromHealth = connectorLooksSignedIn(assigneeConnector)
    ? null
    : signedOutConnectorName(assignee?.healthDetail);
  const signedOutFromError = signedOutConnectorName(actionError);
  const signedOutName = signedOutFromError ?? signedOutFromHealth;
  const signedOutCommand =
    assigneeConnector?.signInCommand ??
    (signedOutName
      ? connectors?.find((connector) => connector.displayName === signedOutName)
          ?.signInCommand
      : null);
  const genericActionError =
    actionError && !signedOutFromError ? actionError : null;
  const signIns = useTicketBrowserSignIns(ticket?.id);
  const signInWaiting = (signIns.data ?? []).some((card) => signInBlocksRun(card.status));
  const runAgentDisabledReason = signInWaiting
    ? 'Waiting for you to sign in. Use the sign-in card.'
    : isArchived
    ? 'Unarchive this ticket before running an agent.'
    : !ticket?.assigneeAgentId
      ? 'Assign an agent before running.'
      : !ticket?.repoId
        ? 'Link a repository before running.'
        : repoNotReady
          ? 'Repository path is not ready. Ask an admin to verify in Settings → Repositories.'
          : hasActiveRun
            ? 'An agent run is already queued or running.'
            : null;

  useEffect(() => {
    if (!runsMissActiveRun) return;
    void queryClient.invalidateQueries({ queryKey: agentRunsQueryKey(ticketId) });
    void queryClient.invalidateQueries({ queryKey: ticketQueryKey(ticketId) });
  }, [runsMissActiveRun, queryClient, ticketId]);

  function moveSection(direction: 1 | -1) {
    setTab((current) => stepDrawerSection(current, direction));
    setSectionFocusTick((tick) => tick + 1);
  }

  useEffect(() => {
    if (sectionFocusTick === 0) return;
    tabRefs.current[tab]?.focus();
  }, [sectionFocusTick, tab]);

  useRegisterShortcut('drawer.nextSection', () => moveSection(1));
  useRegisterShortcut('drawer.previousSection', () => moveSection(-1));
  useRegisterShortcut(
    'review.accept',
    () => setAcceptOpen(true),
    detailLoaded && acceptShortcutEnabled(ticket),
  );
  useKeyboardLayer({
    focusDrawerTabs: () => {
      const button = tabRefs.current[tab];
      button?.focus();
      return Boolean(button);
    },
  });

  async function handleRunAgent(force = false) {
    if (!canRunAgent || hasActiveRun || signInWaiting) return;
    setActionError(null);
    try {
      await runAgent.mutateAsync(force ? { force: true } : {});
      setTab('live');
    } catch (err) {
      const message = parseApiErrorMessage(err, 'Unable to start agent run.');
      if (!force && isDependencyWaitMessage(message)) {
        const copy = forceStartDialogCopy(ticket?.waitingOn ?? []);
        const ok = await confirm({
          title: copy.title,
          description: copy.description,
          confirmLabel: 'Force start',
          cancelLabel: 'Keep waiting',
          danger: true,
        });
        if (ok) {
          await handleRunAgent(true);
          return;
        }
        return;
      }
      setActionError(message);
    }
  }

  async function handleStopRun() {
    if (!activeRun) return;
    setActionError(null);
    try {
      await stopRun.mutateAsync(activeRun.id);
    } catch {
      setActionError('Unable to stop agent run.');
    }
  }

  async function handleArchive() {
    setActionError(null);
    try {
      await archiveTicket.mutateAsync();
    } catch {
      setActionError(
        ticket?.hasActiveRun
          ? 'Cannot archive while an agent run is queued or running.'
          : 'Unable to archive ticket.',
      );
    }
  }

  async function handleUnarchive() {
    setActionError(null);
    try {
      await unarchiveTicket.mutateAsync();
    } catch {
      setActionError('Unable to unarchive ticket.');
    }
  }

  const headerBusy =
    !detailLoaded ||
    runAgent.isPending ||
    stopRun.isPending ||
    archiveTicket.isPending ||
    unarchiveTicket.isPending;
  const archiveDisabledReason = ticket?.hasActiveRun
    ? 'Stop or wait for the active agent run before archiving.'
    : null;

  return (
    <FilePreviewProvider ticketId={ticket?.repoId ? ticket.id : null}>
      <header className="flex shrink-0 items-end justify-between gap-4 border-b border-border px-6 py-4">
        <div className="min-w-0">
          <p className="font-body text-xs uppercase tracking-wide text-text-muted">
            Ticket
          </p>
          <SheetTitle className="truncate text-text-primary">
            {isLoading ? 'Loading…' : (ticket?.title ?? 'Ticket detail')}
          </SheetTitle>
          {ticket && (
            <div className="mt-2 flex flex-wrap items-center gap-2">
              <TicketStatusBadge status={ticket.status} />
              {ticket.substatusDisplay && (
                <span
                  className="inline-flex max-w-full items-center rounded-full border border-border bg-surface px-2.5 py-0.5 font-body text-xs text-text-secondary"
                  title={ticket.substatusDisplay.detail}
                >
                  {ticket.substatusMetadata?.kind === 'browser_sign_in' &&
                  ticket.substatusDisplay.detail
                    ? `${ticket.substatusDisplay.label} · ${ticket.substatusDisplay.detail}`
                    : ticket.substatusDisplay.label}
                </span>
              )}
            </div>
          )}
          {repoNotReady && (
            <p className="mt-2 font-body text-sm text-warning">
              Repository path is not ready. Ask an admin to verify in Settings
              → Repositories.
            </p>
          )}
          {signedOutName && (
            <p className="mt-2 font-body text-sm text-danger">
              {signedOutName} is signed out. Its sign-in may have expired.{' '}
              {signedOutCommand && assigneeConnector?.id && (
                <button
                  type="button"
                  className="font-medium text-moss-700 underline-offset-2 hover:underline"
                  onClick={() => setSignInOpen(true)}
                >
                  How to sign in
                </button>
              )}
            </p>
          )}
          {genericActionError && (
            <p className="mt-2 font-body text-sm text-danger">{genericActionError}</p>
          )}
        </div>

        <div className="flex shrink-0 items-center gap-2">
          {ticket && (
            <>
              {!ticket.splitParent && (
                <Button
                  type="button"
                  onClick={() => void handleRunAgent()}
                  disabled={!canRunAgent || hasActiveRun || signInWaiting || headerBusy}
                  title={runAgentDisabledReason ?? undefined}
                  className="px-3 py-1.5"
                >
                  {runAgent.isPending ? 'Starting…' : 'Run Agent'}
                </Button>
              )}

              {activeRun && (
                <Button
                  type="button"
                  variant="destructive"
                  onClick={() => void handleStopRun()}
                  disabled={headerBusy}
                >
                  {stopRun.isPending ? 'Stopping…' : 'Stop'}
                </Button>
              )}

              {ticket.status === 'wait_for_final_review' && !isArchived && (
                <Button
                  type="button"
                  onClick={() => setAcceptOpen(true)}
                  disabled={headerBusy}
                  className="px-3 py-1.5"
                >
                  Accept
                </Button>
              )}

              {isArchived ? (
                <Button
                  type="button"
                  variant="secondary"
                  onClick={() => void handleUnarchive()}
                  disabled={headerBusy}
                >
                  {unarchiveTicket.isPending ? 'Unarchiving…' : 'Unarchive'}
                </Button>
              ) : (
                <Button
                  type="button"
                  variant="secondary"
                  onClick={() => void handleArchive()}
                  disabled={headerBusy || Boolean(ticket.hasActiveRun)}
                  title={archiveDisabledReason ?? undefined}
                >
                  {archiveTicket.isPending ? 'Archiving…' : 'Archive'}
                </Button>
              )}
            </>
          )}

          <Button type="button" variant="secondary" onClick={onClose}>
            Close
          </Button>
        </div>
      </header>

      {ticket && isArchived && (
        <div
          role="status"
          className="shrink-0 border-b border-border bg-paper-200 px-6 py-3 font-body text-sm text-text-secondary"
        >
          This ticket is archived. Unarchive it before changing status,
          assigning agents, running work, or updating fields.
        </div>
      )}

      <nav
        role="tablist"
        aria-label="Ticket sections"
        className="flex shrink-0 gap-1 border-b border-border px-6"
      >
        {TAB_ORDER.map((key) => (
          <button
            key={key}
            ref={(node) => {
              tabRefs.current[key] = node;
            }}
            id={`ticket-section-${key}`}
            type="button"
            role="tab"
            aria-selected={tab === key}
            onClick={() => setTab(key)}
            className={[
              'keyboard-focus border-b-2 px-4 py-3 font-body text-sm transition-colors duration-fast',
              tab === key
                ? 'border-accent text-accent'
                : 'border-transparent text-text-secondary hover:text-text-primary',
            ].join(' ')}
          >
            {DRAWER_SECTION_LABELS[key]}
          </button>
        ))}
      </nav>

      <div className="min-h-0 flex-1 overflow-y-auto">
        {isLoading && <TicketDetailSkeleton />}

        {isError && (
          <div className="px-6 py-5">
            <div className="rounded-lg border border-danger-muted bg-danger-muted/40 p-4">
              <p className="font-body text-sm text-danger">
                Unable to load ticket.
              </p>
              <button
                type="button"
                onClick={() => void refetch()}
                className="mt-2 font-body text-sm font-medium text-moss-700 underline-offset-2 hover:underline"
              >
                Try again
              </button>
            </div>
          </div>
        )}

        {ticket && !detailLoaded && tab === 'detail' && <TicketDetailSkeleton />}

        {ticket && (
          <div className="px-6 pt-4">
            <TicketBrowserSignIns ticketId={ticket.id} />
          </div>
        )}

        {ticket && detailLoaded && tab === 'detail' && (
          <div className="grid h-full gap-0 md:grid-cols-[minmax(0,1fr)_minmax(0,calc(16rem+50px))]">
            <div className="min-h-0 overflow-y-auto px-6 py-5">
              <TicketDetailPanel
                ticket={ticket}
                parentTicket={parentTicket}
                commentsReady={settled}
              />
            </div>
            <div className="min-h-0 overflow-y-auto border-border px-4 py-5 md:border-l">
              <TicketMetadataPanel ticket={ticket} onViewRuns={() => setTab('runs')} />
            </div>
          </div>
        )}

        {ticket && tab === 'live' && (
          <div className="flex h-full min-h-0 flex-col px-6 py-5">
            <LiveRunView
              console={liveConsole}
              runId={liveRun?.id ?? null}
              runStatus={liveRun?.status ?? null}
              shouldReconnect={shouldReconnectLiveRun}
              startedAt={liveRun?.startedAt ?? null}
            />
          </div>
        )}

        {ticket && tab === 'runs' && (
          <div className="px-6 py-5">
            <TicketRunsTab ticketId={ticket.id} />
          </div>
        )}
      </div>
      {acceptOpen && ticket && (
        <AcceptTicketDialog
          ticketId={ticket.id}
          open
          onClose={() => setAcceptOpen(false)}
        />
      )}
      {signInOpen &&
        signedOutName &&
        signedOutCommand &&
        (assigneeConnector?.id ?? assignee?.connector) && (
        <SignInHelpDialog
          open
          onOpenChange={setSignInOpen}
          connectorId={assigneeConnector?.id ?? assignee?.connector ?? ''}
          displayName={signedOutName}
          command={signedOutCommand}
          onSignedIn={() => setActionError(null)}
        />
      )}
    </FilePreviewProvider>
  );
}
