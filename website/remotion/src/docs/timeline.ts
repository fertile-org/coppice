import { Easing, interpolate } from 'remotion';

export const FPS = 30;
export const BOARD_FRAMES = 210;
export const PLAN_FRAMES = 220;
export const DIFF_FRAMES = 210;

const easeInOut = Easing.inOut(Easing.cubic);

export function ease(frame: number, start: number, end: number): number {
  if (end <= start) return frame >= end ? 1 : 0;
  return interpolate(frame, [start, end], [0, 1], {
    easing: easeInOut,
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
}

export function fade(frame: number, start: number, holdEnd: number, edge = 12): number {
  const inn = ease(frame, start, start + edge);
  const out = 1 - ease(frame, holdEnd - edge, holdEnd);
  return Math.min(inn, out);
}

/** Fade to the dark stage, hold while content swaps, then fade back in. */
export function veilSwap(frame: number, start: number, end: number, hold = 3): number {
  const mid = (start + end) / 2;
  const holdStart = mid - hold;
  const holdEnd = mid + hold;
  if (frame <= start || frame >= end) return 0;
  if (frame < holdStart) return ease(frame, start, holdStart);
  if (frame <= holdEnd) return 1;
  return 1 - ease(frame, holdEnd, end);
}

export interface BoardScene {
  column: number;
  camera: number;
  live: boolean;
  veil: number;
}

/** Hold in each column, then ease the ticket into the next one. */
const BOARD_HOPS: Array<[number, number]> = [
  [16, 28],
  [40, 52],
  [64, 76],
  [88, 100],
  [112, 124],
  [136, 148],
  [160, 172],
];

function boardColumnAt(frame: number): number {
  let column = 0;
  for (const [start, end] of BOARD_HOPS) {
    if (frame < start) return column;
    if (frame <= end) return column + ease(frame, start, end);
    column += 1;
  }
  return 7;
}

export function boardSceneAt(frame: number): BoardScene {
  const veil = veilSwap(frame, 184, BOARD_FRAMES - 1, 1);
  const resetting = frame >= 196;
  const column = resetting ? 0 : boardColumnAt(frame);
  return {
    column,
    camera: column,
    live: column > 2.6 && column < 3.6,
    veil,
  };
}

export interface PlanScene {
  drawer: number;
  design: number;
  approve: number;
  veil: number;
  showDrawer: boolean;
  showDesign: boolean;
  questions: boolean;
}

export function planSceneAt(frame: number): PlanScene {
  const openVeil = veilSwap(frame, 2, 36, 1);
  const questionVeil = veilSwap(frame, 70, 98, 1);
  const closeVeil = veilSwap(frame, 184, 218, 1);
  const design = fade(frame, 114, 152, 16);
  const showDrawer = frame >= 22 && frame < 196;
  return {
    drawer: showDrawer ? 1 : 0,
    design,
    approve: fade(frame, 154, 184, 8),
    veil: Math.max(openVeil, questionVeil, closeVeil),
    showDrawer,
    showDesign: frame >= 110 && frame <= 154,
    questions: frame < 84 || frame >= 196,
  };
}

export interface DiffScene {
  comment: number;
  accept: number;
  showAccept: boolean;
  review: number;
  drawer: number;
  veil: number;
}

export function diffSceneAt(frame: number): DiffScene {
  const commentIn = ease(frame, 18, 54);
  const commentOut = 1 - ease(frame, 62, 72);
  const toDrawer = veilSwap(frame, 74, 102, 1);
  const toReview = veilSwap(frame, 176, 208, 1);
  const drawerOn = frame >= 90 && frame < 188;
  return {
    comment: Math.min(commentIn, commentOut),
    accept: fade(frame, 118, 168, 12),
    showAccept: frame >= 116 && frame <= 170,
    review: drawerOn ? 0 : 1,
    drawer: drawerOn ? 1 : 0,
    veil: Math.max(toDrawer, toReview),
  };
}
