import {
  DndContext,
  DragOverlay,
  PointerSensor,
  useSensor,
  useSensors,
  type DragEndEvent,
  type DragStartEvent,
} from '@dnd-kit/core';
import { useQueryClient } from '@tanstack/react-query';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useNavigate, useParams, useSearchParams } from 'react-router-dom';
import { useToast } from '../../components/ToastProvider';
import { Button } from '../../components/ui/button';
import { useStableCallback } from '../../lib/useStableCallback';
import { useConfirm } from '../../components/ui/confirm-dialog';
import { apiErrorToastMessage, parseApiErrorMessage } from '../../lib/api';
import { useAgents } from '../agents/useAgents';
import { codeReviewHref } from '../code/codeReviewHref';
import { openCodeReview } from '../code/openCodeReview';
import { useKeyboardEnvironment, useKeyboardLayer } from '../keyboard/useKeyboard';
import { approveTicketPlan } from '../plan/approvePlan';
import { PLAN_COPY } from '../plan/copy';
import { useRepos } from '../repos/useRepos';
import { AcceptTicketDialog } from '../tickets/AcceptTicketDialog';
import {
  forceStartDialogCopy,
  isDependencyWaitMessage,
} from '../tickets/dependencyWait';
import { TicketDrawer } from '../tickets/TicketDrawer';
import { commentsQueryKey, ticketQueryKey, useAssignSuggested } from '../tickets/useTicket';
import { BoardSwitcher } from '../boards/BoardSwitcher';
import { setLastBoardId, useBoards } from '../boards/useBoards';
import {
  BoardFilterButton,
  BoardFilterDrawer,
} from './BoardFilterDrawer';
import {
  countActiveBoardFilters,
  DEFAULT_BOARD_FILTERS,
  filterTickets,
  includeArchivedForVisibility,
  parseBoardFilters,
  writeBoardFilters,
  type BoardFilters,
} from './boardFilters';
import {
  boardFocusDomId,
  movedToColumnAnnouncement,
  reconcileBoardFocus,
  type BoardColumnSnapshot,
  type BoardFocus,
} from './boardFocus';
import { BoardColumn, BoardColumnHeader } from './BoardColumn';
import { NewTicketDialog } from './NewTicketDialog';
import { SplitLaneRow } from './SplitLaneRow';
import { useBoardKeyboard } from './useBoardKeyboard';
import { useTicketShortcuts } from './useTicketShortcuts';
import {
  BoardSettingsButton,
  BoardSettingsDrawer,
} from './BoardSettingsDrawer';
import { ReviewWaitingChip } from './ReviewWaitingChip';
import { useReviewCapacity } from './useReviewCapacity';
import { BOARD_COLUMNS, isTicketStatus, type TicketStatus } from './columns';
import {
  DONE_COLUMN_PAGE_SIZE,
  filterNeedsAction,
  sortDoneTickets,
  visibleDoneTickets,
} from './doneColumn';
import { resolveAssigneeName, TicketCard } from './TicketCard';
import { buildTicketHierarchyIndex } from './ticketHierarchy';
import { columnTicketIds, splitLanes, statusFromLaneDropId } from './swimlanes';
import {
  ticketsQueryKey,
  useCreateTicket,
  useStartPlanRun,
  useTickets,
  useUpdateTicketStatus,
  type CreateTicketInput,
  type Ticket,
} from './useTickets';

function resolveDropStatus(
  overId: string | number,
  ticketsById: Map<string, Ticket>,
): TicketStatus | null {
  const id = String(overId);
  if (isTicketStatus(id)) return id;
  const laneStatus = statusFromLaneDropId(id);
  if (laneStatus) return laneStatus;
  const ticket = ticketsById.get(id);
  return ticket?.status ?? null;
}

