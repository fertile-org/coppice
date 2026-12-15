/** Frames per second of the marketing tour. */
export const FPS = 30;

/** Other still screens, then the next move. 1.5s. */
export const HOLD = Math.round(FPS * 1.5);

/**
 * Still time on In Progress, In Review, In QA, and Wait for Human Review.
 * One second. The slide into the next column is `MOVE`, not part of this hold.
 */
export const COLUMN_HOLD = Math.round(FPS * 1);

/** Camera pans, card slides, and the drawer. 0.6s. */
export const MOVE = Math.round(FPS * 0.6);

/** Dialog and review-panel fades. 0.6s. */
export const FADE = 18;

/** Drawer scroll from the plan to the Approve button. 0.5s. */
export const SCROLL = 15;

export const backlogHoldEnd = HOLD;
export const planArrive = backlogHoldEnd + MOVE;
export const drawerOpenEnd = planArrive + MOVE;
export const planHoldEnd = drawerOpenEnd + HOLD;
export const designFull = planHoldEnd + FADE;
export const designHoldEnd = designFull + HOLD;
export const designGone = designHoldEnd + FADE;
export const scrollEnd = designGone + SCROLL;
export const approveHoldEnd = scrollEnd + HOLD;
export const drawerClosed = approveHoldEnd + MOVE;
export const ready = drawerClosed + MOVE;
export const readyHoldEnd = ready + HOLD;
export const progress = readyHoldEnd + MOVE;
export const progressHoldEnd = progress + COLUMN_HOLD;
export const inReviewCol = progressHoldEnd + MOVE;
export const inReviewHoldEnd = inReviewCol + COLUMN_HOLD;
export const qa = inReviewHoldEnd + MOVE;
export const qaHoldEnd = qa + COLUMN_HOLD;
export const waitCol = qaHoldEnd + MOVE;
export const waitHoldEnd = waitCol + COLUMN_HOLD;
export const reviewFull = waitHoldEnd + FADE;
export const reviewStaticEnd = reviewFull + HOLD;
export const commentEnd = reviewStaticEnd + 30;
export const reviewFadeStart = commentEnd + 12;
export const reviewGone = reviewFadeStart + FADE;
export const acceptFull = reviewGone + FADE;
export const acceptHoldEnd = acceptFull + HOLD;
export const acceptGone = acceptHoldEnd + FADE;
export const doneArrive = acceptGone + MOVE;

/** 26.9 seconds. The four agent columns hold for 1s. Other still screens hold for 1.5s. */
export const HERO_FRAMES = doneArrive + HOLD;

/** Parked frames on the four agent columns, before the diff opens on the last one. */
export const AGENT_COLUMN_HOLDS = [
  { column: 3, from: progress, to: progressHoldEnd },
  { column: 4, from: inReviewCol, to: inReviewHoldEnd },
  { column: 5, from: qa, to: qaHoldEnd },
  { column: 6, from: waitCol, to: waitHoldEnd },
] as const;
