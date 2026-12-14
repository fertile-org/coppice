import { Easing, interpolate } from 'remotion';

export const FPS = 30;
/** 56.7 seconds. Holds stay readable, and the Ready → In Progress move is slow enough to watch. */
export const HERO_FRAMES = 1700;
/** How long a caption takes to fade in or out. Neighbours overlap by this many frames. */
export const CAPTION_FADE = 18;

const easeInOut = Easing.inOut(Easing.cubic);

export function ease(frame: number, start: number, end: number): number {
  if (end <= start) return frame >= end ? 1 : 0;
  return interpolate(frame, [start, end], [0, 1], {
    easing: easeInOut,
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
}

export function fade(frame: number, start: number, end: number, edge = 12): number {
  const inn = ease(frame, start, start + edge);
  const out = 1 - ease(frame, end - edge, end);
  return Math.min(inn, out);
}

interface Stop {
  at: number;
  col: number;
}

/**
 * Column index of the story ticket. The drawer finishes closing while the
 * card is still in Plan Review. It then eases into Ready, holds, and only
 * then slides into In Progress with the camera.
 */
const STOPS: Stop[] = [
  { at: 0, col: 0 },
  { at: 110, col: 0 },
  { at: 175, col: 1 },
  { at: 620, col: 1 },
  { at: 700, col: 2 },
  { at: 790, col: 2 },
  { at: 910, col: 3 },
  { at: 1000, col: 3 },
  { at: 1070, col: 4 },
  { at: 1140, col: 4 },
  { at: 1210, col: 5 },
  { at: 1270, col: 5 },
  { at: 1340, col: 6 },
  { at: 1560, col: 6 },
  { at: 1640, col: 7 },
  { at: 1700, col: 7 },
];

export interface Move {
  fromCol: number;
  toCol: number;
  /** 0 at the start column, 1 at the destination. */
  t: number;
}

export function storyMove(frame: number): Move {
  for (let i = 0; i < STOPS.length - 1; i++) {
    const current = STOPS[i]!;
    const next = STOPS[i + 1]!;
    if (frame <= next.at) {
      if (current.col === next.col) {
        return { fromCol: current.col, toCol: current.col, t: 1 };
      }
      return {
        fromCol: current.col,
        toCol: next.col,
        t: ease(frame, current.at, next.at),
      };
    }
  }
  const last = STOPS[STOPS.length - 1]!;
  return { fromCol: last.col, toCol: last.col, t: 1 };
}

export function storyColumn(frame: number): number {
  const move = storyMove(frame);
  return move.fromCol + (move.toCol - move.fromCol) * move.t;
}

/** Card chrome stays with the column it left until the slide is mostly done. */
export function appearanceColumn(move: Move): number {
  if (move.fromCol === move.toCol || move.t >= 0.72) return move.toCol;
  return move.fromCol;
}

export const CAPTIONS = [
  { text: 'Write a ticket.', from: 0, to: 168 },
  { text: 'Your PM agent drafts a plan.', from: 150, to: 360 },
  { text: 'It shows you design options.', from: 342, to: 520 },
  { text: 'You approve it.', from: 502, to: 820 },
  { text: 'Agents build, review, and test.', from: 802, to: 1320 },
  { text: 'Review the diff. Comment on any line.', from: 1302, to: 1520 },
  { text: 'Nothing is done until you accept it.', from: 1502, to: 1700 },
] as const;

/** Mount the diff a few frames before it fades in, so the file is selected. */
export const REVIEW_PHASE_FRAME = 1320;
export const REVIEW_MOUNT_FRAME = 1335;

export const LINE_COMMENT = 'Use the existing theme hook.';

export interface Scene {
  move: Move;
  column: number;
  /** 0–1 weight of the hole reserved in each column for the flying card. */
  pads: number[];
  drawer: number;
  design: number;
  approve: number;
  review: number;
  accept: number;
  /** 0–1 of the line comment that is on screen. */
  comment: number;
  live: boolean;
  captions: { text: string; opacity: number }[];
}

export function sceneAt(frame: number): Scene {
  const move = storyMove(frame);
  const column = move.fromCol + (move.toCol - move.fromCol) * move.t;
  const pads = Array.from({ length: 8 }, () => 0);
  if (move.fromCol === move.toCol) {
    pads[move.toCol] = 1;
  } else {
    // Both columns keep a full slot while the card crosses, so it never covers another card.
    const grow = Math.min(1, move.t / 0.18);
    const shrink = Math.min(1, (1 - move.t) / 0.18);
    pads[move.fromCol] = shrink;
    pads[move.toCol] = grow;
  }

  return {
    move,
    column,
    pads,
    drawer: Math.min(ease(frame, 190, 240), 1 - ease(frame, 545, 610)),
    design: fade(frame, 330, 510, CAPTION_FADE),
    approve: fade(frame, 500, 560, 14),
    review: fade(frame, 1350, 1500, CAPTION_FADE),
    accept: fade(frame, 1510, 1600, 16),
    comment: ease(frame, 1385, 1445),
    live: appearanceColumn(move) === 3 && (move.fromCol === move.toCol || move.t > 0.8),
    captions: CAPTIONS.map((caption) => ({
      text: caption.text,
      opacity: fade(frame, caption.from, caption.to, CAPTION_FADE),
    })).filter((caption) => caption.opacity > 0.01),
  };
}