export function BoardPage() {
  const { boardId } = useParams<{ boardId: string }>();
  const { data: boards, isPending: boardsPending } = useBoards();
  const boardName = boards?.find((board) => board.id === boardId)?.name;
  const [searchParams, setSearchParams] = useSearchParams();
  const queryClient = useQueryClient();
  const selectedTicketId = searchParams.get('ticket');
  const [filterOpen, setFilterOpen] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const panelOpen = filterOpen || settingsOpen;
  const reviewCapacity = useReviewCapacity(boardId);

  // Keyed on the filter params only, so opening a ticket (`?ticket=`) does not
  // recompute the board.
  const filterKey = writeBoardFilters(
    new URLSearchParams(),
    parseBoardFilters(searchParams),
  ).toString();
  const filters = useMemo(
    () => parseBoardFilters(new URLSearchParams(filterKey)),
    [filterKey],
  );
  const includeArchived = includeArchivedForVisibility(filters.visibility);
  const activeFilterCount = countActiveBoardFilters(filters);

  const { data: tickets, isLoading, isError, refetch } = useTickets(
    boardId,
    includeArchived,
  );
  const { data: agents } = useAgents();
  const { data: repos } = useRepos();
  const toast = useToast();
  const confirm = useConfirm();
  const navigate = useNavigate();
  const createTicket = useCreateTicket(boardId ?? '');
  const updateStatus = useUpdateTicketStatus(boardId ?? '', includeArchived);
  const startPlan = useStartPlanRun(boardId ?? '');
  const assignSuggested = useAssignSuggested(boardId ?? '');

  const [activeTicket, setActiveTicket] = useState<Ticket | null>(null);
  const [focusState, setFocusState] = useState<BoardFocus | null>(null);
  const [focusGeneration, setFocusGeneration] = useState(0);
  const [moveAnnouncement, setMoveAnnouncement] = useState('');
  const [acceptTicket, setAcceptTicket] = useState<Ticket | null>(null);
  const [newTicketOpen, setNewTicketOpen] = useState(false);
  const [doneLimit, setDoneLimit] = useState(DONE_COLUMN_PAGE_SIZE);
  const [needsActionOnly, setNeedsActionOnly] = useState(false);
  const toggleNeedsAction = useCallback(() => {
    setNeedsActionOnly((current) => !current);
    setDoneLimit(DONE_COLUMN_PAGE_SIZE);
  }, []);
  const [collapsedLaneIds, setCollapsedLaneIds] = useState<ReadonlySet<string>>(
    () => new Set(),
  );
  const [limitBoardId, setLimitBoardId] = useState(boardId);
  if (boardId !== limitBoardId) {
    setLimitBoardId(boardId);
    setDoneLimit(DONE_COLUMN_PAGE_SIZE);
  }
  const returnTicketId = useRef<string | null>(null);

  // Keep the current object when nothing changed so memoized columns skip.
  const focusCard = useCallback((ticketId: string) => {
    setFocusState((current) =>
      current?.type === 'card' && current.ticketId === ticketId
        ? current
        : { type: 'card', ticketId },
    );
  }, []);
  const focusHeading = useCallback((column: number) => {
    setFocusState((current) =>
      current?.type === 'heading' && current.column === column
        ? current
        : { type: 'heading', column },
    );
  }, []);

  const openTicket = useStableCallback((ticketId: string) => {
    returnTicketId.current = ticketId;
    focusCard(ticketId);
    setFilterOpen(false);
    setSettingsOpen(false);
    setSearchParams((prev) => {
      const next = new URLSearchParams(prev);
      next.set('ticket', ticketId);
      return next;
    });
  });

  const agentsById = useMemo(() => {
    const map = new Map<string, string>();
    for (const agent of agents ?? []) {
      map.set(agent.id, agent.name);
    }
    return map;
  }, [agents]);

  const sensors = useSensors(
    useSensor(PointerSensor, {
      activationConstraint: { distance: 8 },
    }),
  );

  useEffect(() => {
    if (boardId) setLastBoardId(boardId);
  }, [boardId]);

  const filteredTickets = useMemo(
    () => filterTickets(tickets ?? [], filters),
    [tickets, filters],
  );
  const { lanes, rest: ungroupedTickets } = useMemo(
    () => splitLanes(filteredTickets, tickets ?? []),
    [filteredTickets, tickets],
  );

  const ticketsById = useMemo(
    () => new Map((tickets ?? []).map((t) => [t.id, t])),
    [tickets],
  );

  const hierarchyIndex = useMemo(
    () => buildTicketHierarchyIndex(tickets ?? []),
    [tickets],
  );

  const ticketsByStatus = useMemo(() => {
    const grouped = new Map<TicketStatus, Ticket[]>(
      BOARD_COLUMNS.map((c) => [c.status, []]),
    );
    for (const ticket of ungroupedTickets) {
      const list = grouped.get(ticket.status);
      if (list) list.push(ticket);
    }
    const done = grouped.get('done');
    if (done) grouped.set('done', sortDoneTickets(done));
    return grouped;
  }, [ungroupedTickets]);

  const needsActionCount = useMemo(
    () => filterNeedsAction(ticketsByStatus.get('done') ?? []).length,
    [ticketsByStatus],
  );
  // The filter lapses on its own once nothing needs action.
  const doneNeedsActionOnly = needsActionOnly && needsActionCount > 0;
  const doneList = useMemo(() => {
    const done = ticketsByStatus.get('done') ?? [];
    return doneNeedsActionOnly ? filterNeedsAction(done) : done;
  }, [doneNeedsActionOnly, ticketsByStatus]);

  const focusedDoneIndex = useMemo(() => {
    if (focusState?.type !== 'card') return -1;
    return doneList.findIndex((ticket) => ticket.id === focusState.ticketId);
  }, [focusState, doneList]);

  const visibleTicketsByStatus = useMemo(() => {
    const done = doneList;
    const next = new Map(ticketsByStatus);
    next.set('done', visibleDoneTickets(done, doneLimit, focusedDoneIndex));
    return next;
  }, [doneLimit, focusedDoneIndex, ticketsByStatus, doneList]);

  const columnSnapshots = useMemo<BoardColumnSnapshot[]>(
    () =>
      BOARD_COLUMNS.map((column) => ({
        ticketIds: columnTicketIds(
          lanes,
          collapsedLaneIds,
          column.status,
          visibleTicketsByStatus.get(column.status) ?? [],
        ),
      })),
    [collapsedLaneIds, lanes, visibleTicketsByStatus],
  );

  const toggleLane = useCallback((parentId: string) => {
    setCollapsedLaneIds((current) => {
      const next = new Set(current);
      if (next.has(parentId)) next.delete(parentId);
      else next.add(parentId);
      return next;
    });
  }, []);
  const boardFocus = useMemo(
    () => reconcileBoardFocus(columnSnapshots, focusState),
    [columnSnapshots, focusState],
  );
  const closeDrawer = useCallback(() => {
    setSearchParams((prev) => {
      const next = new URLSearchParams(prev);
      next.delete('ticket');
      return next;
    });
    if (boardId) {
      void queryClient.invalidateQueries({ queryKey: ticketsQueryKey(boardId) });
    }
    returnTicketId.current = selectedTicketId ?? returnTicketId.current;
    const ticketId = returnTicketId.current;
    if (!ticketId) return;
    setFocusState({ type: 'card', ticketId });
    setFocusGeneration((generation) => generation + 1);
  }, [boardId, queryClient, selectedTicketId, setSearchParams]);

  const columnsRef = useRef(columnSnapshots);
  const focusRef = useRef(boardFocus);
  const focusDomIdRef = useRef(boardFocusDomId(boardFocus));
  const closeDrawerRef = useRef(closeDrawer);

  useEffect(() => {
    columnsRef.current = columnSnapshots;
    focusRef.current = boardFocus;
    focusDomIdRef.current = boardFocusDomId(boardFocus);
    closeDrawerRef.current = closeDrawer;
  }, [columnSnapshots, boardFocus, closeDrawer]);

  const drawerOpen = Boolean(selectedTicketId) && !panelOpen;
  useKeyboardEnvironment({ drawerOpen, modalOpen: panelOpen });

  function moveBoardFocus(next: BoardFocus) {
    setFocusState(next);
    setFocusGeneration((generation) => generation + 1);
  }

  const handleShowMoreDone = useStableCallback(() => {
    const sorted = doneList;
    const currentVisible = visibleDoneTickets(sorted, doneLimit, focusedDoneIndex);
    const nextLimit = Math.max(doneLimit, currentVisible.length) + DONE_COLUMN_PAGE_SIZE;
    const nextVisible = visibleDoneTickets(sorted, nextLimit, focusedDoneIndex);
    const firstNew = sorted[currentVisible.length];
    setDoneLimit(nextLimit);
    if (nextVisible.length >= sorted.length && firstNew) {
      moveBoardFocus({ type: 'card', ticketId: firstNew.id });
    }
  });

  useBoardKeyboard({
    enabled: !drawerOpen && !panelOpen,
    columnsRef,
    focusRef,
    onMove: moveBoardFocus,
    onOpenTicket: openTicket,
  });

  function commitStatus(
    ticketId: string,
    targetStatus: TicketStatus,
    force = false,
  ) {
    const columnLabel = BOARD_COLUMNS.find((column) => column.status === targetStatus)
      ?.label;
    void updateStatus
      .mutateAsync({ ticketId, status: targetStatus, force: force || undefined })
      .then((updated) => {
        if (updated) {
          queryClient.setQueryData(ticketQueryKey(ticketId), updated);
        }
        if (columnLabel) setMoveAnnouncement(movedToColumnAnnouncement(columnLabel));
      })
      .catch(async (err: unknown) => {
        const message = parseApiErrorMessage(err);
        if (!force && isDependencyWaitMessage(message)) {
          const waitingOn =
            ticketsById.get(ticketId)?.waitingOn ??
            (queryClient.getQueryData<Ticket>(ticketQueryKey(ticketId))
              ?.waitingOn ??
              []);
          const copy = forceStartDialogCopy(waitingOn);
          const ok = await confirm({
            title: copy.title,
            description: copy.description,
            confirmLabel: 'Force start',
            cancelLabel: 'Keep waiting',
            danger: true,
          });
          if (ok) {
            commitStatus(ticketId, targetStatus, true);
            return;
          }
          return;
        }
        toast.error(apiErrorToastMessage(message));
      });
  }

  function approveFocusedPlan(ticketId: string) {
    // Accept recommended defaults for any unpicked plan-run sets.
    void approveTicketPlan(ticketId, undefined, true)
      .then(() => {
        void queryClient.invalidateQueries({ queryKey: ticketQueryKey(ticketId) });
        void queryClient.invalidateQueries({ queryKey: commentsQueryKey(ticketId) });
        if (boardId) {
          void queryClient.invalidateQueries({ queryKey: ticketsQueryKey(boardId) });
        }
      })
      .catch((err: unknown) => {
        toast.error(apiErrorToastMessage(parseApiErrorMessage(err)));
      });
  }

  useTicketShortcuts({
    drawerOpen,
    selectedTicketId,
    ticketsById,
    columnsRef,
    focusRef,
    repos,
    onOpenTicket: openTicket,
    onMoveStatus: commitStatus,
    onApprove: approveFocusedPlan,
    onAccept: setAcceptTicket,
    onOpenCode: (ticket) => {
      if (!ticket.repoId) return;
      openCodeReview(codeReviewHref(ticket.id, ticket.repoId, null), navigate);
    },
  });

  useEffect(() => {
    if (focusGeneration === 0) return;
    const node = document.querySelector(
      `[data-board-focus-id="${CSS.escape(focusDomIdRef.current)}"]`,
    );
    if (!(node instanceof HTMLElement)) return;
    node.focus();
    node.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  }, [focusGeneration]);

  const [shownTicketId, setShownTicketId] = useState(selectedTicketId);
  if (selectedTicketId && selectedTicketId !== shownTicketId) {
    setShownTicketId(selectedTicketId);
  }
  const shownParentTicket = shownTicketId
    ? (hierarchyIndex.get(shownTicketId)?.parent ?? null)
    : null;

  function updateFilters(next: BoardFilters) {
    setSearchParams(writeBoardFilters(searchParams, next), { replace: true });
  }

  function clearFilters() {
    setSearchParams(writeBoardFilters(searchParams, DEFAULT_BOARD_FILTERS), {
      replace: true,
    });
  }

  function restoreBoardFocus() {
    const ticketId = returnTicketId.current;
    if (!ticketId) return;
    moveBoardFocus({ type: 'card', ticketId });
  }

  useKeyboardLayer({
    closeDrawer: () => closeDrawerRef.current(),
  });

  function clearSelectedTicket() {
    if (!selectedTicketId) return;
    setSearchParams((prev) => {
      const next = new URLSearchParams(prev);
      next.delete('ticket');
      return next;
    });
  }

  function openFilters() {
    clearSelectedTicket();
    setSettingsOpen(false);
    setFilterOpen(true);
  }

  function openSettings() {
    clearSelectedTicket();
    setFilterOpen(false);
    setSettingsOpen(true);
  }

  function handleDragStart(event: DragStartEvent) {
    const ticket = event.active.data.current?.ticket as Ticket | undefined;
    setActiveTicket(ticket ?? ticketsById.get(String(event.active.id)) ?? null);
  }

  function handleDragEnd(event: DragEndEvent) {
    setActiveTicket(null);
    const { active, over } = event;
    if (!over || !boardId) return;

    const ticketId = String(active.id);
    const ticket = ticketsById.get(ticketId);
    if (!ticket || ticket.archivedAt) return;

    const targetStatus = resolveDropStatus(over.id, ticketsById);
    if (!targetStatus || targetStatus === ticket.status) return;
    commitStatus(ticketId, targetStatus);
  }

  const handleQuickAdd = useStableCallback(
    async (title: string) => {
      await createTicket.mutateAsync({ title });
    },
  );

  const handleNewTicketCreate = useStableCallback(
    async (input: CreateTicketInput) => {
      const ticket = await createTicket.mutateAsync(input);
      openTicket(ticket.id);
    },
  );

  const handleRunPlan = useStableCallback((ticketId: string) => {
    void startPlan.mutateAsync(ticketId).catch((err: unknown) => {
      toast.error(apiErrorToastMessage(parseApiErrorMessage(err)));
    });
  });

  const handleAssignSuggested = useStableCallback((ticketId: string, agentId: string) => {
    void assignSuggested
      .mutateAsync({ ticketId, agentId })
      .then(() => {
        toast.success(PLAN_COPY.assignedToPm);
      })
      .catch((err: unknown) => {
        toast.error(
          apiErrorToastMessage(parseApiErrorMessage(err, PLAN_COPY.assignPmFailed)),
        );
      });
  });

  if (!boardId) {
    return (
      <p className="font-body text-sm text-danger">Missing board id.</p>
    );
  }

  return (
    <div>
      <div className="mb-6 flex flex-wrap items-end justify-between gap-4">
        <div>
          <BoardSwitcher
            boardId={boardId}
            boardName={boardName}
            boardsPending={boardsPending}
          />
          <p className="mt-1 font-body text-sm text-text-secondary">
            Drag tickets between columns to update status.
          </p>
          <ReviewWaitingChip saved={reviewCapacity.saved} />
        </div>
        <div className="flex gap-2">
          <BoardSettingsButton
            saved={reviewCapacity.saved}
            onClick={openSettings}
          />
          <BoardFilterButton
            activeCount={activeFilterCount}
            onClick={openFilters}
          />
          <Button type="button" onClick={() => setNewTicketOpen(true)}>
            + New ticket
          </Button>
        </div>
      </div>

      {isLoading && (
        <p className="font-body text-sm text-text-muted">Loading tickets…</p>
      )}

      {isError && (
        <div className="rounded-lg border border-danger-muted bg-danger-muted/50 p-4">
          <p className="font-body text-sm text-danger">
            Unable to load tickets.
          </p>
          <button
            type="button"
            onClick={() => void refetch()}
            className="mt-2 font-body text-sm font-medium text-moss-700 underline-offset-2 hover:underline"
          >
            Try again
          </button>
        </div>
      )}

      {!isLoading && !isError && (
        <DndContext
          sensors={sensors}
          onDragStart={handleDragStart}
          onDragEnd={handleDragEnd}
        >
          <div className="sr-only" aria-live="polite" aria-atomic="true">
            {moveAnnouncement}
          </div>
          <div id="board" className="relative -mx-8 overflow-x-auto px-8 pb-4">
            <div
              className="grid min-w-max gap-x-4 gap-y-3"
              style={{
                gridTemplateColumns: `repeat(${BOARD_COLUMNS.length}, 18rem)`,
              }}
            >
              {BOARD_COLUMNS.map((column, columnIndex) => {
                const ungroupedCount =
                  column.status === 'done'
                    ? doneList.length
                    : (ticketsByStatus.get(column.status) ?? []).length;
                // Badge = ungrouped only; focusable when lanes + ungrouped are empty.
                return (
                  <BoardColumnHeader
                    key={`head-${column.status}`}
                    column={column}
                    columnIndex={columnIndex}
                    matchingCount={ungroupedCount}
                    headingFocusable={
                      (columnSnapshots[columnIndex]?.ticketIds.length ?? 0) === 0
                    }
                    headingFocused={
                      boardFocus.type === 'heading' &&
                      boardFocus.column === columnIndex
                    }
                    onHeadingFocus={focusHeading}
                    needsActionCount={
                      column.status === 'done' ? needsActionCount : 0
                    }
                    needsActionOnly={
                      column.status === 'done' && doneNeedsActionOnly
                    }
                    onToggleNeedsAction={
                      column.status === 'done' ? toggleNeedsAction : undefined
                    }
                  />
                );
              })}
              {lanes.map((lane) => (
                <SplitLaneRow
                  key={lane.parentId}
                  lane={lane}
                  collapsed={collapsedLaneIds.has(lane.parentId)}
                  onToggle={toggleLane}
                  hierarchyIndex={hierarchyIndex}
                  agentsById={agentsById}
                  onOpenTicket={openTicket}
                  onRunPlan={handleRunPlan}
                  planRunTicketId={
                    startPlan.isPending ? (startPlan.variables ?? null) : null
                  }
                  onAssignSuggested={handleAssignSuggested}
                  assignSuggestedTicketId={
                    assignSuggested.isPending
                      ? (assignSuggested.variables?.ticketId ?? null)
                      : null
                  }
                  hasBoardFocus
                  focusedTicketId={
                    boardFocus.type === 'card' &&
                    lane.tickets.some((ticket) => ticket.id === boardFocus.ticketId)
                      ? boardFocus.ticketId
                      : null
                  }
                  onCardFocus={focusCard}
                />
              ))}
              {lanes.length > 0 && (
                <div className="col-span-full mt-1 font-body text-xs uppercase tracking-wide text-text-muted">
                  Other tickets
                </div>
              )}
              {BOARD_COLUMNS.map((column, columnIndex) => (
                <BoardColumn
                  key={column.status}
                  column={column}
                  columnIndex={columnIndex}
                  hideHeader
                  tickets={visibleTicketsByStatus.get(column.status) ?? []}
                  totalCount={
                    column.status === 'done'
                      ? doneList.length
                      : (ticketsByStatus.get(column.status) ?? []).length
                  }
                  onShowMore={column.status === 'done' ? handleShowMoreDone : undefined}
                  needsActionCount={column.status === 'done' ? needsActionCount : 0}
                  needsActionOnly={column.status === 'done' && doneNeedsActionOnly}
                  onToggleNeedsAction={
                    column.status === 'done' ? toggleNeedsAction : undefined
                  }
                  hierarchyIndex={hierarchyIndex}
                  agentsById={agentsById}
                  showQuickAdd={column.status === 'backlog'}
                  onQuickAdd={handleQuickAdd}
                  isAdding={createTicket.isPending}
                  onOpenTicket={openTicket}
                  onRunPlan={handleRunPlan}
                  planRunTicketId={
                    startPlan.isPending ? (startPlan.variables ?? null) : null
                  }
                  onAssignSuggested={handleAssignSuggested}
                  assignSuggestedTicketId={
                    assignSuggested.isPending
                      ? (assignSuggested.variables?.ticketId ?? null)
                      : null
                  }
                  hasBoardFocus
                  focusedTicketId={
                    boardFocus.type === 'card' &&
                    (visibleTicketsByStatus.get(column.status) ?? []).some(
                      (ticket) => ticket.id === boardFocus.ticketId,
                    )
                      ? boardFocus.ticketId
                      : null
                  }
                  onCardFocus={focusCard}
                />
              ))}
            </div>
          </div>

          <DragOverlay>
            {activeTicket ? (
              <div className="w-72 rotate-2 opacity-95">
                <TicketCard
                  ticket={activeTicket}
                  hierarchy={hierarchyIndex.get(activeTicket.id)}
                  onOpen={() => {}}
                  isLive={activeTicket.hasActiveRun ?? false}
                  assigneeName={resolveAssigneeName(
                    activeTicket.assigneeAgentId,
                    agentsById,
                  )}
                  tabIndex={-1}
                />
              </div>
            ) : null}
          </DragOverlay>
        </DndContext>
      )}

      {shownTicketId && (
        <TicketDrawer
          open={Boolean(selectedTicketId) && !panelOpen}
          ticketId={shownTicketId}
          parentTicket={shownParentTicket}
          onClose={closeDrawer}
          onRestoreFocus={restoreBoardFocus}
        />
      )}

      <BoardFilterDrawer
        open={filterOpen}
        filters={filters}
        onChange={updateFilters}
        onClose={() => setFilterOpen(false)}
        onClear={clearFilters}
      />

      <BoardSettingsDrawer
        open={settingsOpen}
        boardId={boardId}
        capacity={reviewCapacity}
        repos={repos}
        onClose={() => setSettingsOpen(false)}
      />

      {acceptTicket && (
        <AcceptTicketDialog
          ticketId={acceptTicket.id}
          open
          onClose={() => setAcceptTicket(null)}
        />
      )}

      <NewTicketDialog
        open={newTicketOpen}
        repos={repos ?? []}
        defaultRepoId={reviewCapacity.saved?.defaultRepoId}
        isPending={createTicket.isPending}
        onClose={() => setNewTicketOpen(false)}
        onCreate={handleNewTicketCreate}
      />
    </div>
  );
}
