import { QueryClientProvider } from '@tanstack/react-query';
import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { AbsoluteFill, continueRender, delayRender, useCurrentFrame } from 'remotion';
import { MemoryRouter, Route, Routes } from 'react-router-dom';
import { AppShell } from '../../../../web/src/components/AppShell';
import { ToastProvider } from '../../../../web/src/components/ToastProvider';
import { ConfirmProvider } from '../../../../web/src/components/ui/confirm-dialog';
import { SessionContext } from '../../../../web/src/features/auth/useSession';
import { ThemeProvider } from '../../../../web/src/features/theme/ThemeProvider';
import { BOARD_COLUMNS } from '../../../../web/src/features/board/columns';
import { CodeReviewPage } from '../../../../web/src/features/code/CodeReviewPage';
import type { InlineCommentDraft } from '../../../../web/src/features/code/DiffViewer';
import { DesignDialog } from '../../../../web/src/features/designs/DesignDialog';
import { AcceptTicketDialog } from '../../../../web/src/features/tickets/AcceptTicketDialog';
import { TicketDrawer } from '../../../../web/src/features/tickets/TicketDrawer';
import { ticketQueryKey } from '../../../../web/src/features/tickets/useTicket';
import logoDark from '../../../../web/public/logo-dark.webp';
import '@fontsource/roboto/400.css';
import '@fontsource/roboto/500.css';
import '@fontsource/roboto/700.css';
import './tokens.css';
import './tailwind.css';
import './stage.css';
import { createHeroClient, installHeroEnvironment } from './environment';
import { HeroBoard } from './HeroBoard';
import {
  BOARD_ID,
  COMMENT_CHANGE_KEY,
  CURSOR_ID,
  FILE_PATH,
  REPO_ID,
  STORY_ID,
  USER_ID,
  WORKTREE,
  assigneeForColumn,
  designSet,
  planCacheTicket,
  reviewCacheTicket,
  storyTicket,
  supportingTickets,
} from './fixtures';
import {
  CAPTION_TEXTS,
  LINE_COMMENT,
  REVIEW_MOUNT_FRAME,
  REVIEW_PHASE_FRAME,
  appearanceColumn,
  sceneAt,
  type CaptionPill,
} from './timeline';

installHeroEnvironment();
const client = createHeroClient();

const session = {
  user: { id: USER_ID, email: '', role: 'admin' },
  loading: false,
  desktopMode: true,
  establishSession: () => {},
  logout: async () => {},
};

function scrollingAncestor(node: HTMLElement): HTMLElement | null {
  let current = node.parentElement;
  while (current) {
    const scrolls = /(auto|scroll)/.test(getComputedStyle(current).overflowY);
    if (scrolls && current.scrollHeight > current.clientHeight + 24) return current;
    current = current.parentElement;
  }
  return null;
}

function scrollOffset(scroller: HTMLElement, focus: HTMLElement, padding: number): number {
  return scroller.scrollTop + focus.getBoundingClientRect().top - scroller.getBoundingClientRect().top - padding;
}

