import { Easing, interpolate } from 'remotion';

export const FPS = 30;
/** 1.5s with the screen still, then the next move. */
const HOLD = 45;
/** Camera pans, card slides, and the drawer. */
const MOVE = 18;
/** Dialog and review-panel fades. */
const FADE = 18;
/** Drawer scroll from the plan to the Approve button. */
const SCROLL = 15;

const backlogHoldEnd = HOLD;
const planArrive = backlogHoldEnd + MOVE;
const drawerOpenEnd = planArrive + MOVE;
const planHoldEnd = drawerOpenEnd + HOLD;
const designFull = planHoldEnd + FADE;
const designHoldEnd = designFull + HOLD;
const designGone = designHoldEnd + FADE;
const scrollEnd = designGone + SCROLL;
const approveHoldEnd = scrollEnd + HOLD;
const drawerClosed = approveHoldEnd + MOVE;
/** Ready is the last full pause before the build pan. */
const READY_HOLD = 30;
/** Hops across In Progress, In Review, and In QA. */
const HOP = 12;
const DWELL = 12;

const ready = drawerClosed + MOVE;
const readyHoldEnd = ready + READY_HOLD;
const progress = readyHoldEnd + HOP;
const progressHoldEnd = progress + DWELL;
const inReviewCol = progressHoldEnd + HOP;
const inReviewHoldEnd = inReviewCol + DWELL;
const qa = inReviewHoldEnd + HOP;
const qaHoldEnd = qa + DWELL;
const waitCol = qaHoldEnd + HOP;
const waitHoldEnd = waitCol + HOLD;
const reviewFull = waitHoldEnd + FADE;
const reviewStaticEnd = reviewFull + HOLD;
const commentEnd = reviewStaticEnd + 30;
const reviewFadeStart = commentEnd + 12;
const reviewGone = reviewFadeStart + FADE;
const acceptFull = reviewGone + FADE;
const acceptHoldEnd = acceptFull + HOLD;
const acceptGone = acceptHoldEnd + FADE;
const doneArrive = acceptGone + MOVE;

/** 24.3 seconds. The build columns share one pan; other still screens stay 1.5s. */
export const HERO_FRAMES = doneArrive + HOLD;
/** Dialog and review-panel fades. Captions do not use this: their words never share the pill. */
const PANEL_FADE = FADE;
/** Words leave, the pill eases to the next width, then the next words arrive. */
const WORD_OUT = 5;
const PILL_RESIZE = 12;
const WORD_IN = 5;
const HANDOFF = WORD_OUT + PILL_RESIZE + WORD_IN;
const easeInOut = Easing.inOut(Easing.cubic);

