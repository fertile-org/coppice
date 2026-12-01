import { describe, expect, it } from 'vitest';
import type { TicketStatus } from './columns';
import {
  columnTicketIds,
  splitChildLabel,
  splitLanes,
  splitNeedsReview,
  statusFromLaneDropId,
  ticketsInLaneColumn,
} from './swimlanes';
import type { SplitProgress, Ticket } from './useTickets';

function makeTicket(
  overrides: Pick<Ticket, 'id' | 'title' | 'status'> & Partial<Ticket>,
): Ticket {
  return {
    boardId: 'board-1',
    description: '',
    createdBy: 'user',
    createdAt: '2026-08-03T00:00:00.000Z',
    updatedAt: '2026-08-03T00:00:00.000Z',
    lastActivityAt: '2026-08-03T00:00:00.000Z',
    ...overrides,
  };
}

function progress(
  overrides: Partial<SplitProgress> = {},
): SplitProgress {
  return {
    parentTicketId: 'parent',
    parentTitle: 'Ship the gate',
    count: 3,
    mergedCount: 1,
    autoStart: true,
    nextActor: 'you',
    children: [],
    ...overrides,
  };
}

describe('splitLanes', () => {
  const parent = makeTicket({
    id: 'parent',
    title: 'Ship the gate',
    status: 'in_progress',
    splitProgress: progress(),
  });
  const ready = makeTicket({
    id: 'child-ready',
    title: 'Child ready',
    status: 'ready',
    parentTicketId: 'parent',
    splitProgress: progress({ position: 1 }),
  });
  const backlog = makeTicket({
    id: 'child-backlog',
    title: 'Child backlog',
    status: 'backlog',
    parentTicketId: 'parent',
    splitProgress: progress({ position: 2 }),
  });
  const done = makeTicket({
    id: 'child-done',
    title: 'Child done',
    status: 'done',
    parentTicketId: 'parent',
    splitProgress: progress({ position: 3 }),
  });
  const plain = makeTicket({
    id: 'plain',
    title: 'Plain ticket',
    status: 'backlog',
    parentTicketId: 'someone-else',
  });

  const grouped = splitLanes([plain, done, parent, backlog, ready]);

  it('puts a split family in one lane and leaves other tickets in the columns', () => {
    expect(grouped.lanes).toHaveLength(1);
    expect(grouped.lanes[0]?.kind).toBe('split');
    expect(grouped.lanes[0]?.parentId).toBe('parent');
    expect(grouped.lanes[0]?.parent.id).toBe('parent');
    expect(grouped.lanes[0]?.tickets.map((ticket) => ticket.id)).toEqual([
      'child-done',
      'child-backlog',
      'child-ready',
    ]);
    expect(grouped.rest.map((ticket) => ticket.id)).toEqual(['plain']);
    expect(grouped.lanes[0]?.progress?.position ?? null).toBeNull();
  });

  it('lists lane cards before ungrouped cards for keyboard order, and skips a collapsed lane', () => {
    const ids = (status: TicketStatus, collapsed = new Set<string>()) =>
      columnTicketIds(
        grouped.lanes,
        collapsed,
        status,
        grouped.rest.filter((ticket) => ticket.status === status),
      );

    expect(ids('backlog')).toEqual(['child-backlog', 'plain']);
    expect(ids('ready')).toEqual(['child-ready']);
    expect(ids('in_progress')).toEqual([]);
    expect(ids('done')).toEqual(['child-done']);
    expect(ids('backlog', new Set(['parent']))).toEqual(['plain']);
  });

  it('returns the family to the columns once every child is Done or archived', () => {
    const child = (id: string, status: TicketStatus, archived: boolean) => ({
      id,
      title: id,
      status,
      position: 1,
      archived,
      merged: status === 'done',
    });
    const family = (children: ReturnType<typeof child>[]) => {
      const split = progress({ children });
      return [
        makeTicket({ id: 'parent', title: 'P', status: 'in_progress', splitProgress: split }),
        makeTicket({
          id: 'c1',
          title: 'c1',
          status: 'done',
          parentTicketId: 'parent',
          splitProgress: { ...split, position: 1 },
        }),
      ];
    };

    const finished = splitLanes(
      family([child('c1', 'done', false), child('c2', 'ready', true)]),
    );
    expect(finished.lanes).toHaveLength(0);
    expect(finished.rest).toHaveLength(2);

    const open = splitLanes(
      family([child('c1', 'done', false), child('c2', 'ready', false)]),
    );
    expect(open.lanes).toHaveLength(1);
    expect(open.lanes[0]?.tickets.map((ticket) => ticket.id)).toEqual(['c1']);
  });

  it('returns finished or orphaned split children to the columns', () => {
    const finishedParent = makeTicket({
      id: 'parent',
      title: 'Ship the gate',
      status: 'done',
      splitProgress: progress({ mergedCount: 3 }),
    });
    const merged = [1, 2, 3].map((position) =>
      makeTicket({
        id: `merged-${position}`,
        title: `Merged ${position}`,
        status: 'done',
        parentTicketId: 'parent',
        splitProgress: progress({ position, mergedCount: 3 }),
      }),
    );

    const finished = splitLanes([finishedParent, ...merged]);
    expect(finished.lanes).toEqual([]);

    const absent = splitLanes([ready, backlog, done], [ready, backlog, done]);
    expect(absent.lanes).toEqual([]);
    expect(absent.rest.map((ticket) => ticket.id)).toEqual([
      'child-ready',
      'child-backlog',
      'child-done',
    ]);
  });

});