function HeroStage() {
  const frame = useCurrentFrame();
  const scene = sceneAt(frame);
  const phaseRef = useRef<'plan' | 'review'>('plan');
  const phase = frame >= REVIEW_PHASE_FRAME ? 'review' : 'plan';
  if (phaseRef.current !== phase) {
    phaseRef.current = phase;
    client.setQueryData(
      ticketQueryKey(STORY_ID),
      phase === 'review' ? reviewCacheTicket : planCacheTicket,
    );
  }

  const shown = appearanceColumn(scene.move);
  const status = BOARD_COLUMNS[shown]!.status;
  const assignee = assigneeForColumn(shown);
  const story = storyTicket(status, assignee, scene.live);
  const typed = LINE_COMMENT.slice(0, Math.max(1, Math.ceil(scene.comment * LINE_COMMENT.length)));
  const seedComments: InlineCommentDraft[] | undefined =
    scene.comment > 0
      ? [
          {
            changeKey: COMMENT_CHANGE_KEY,
            path: FILE_PATH,
            line: 4,
            side: 'new',
            body: typed,
          },
        ]
      : undefined;

  useLayoutEffect(() => {
    const root = document.documentElement;
    root.setAttribute('data-theme', 'dark');
    root.style.setProperty('--hero-drawer-x', `${(1 - scene.drawer) * 100}%`);
    root.style.setProperty('--hero-drawer-veil', String(scene.drawer));
    root.style.setProperty('--hero-dialog', String(Math.max(scene.design, scene.accept)));
    for (const img of document.querySelectorAll('img[alt="Coppice"]')) {
      if (img instanceof HTMLImageElement) {
        img.src = logoDark;
        img.srcset = logoDark;
      }
    }
    const pulse = scene.live ? 0.4 + 0.6 * (0.5 + 0.5 * Math.sin(frame / 9)) : 1;
    document.documentElement.style.setProperty('--hero-pulse', String(pulse));

    const approveButton = [...document.querySelectorAll('button')].find((button) =>
      (button.textContent ?? '').trim().startsWith('Approve'),
    );
    const plan = document.querySelector('[data-testid="pending-plan"]');
    if (plan instanceof HTMLElement && scene.drawer > 0.02) {
      const scroller = scrollingAncestor(plan);
      if (scroller) {
        const max = Math.max(0, scroller.scrollHeight - scroller.clientHeight);
        const clamp = (value: number) => Math.min(max, Math.max(0, value));
        const planAt = clamp(scrollOffset(scroller, plan, 36));
        const buttonAt =
          approveButton instanceof HTMLElement && scroller.contains(approveButton)
            ? clamp(scrollOffset(scroller, approveButton, 48))
            : planAt;
        scroller.scrollTop = planAt + (buttonAt - planAt) * scene.drawerScroll;
      }
    }

    const approve = [...document.querySelectorAll('button')].find((button) =>
      (button.textContent ?? '').trim().startsWith('Approve'),
    );
    if (approve instanceof HTMLElement) {
      approve.style.boxShadow =
        scene.approve > 0.04
          ? `0 0 0 ${2 + scene.approve * 4}px rgba(107, 155, 122, ${0.25 + scene.approve * 0.55})`
          : '';
    }

  });

  useEffect(() => {
    const active = document.activeElement;
    if (active instanceof HTMLElement && active !== document.body) active.blur();
  });

  return (
    <>
      <HeroBoard scene={scene} story={story} others={supportingTickets} />
      {scene.showDrawer && (
        <TicketDrawer open ticketId={STORY_ID} onClose={() => {}} />
      )}
      {scene.showDesign && (
        <DesignDialog design={designSet} scope={STORY_ID} onClose={() => {}} />
      )}
      {frame >= REVIEW_MOUNT_FRAME && (
        <div
          className="hero-review-fit"
          style={{
            position: 'fixed',
            top: 56,
            left: 224,
            right: 0,
            bottom: 0,
            zIndex: 40,
            overflow: 'hidden',
            pointerEvents: scene.review > 0.2 ? 'auto' : 'none',
            opacity: scene.review,
            transform: `translateX(${(1 - scene.review) * 64}px)`,
            background: 'var(--color-background)',
          }}
        >
          <CodeReviewPage seedInlineComments={seedComments} />
        </div>
      )}
      {scene.showAccept && (
        <AcceptTicketDialog ticketId={STORY_ID} open onClose={() => {}} />
      )}
      <HeroCaption pill={scene.caption} />
    </>
  );
}

function HeroCaption({ pill }: { pill: CaptionPill }) {
  const measureRef = useRef<HTMLDivElement>(null);
  const continued = useRef(false);
  const [widths, setWidths] = useState<Record<string, number> | null>(null);
  const [handle] = useState(() => delayRender('caption-widths'));

  useLayoutEffect(() => {
    let cancel = false;
    const measure = () => {
      if (cancel || !measureRef.current) return;
      const next: Record<string, number> = {};
      measureRef.current.querySelectorAll('[data-caption-measure]').forEach((node) => {
        const el = node as HTMLElement;
        next[el.dataset.captionMeasure ?? ''] = el.offsetWidth;
      });
      setWidths(next);
    };
    const fonts = document.fonts;
    if (!fonts) {
      measure();
      return;
    }
    fonts
      .load('600 28px Roboto')
      .then(measure)
      .catch(measure);
    return () => {
      cancel = true;
    };
  }, []);

  useLayoutEffect(() => {
    if (widths && !continued.current) {
      continued.current = true;
      continueRender(handle);
    }
  }, [handle, widths]);

  const fromW = widths?.[pill.fromText] ?? 0;
  const toW = widths?.[pill.toText] ?? fromW;
  const width = fromW + (toW - fromW) * pill.widthMix;

  return (
    <>
      <div
        ref={measureRef}
        aria-hidden
        style={{ position: 'absolute', visibility: 'hidden', height: 0, overflow: 'hidden' }}
      >
        {CAPTION_TEXTS.map((text) => (
          <span key={text} data-caption-measure={text} className="hero-caption-measure">
            {text}
          </span>
        ))}
      </div>
      {pill.pillOpacity > 0.01 && width > 0 && (
        <p
          className="hero-caption"
          style={{ opacity: pill.pillOpacity, width, transform: 'translateX(-50%)' }}
        >
          <span style={{ opacity: pill.wordOpacity }}>{pill.words}</span>
        </p>
      )}
    </>
  );
}

export function HeroTour() {
  return (
    <AbsoluteFill style={{ background: '#09090b' }}>
      <QueryClientProvider client={client}>
        <ThemeProvider>
        <SessionContext.Provider value={session}>
          <ToastProvider>
            <ConfirmProvider>
              <MemoryRouter
                initialEntries={[
                  `/boards/${BOARD_ID}?repoId=${REPO_ID}&ticketId=${STORY_ID}&worktree=${encodeURIComponent(WORKTREE)}&baseBranch=main`,
                ]}
              >
                <Routes>
                  <Route element={<AppShell />}>
                    <Route path="/boards/:boardId" element={<HeroStage />} />
                  </Route>
                </Routes>
              </MemoryRouter>
            </ConfirmProvider>
          </ToastProvider>
        </SessionContext.Provider>
        </ThemeProvider>
      </QueryClientProvider>
    </AbsoluteFill>
  );
}
