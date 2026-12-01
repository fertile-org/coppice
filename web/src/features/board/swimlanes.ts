import { isTicketStatus, type TicketStatus } from './columns';
import type { SplitProgress, Ticket } from './useTickets';

export interface SplitLane {
  kind: 'split' | 'family';
  parentId: string;
  title: string;
  /** Split lanes only — drives Needs review / merged count / position sort. */
  progress?: SplitProgress;
  /** Board children finished (Done or archived) / total board children. */
  doneCount: number;
  childCount: number;
  /** Parent ticket from the unfiltered board list; never a lane card. */
  parent: Ticket;
  /** Sub-tickets only. */
  tickets: Ticket[];
}

function familyFinished(progress: SplitProgress): boolean {
  return (
    progress.children.length > 0 &&
    progress.children.every((child) => child.archived || child.status === 'done')
  );
}

function isFinishedChild(ticket: Ticket): boolean {
  return Boolean(ticket.archivedAt) || ticket.status === 'done';
}

function isSplitParent(ticket: Ticket): boolean {
  return Boolean(
    ticket.splitParent ||
      (ticket.splitProgress && ticket.splitProgress.position == null),
  );
}

/**
 * Plan-review splits (`splitProgress`) share a lane while the parent is on the
 * board, not archived, and not Done. A missing, archived, or finished parent
 * sends the family back to the columns, and so does a family whose children are all
 * Done or archived (an archived child is hidden, so the lane would stay empty).
 * The parent lives in `lane.parent` (header), never in `lane.tickets`. A parent
 * with no visible children stays in `rest` as a normal card.
 *
 * After splits, plain `parentTicketId` families (chat accept, etc.) get the same
 * lane shape when the parent is on the board and at least one filtered child is
 * still open. Those lanes do not carry split progress UI.
 */
export function splitLanes(
  tickets: readonly Ticket[],
  boardTickets: readonly Ticket[] = tickets,
): {
  lanes: SplitLane[];
  rest: Ticket[];
} {
  const boardById = new Map(boardTickets.map((ticket) => [ticket.id, ticket]));
  const lanes: SplitLane[] = [];
  const byParent = new Map<string, SplitLane>();
  const deferredParents: Ticket[] = [];
  const rest: Ticket[] = [];

  for (const ticket of tickets) {
    const progress = ticket.splitProgress;
    const parent = progress ? boardById.get(progress.parentTicketId) : undefined;
    if (
      !progress ||
      !parent ||
      parent.archivedAt ||
      parent.status === 'done' ||
      familyFinished(progress)
    ) {
      rest.push(ticket);
      continue;
    }

    if (progress.position == null) {
      deferredParents.push(ticket);
      continue;
    }

    let lane = byParent.get(progress.parentTicketId);
    if (!lane) {
      const parentProgress = parent.splitProgress;
      const progressForLane = parentProgress ?? progress;
      lane = {
        kind: 'split',
        parentId: progress.parentTicketId,
        title: parentProgress?.parentTitle ?? progress.parentTitle,
        progress: progressForLane,
        doneCount: progressForLane.mergedCount,
        childCount: progressForLane.count,
        parent,
        tickets: [],
      };
      byParent.set(progress.parentTicketId, lane);
      lanes.push(lane);
    }
    lane.tickets.push(ticket);
    lane.title = progress.parentTitle;
  }

  for (const ticket of deferredParents) {
    const lane = byParent.get(ticket.id);
    if (lane && ticket.splitProgress) {
      lane.progress = ticket.splitProgress;
      lane.title = ticket.splitProgress.parentTitle;
      lane.doneCount = ticket.splitProgress.mergedCount;
      lane.childCount = ticket.splitProgress.count;
      continue;
    }
    rest.push(ticket);
  }

  return appendFamilyLanes(lanes, rest, boardTickets, boardById);
}

