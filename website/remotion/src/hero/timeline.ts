import { Easing, interpolate } from 'remotion';

export const FPS = 30;
/** 46 seconds. Each caption stays long enough to read, and moves overlap the holds. */
export const HERO_FRAMES = 1380;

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
 * Column index of the story ticket. Holds are flat. Moves ease from one
 * column to the next, including the glide from Plan Review across Ready
 * into In Progress.
 */
const STOPS: Stop[] = [
  { at: 0, col: 0 },
  { at: 120, col: 0 },
  { at: 175, col: 1 },
  { at: 530, col: 1 },
  { at: 610, col: 3 },
  { at: 730, col: 3 },
  { at: 785, col: 4 },
  { at: 860, col: 4 },
  { at: 915, col: 5 },
  { at: 980, col: 5 },
  { at: 1035, col: 6 },
  { at: 1288, col: 6 },
  { at: 1348, col: 7 },
  { at: 1380, col: 7 },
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

export const CAPTIONS = [
  { text: 'Write a ticket.', from: 0, to: 130 },
  { text: 'Your PM agent drafts a plan.', from: 140, to: 310 },
  { text: 'It shows you design options.', from: 320, to: 470 },
  { text: 'You approve it.', from: 480, to: 590 },
  { text: 'Agents build, review, and test.', from: 590, to: 1000 },
  { text: 'Review the diff. Comment on any line.', from: 1010, to: 1188 },
  { text: 'Nothing is done until you accept it.', from: 1198, to: 1380 },
] as const;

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
  pads[move.fromCol] = (pads[move.fromCol] ?? 0) + (1 - move.t);
  pads[move.toCol] = (pads[move.toCol] ?? 0) + move.t;

  return {
    move,
    column,
    pads,
    drawer: Math.min(ease(frame, 168, 208), 1 - ease(frame, 500, 548)),
    design: fade(frame, 318, 468, 16),
    approve: fade(frame, 478, 545, 14),
    review: fade(frame, 1048, 1188, 16),
    accept: fade(frame, 1204, 1308, 14),
    comment: ease(frame, 1088, 1136),
    live: column > 2.55 && column < 3.55,
    captions: CAPTIONS.map((caption) => ({
      text: caption.text,
      opacity: fade(frame, caption.from, caption.to, 10),
    })).filter((caption) => caption.opacity > 0.01),
  };
}