describe('family lanes from parentTicketId', () => {
  const parent = makeTicket({
    id: 'chat-parent',
    title: 'Research before planning',
    status: 'backlog',
    priority: 'medium',
  });
  const childA = makeTicket({
    id: 'child-a',
    title: 'Widen ticket_search',
    status: 'backlog',
    parentTicketId: 'chat-parent',
    createdAt: '2026-08-03T00:00:01.000Z',
  });
  const childB = makeTicket({
    id: 'child-b',
    title: 'knowledge_propose URLs',
    status: 'ready',
    parentTicketId: 'chat-parent',
    createdAt: '2026-08-03T00:00:02.000Z',
  });
  const childDone = makeTicket({
    id: 'child-c',
    title: 'Planning citations',
    status: 'done',
    parentTicketId: 'chat-parent',
    createdAt: '2026-08-03T00:00:03.000Z',
  });
  const plain = makeTicket({
    id: 'plain',
    title: 'CLI session expired',
    status: 'in_progress',
  });

  it('groups chat parent/child tickets into a family lane and leaves others in columns', () => {
    const result = splitLanes([plain, childDone, parent, childB, childA]);
    expect(result.lanes).toHaveLength(1);
    expect(result.lanes[0]?.kind).toBe('family');
    expect(result.lanes[0]?.parentId).toBe('chat-parent');
    expect(result.lanes[0]?.title).toBe('Research before planning');
    expect(result.lanes[0]?.doneCount).toBe(1);
    expect(result.lanes[0]?.childCount).toBe(3);
    expect(result.lanes[0]?.progress).toBeUndefined();
    expect(result.lanes[0]?.tickets.map((ticket) => ticket.id).sort()).toEqual([
      'child-a',
      'child-b',
      'child-c',
    ]);
    expect(result.rest.map((ticket) => ticket.id)).toEqual(['plain']);
  });

  it('sorts family children by createdAt then id inside a column', () => {
    const earlier = makeTicket({
      id: 'child-z',
      title: 'Earlier',
      status: 'backlog',
      parentTicketId: 'chat-parent',
      createdAt: '2026-08-03T00:00:00.500Z',
    });
    const result = splitLanes([parent, childA, earlier]);
    expect(
      ticketsInLaneColumn(result.lanes[0]!, 'backlog').map((ticket) => ticket.id),
    ).toEqual(['child-z', 'child-a']);
  });

  it('returns the family to the columns once every child is Done or archived', () => {
    const archived = makeTicket({
      id: 'child-arch',
      title: 'Archived child',
      status: 'ready',
      parentTicketId: 'chat-parent',
      archivedAt: '2026-08-04T00:00:00.000Z',
    });
    const finished = splitLanes([parent, childDone, archived]);
    expect(finished.lanes).toHaveLength(0);
    expect(finished.rest.map((ticket) => ticket.id).sort()).toEqual([
      'chat-parent',
      'child-arch',
      'child-c',
    ]);
  });

  it('returns the family to the columns when the parent is Done or archived', () => {
    const doneParent = { ...parent, status: 'done' as const };
    const done = splitLanes([doneParent, childA, childB]);
    expect(done.lanes).toHaveLength(0);
    expect(done.rest.map((ticket) => ticket.id).sort()).toEqual([
      'chat-parent',
      'child-a',
      'child-b',
    ]);

    const archivedParent = {
      ...parent,
      archivedAt: '2026-08-04T00:00:00.000Z',
    };
    const archived = splitLanes([childA, childB], [archivedParent, childA, childB]);
    expect(archived.lanes).toHaveLength(0);
    expect(archived.rest.map((ticket) => ticket.id).sort()).toEqual([
      'child-a',
      'child-b',
    ]);
  });

  it('does not turn a split parent into a family lane', () => {
    const splitParent = makeTicket({
      id: 'split-parent',
      title: 'Split parent',
      status: 'in_progress',
      splitProgress: progress(),
    });
    const orphanChild = makeTicket({
      id: 'orphan',
      title: 'Plain child of split parent',
      status: 'backlog',
      parentTicketId: 'split-parent',
    });
    const result = splitLanes([splitParent, orphanChild]);
    expect(result.lanes).toHaveLength(0);
    expect(result.rest.map((ticket) => ticket.id).sort()).toEqual([
      'orphan',
      'split-parent',
    ]);
  });
});

describe('split copy and lane drop ids', () => {
  it('labels children, review gates, and lane drop ids', () => {
    expect(splitChildLabel(progress({ position: 2 }))).toBe('↳ 2 of 3');
    expect(splitChildLabel(progress())).toBeNull();
    expect(splitNeedsReview(progress({ nextActor: 'you' }))).toBe(true);
    expect(splitNeedsReview(progress({ nextActor: 'agent' }))).toBe(false);
    expect(statusFromLaneDropId('lane:parent:wait_for_final_review')).toBe(
      'wait_for_final_review',
    );
    expect(statusFromLaneDropId('lane:parent:nope')).toBeNull();
    expect(statusFromLaneDropId('backlog')).toBeNull();
  });
});