function appendFamilyLanes(
  splitLanesOut: SplitLane[],
  rest: Ticket[],
  boardTickets: readonly Ticket[],
  boardById: Map<string, Ticket>,
): { lanes: SplitLane[]; rest: Ticket[] } {
  const splitParentIds = new Set(splitLanesOut.map((lane) => lane.parentId));
  const boardChildrenByParent = new Map<string, Ticket[]>();
  for (const ticket of boardTickets) {
    const parentId = ticket.parentTicketId;
    if (!parentId) continue;
    const list = boardChildrenByParent.get(parentId);
    if (list) list.push(ticket);
    else boardChildrenByParent.set(parentId, [ticket]);
  }

  const familyTickets = new Map<string, Ticket[]>();
  const leftover: Ticket[] = [];

  for (const ticket of rest) {
    const parentId = ticket.parentTicketId;
    if (!parentId || splitParentIds.has(parentId)) {
      leftover.push(ticket);
      continue;
    }
    const parent = boardById.get(parentId);
    if (
      !parent ||
      parent.archivedAt ||
      parent.status === 'done' ||
      isSplitParent(parent) ||
      splitParentIds.has(parent.id)
    ) {
      leftover.push(ticket);
      continue;
    }
    const list = familyTickets.get(parentId);
    if (list) list.push(ticket);
    else familyTickets.set(parentId, [ticket]);
  }

  const familyParentIds = new Set<string>();
  for (const [parentId, children] of familyTickets) {
    const parent = boardById.get(parentId);
    if (!parent) {
      leftover.push(...children);
      continue;
    }
    const boardChildren = boardChildrenByParent.get(parentId) ?? [];
    const childCount = boardChildren.length;
    const doneCount = boardChildren.filter(isFinishedChild).length;
    const hasOpenFilteredChild = children.some((child) => !isFinishedChild(child));
    if (childCount === 0 || doneCount >= childCount || !hasOpenFilteredChild) {
      leftover.push(...children);
      continue;
    }

    splitLanesOut.push({
      kind: 'family',
      parentId,
      title: parent.title,
      doneCount,
      childCount,
      parent,
      tickets: children.filter((child) => child.id !== parentId),
    });
    familyParentIds.add(parentId);
  }

  const nextRest = leftover.filter((ticket) => !familyParentIds.has(ticket.id));
  return { lanes: splitLanesOut, rest: nextRest };
}

export function ticketsInLaneColumn(lane: SplitLane, status: TicketStatus): Ticket[] {
  return lane.tickets
    .filter((ticket) => ticket.status === status)
    .sort((left, right) => {
      if (lane.kind === 'family') {
        const byCreated = left.createdAt.localeCompare(right.createdAt);
        if (byCreated !== 0) return byCreated;
        return left.id.localeCompare(right.id);
      }
      return (
        (left.splitProgress?.position ?? 0) - (right.splitProgress?.position ?? 0)
      );
    });
}

/** Lane cards precede ungrouped cards in the same status for J/K. */
export function columnTicketIds(
  lanes: readonly SplitLane[],
  collapsed: ReadonlySet<string>,
  status: TicketStatus,
  columnTickets: readonly Ticket[],
): string[] {
  const ids: string[] = [];
  for (const lane of lanes) {
    if (collapsed.has(lane.parentId)) continue;
    for (const ticket of ticketsInLaneColumn(lane, status)) ids.push(ticket.id);
  }
  for (const ticket of columnTickets) ids.push(ticket.id);
  return ids;
}

export function splitChildLabel(
  progress: SplitProgress | null | undefined,
): string | null {
  if (progress?.position == null) return null;
  return `↳ ${progress.position} of ${progress.count}`;
}

export function splitNeedsReview(progress: SplitProgress): boolean {
  return progress.nextActor === 'you';
}

export function laneDropId(parentId: string, status: TicketStatus): string {
  return `lane:${parentId}:${status}`;
}

const LANE_DROP_ID = /^lane:[^:]+:([a-z0-9_]+)$/;

export function statusFromLaneDropId(id: string): TicketStatus | null {
  const status = LANE_DROP_ID.exec(id)?.[1];
  if (!status || !isTicketStatus(status)) return null;
  return status;
}
