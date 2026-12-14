import { DndContext } from '@dnd-kit/core';
import { useLayoutEffect, useState, type CSSProperties } from 'react';
import { Button } from '../../../../web/src/components/ui/button';
import { BoardSwitcher } from '../../../../web/src/features/boards/BoardSwitcher';
import { BOARD_COLUMNS } from '../../../../web/src/features/board/columns';
import { BoardColumn, BoardColumnHeader } from '../../../../web/src/features/board/BoardColumn';
import { BoardFilterButton } from '../../../../web/src/features/board/BoardFilterDrawer';
import { BoardSettingsButton } from '../../../../web/src/features/board/BoardSettingsDrawer';
import { useReviewCapacity } from '../../../../web/src/features/board/useReviewCapacity';
import { buildTicketHierarchyIndex } from '../../../../web/src/features/board/ticketHierarchy';
import { TicketCard } from '../../../../web/src/features/board/TicketCard';
import type { Ticket } from '../../../../web/src/features/board/useTickets';
import { BOARD_ID, agentsById } from './fixtures';
import type { Scene } from './timeline';

const STRIDE = 288 + 16;

interface HeroBoardProps {
  scene: Scene;
  story: Ticket;
  others: Ticket[];
}

export function HeroBoard({ scene, story, others }: HeroBoardProps) {
  const reviewCapacity = useReviewCapacity(BOARD_ID);
  const hierarchy = buildTicketHierarchyIndex([...others, story]);
  const [slotTop, setSlotTop] = useState(64);
  const [cardHeight, setCardHeight] = useState(148);
  const owner = scene.pads.reduce(
    (best, pad, index) => (pad > best.pad ? { index, pad } : best),
    { index: scene.move.toCol, pad: -1 },
  ).index;

  useLayoutEffect(() => {
    const grid = document.getElementById('hero-board-grid');
    const inner = document.querySelector('#hero-board section > div');
    if (!grid || !inner) return;
    const top = inner.getBoundingClientRect().top - grid.getBoundingClientRect().top;
    if (Math.abs(top - slotTop) > 1) setSlotTop(top);
  }, [slotTop]);

  // Keep the card in the left third of the board, and pan only as far as that needs.
  const shift = Math.max(0, scene.column * STRIDE + 8 - 1080 * 0.3);

  const padStyle = Object.fromEntries(
    scene.pads.map((pad, index) => [`--pad-${index}`, `${Math.round(pad * cardHeight)}px`]),
  ) as CSSProperties;

  return (
    <div>
      <div className="mb-6 flex flex-wrap items-end justify-between gap-4">
        <div>
          <BoardSwitcher boardId={BOARD_ID} boardName="awesome-app" boardsPending={false} />
          <p className="mt-1 font-body text-sm text-text-secondary">
            Drag tickets between columns to update status.
          </p>
        </div>
        <div className="flex gap-2">
          <BoardSettingsButton saved={reviewCapacity.saved} onClick={() => {}} />
          <BoardFilterButton activeCount={0} onClick={() => {}} />
          <Button type="button">+ New ticket</Button>
        </div>
      </div>
      <DndContext>
        <div id="hero-board" className="relative -mx-8 overflow-hidden px-8 pb-4">
          <div
            id="hero-board-grid"
            className="relative grid min-w-max gap-x-4 gap-y-3"
            style={{
              ...padStyle,
              gridTemplateColumns: `repeat(${BOARD_COLUMNS.length}, 18rem)`,
              transform: `translateX(${-shift}px)`,
            }}
          >
            {BOARD_COLUMNS.map((column, columnIndex) => {
              const count = others.filter((ticket) => ticket.status === column.status).length;
              return (
                <BoardColumnHeader
                  key={`head-${column.status}`}
                  column={column}
                  columnIndex={columnIndex}
                  matchingCount={count + (owner === columnIndex ? 1 : 0)}
                />
              );
            })}
            {BOARD_COLUMNS.map((column, columnIndex) => (
              <BoardColumn
                key={column.status}
                column={column}
                columnIndex={columnIndex}
                hideHeader
                tickets={others.filter((ticket) => ticket.status === column.status)}
                hierarchyIndex={hierarchy}
                agentsById={agentsById}
                onOpenTicket={() => {}}
              />
            ))}
            <div
              data-hero-story=""
              style={{
                position: 'absolute',
                left: scene.column * STRIDE + 8,
                top: slotTop,
                width: 272,
                zIndex: 4,
                pointerEvents: 'none',
              }}
            >
              <div
                ref={(node) => {
                  if (!node) return;
                  const next = node.offsetHeight;
                  if (next > 0 && Math.abs(next - cardHeight) > 2) setCardHeight(next);
                }}
              >
                <TicketCard
                  ticket={story}
                  onOpen={() => {}}
                  isLive={scene.live}
                  assigneeName={agentsById.get(story.assigneeAgentId ?? '')}
                  tabIndex={-1}
                />
              </div>
            </div>
          </div>
        </div>
      </DndContext>
    </div>
  );
}