export function ease(frame: number, start: number, end: number): number {
  if (end <= start) return frame >= end ? 1 : 0;
  return interpolate(frame, [start, end], [0, 1], {
    easing: easeInOut,
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
}

export function fade(frame: number, start: number, end: number, edge = PANEL_FADE): number {
  const inn = ease(frame, start, start + edge);
  const out = 1 - ease(frame, end - edge, end);
  return Math.min(inn, out);
}

interface Stop {
  at: number;
  col: number;
}

/**
 * Column index of the story ticket. Each move is 0.6s. The drawer finishes
 * closing while the card is still in Plan Review, then the card eases into Ready.
 */
const STOPS: Stop[] = [
  { at: 0, col: 0 },
  { at: backlogHoldEnd, col: 0 },
  { at: planArrive, col: 1 },
  { at: drawerClosed, col: 1 },
  { at: ready, col: 2 },
  { at: readyHoldEnd, col: 2 },
  { at: progress, col: 3 },
  { at: progressHoldEnd, col: 3 },
  { at: inReviewCol, col: 4 },
  { at: inReviewHoldEnd, col: 4 },
  { at: qa, col: 5 },
  { at: qaHoldEnd, col: 5 },
  { at: waitCol, col: 6 },
  { at: acceptGone, col: 6 },
  { at: doneArrive, col: 7 },
  { at: HERO_FRAMES, col: 7 },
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

export const CAPTION_TEXTS = [
  'Write a ticket.',
  'Your PM agent drafts a plan.',
  'It shows you design options.',
  'You approve it.',
  'Agents build, review, and test.',
  'Review the diff. Comment on any line.',
  'Nothing is done until you accept it.',
] as const;

/** Last frame each caption's words are fully opaque. The next handoff starts after this. */
const SOLID_TO = [backlogHoldEnd, 120, 185, 270, waitHoldEnd, commentEnd, HERO_FRAMES] as const;

function solidFrom(index: number): number {
  if (index === 0) return WORD_IN;
  return SOLID_TO[index - 1]! + HANDOFF;
}

export interface CaptionPill {
  /** The only words in the pill. Empty while it resizes between captions. */
  words: string;
  wordOpacity: number;
  fromText: string;
  toText: string;
  /** 0 is the outgoing caption's width, 1 is the incoming caption's width. */
  widthMix: number;
  pillOpacity: number;
}

export function captionPill(frame: number): CaptionPill {
  const first = CAPTION_TEXTS[0]!;
  const hold = (text: string): CaptionPill => ({
    words: text,
    wordOpacity: 1,
    fromText: text,
    toText: text,
    widthMix: 0,
    pillOpacity: 1,
  });

  if (frame < solidFrom(0)) {
    const t = ease(frame, 0, solidFrom(0));
    return { words: first, wordOpacity: t, fromText: first, toText: first, widthMix: 0, pillOpacity: t };
  }

  for (let i = 0; i < CAPTION_TEXTS.length; i++) {
    const text = CAPTION_TEXTS[i]!;
    const to = SOLID_TO[i]!;
    if (frame <= to) return hold(text);
    const next = CAPTION_TEXTS[i + 1];
    if (!next) return hold(text);
    const outEnd = to + WORD_OUT;
    const resizeEnd = outEnd + PILL_RESIZE;
    const inEnd = resizeEnd + WORD_IN;
    if (frame <= outEnd) {
      return {
        words: text,
        wordOpacity: 1 - ease(frame, to, outEnd),
        fromText: text,
        toText: next,
        widthMix: 0,
        pillOpacity: 1,
      };
    }
    if (frame <= resizeEnd) {
      return {
        words: '',
        wordOpacity: 0,
        fromText: text,
        toText: next,
        widthMix: ease(frame, outEnd, resizeEnd),
        pillOpacity: 1,
      };
    }
    if (frame < inEnd) {
      return {
        words: next,
        wordOpacity: ease(frame, resizeEnd, inEnd),
        fromText: next,
        toText: next,
        widthMix: 1,
        pillOpacity: 1,
      };
    }
  }

  return hold(CAPTION_TEXTS[CAPTION_TEXTS.length - 1]!);
}

/** Switch the cached ticket to the review copy before the diff is on screen. */
export const REVIEW_PHASE_FRAME = waitHoldEnd - 20;
/** Mount the diff while it is still invisible, so the file is selected before the fade. */
export const REVIEW_MOUNT_FRAME = waitHoldEnd - 12;

export const LINE_COMMENT = 'Use the existing theme hook.';

export interface Scene {
  move: Move;
  /** Story card position, in column units. */
  column: number;
  /** Board pan, in column units. One ease covers Ready through Wait for Human Review. */
  camera: number;
  /** 0–1 weight of the hole reserved in each column for the flying card. */
  pads: number[];
  drawer: number;
  /** Mount the drawer while it is off-screen, so the first painted frame already has its content. */
  showDrawer: boolean;
  design: number;
  showDesign: boolean;
  approve: number;
  /** 0 keeps the plan in view. 1 has eased the drawer to the Approve button. */
  drawerScroll: number;
  review: number;
  accept: number;
  showAccept: boolean;
  /** 0–1 of the line comment that is on screen. */
  comment: number;
  live: boolean;
  caption: CaptionPill;
}

export function sceneAt(frame: number): Scene {
  const move = storyMove(frame);
  const column = move.fromCol + (move.toCol - move.fromCol) * move.t;
  const camera =
    frame > readyHoldEnd && frame < waitCol ? 2 + 4 * ease(frame, readyHoldEnd, waitCol) : column;
  const pads = Array.from({ length: 8 }, () => 0);
  if (move.fromCol === move.toCol) {
    pads[move.toCol] = 1;
  } else {
    // The slot opens while the eased card is still mostly in the column it left.
    const grow = Math.min(1, move.t / 0.35);
    const shrink = Math.min(1, (1 - move.t) / 0.35);
    pads[move.fromCol] = shrink;
    pads[move.toCol] = grow;
  }

  const drawer = Math.min(ease(frame, planArrive, drawerOpenEnd), 1 - ease(frame, approveHoldEnd, drawerClosed));
  const design = fade(frame, planHoldEnd, designGone);
  const accept = fade(frame, reviewGone, acceptGone);

  return {
    move,
    column,
    camera,
    pads,
    drawer,
    showDrawer: frame >= planArrive - 8 && frame < drawerClosed + 12,
    design,
    showDesign: frame >= planHoldEnd - 15 && frame <= designGone + 8,
    approve: fade(frame, scrollEnd, approveHoldEnd, 12),
    drawerScroll: ease(frame, designGone, scrollEnd),
    review: fade(frame, waitHoldEnd, reviewGone),
    accept,
    showAccept: frame >= reviewGone - 12 && frame <= acceptGone + 8,
    comment: ease(frame, reviewStaticEnd, commentEnd),
    live: appearanceColumn(move) === 3 && (move.fromCol === move.toCol || move.t > 0.8),
    caption: captionPill(frame),
  };
}
