import { QueryClientProvider } from '@tanstack/react-query';
import { useLayoutEffect, useRef } from 'react';
import { AbsoluteFill, useCurrentFrame } from 'remotion';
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
import { LINE_COMMENT, sceneAt } from './timeline';

installHeroEnvironment();
const client = createHeroClient();

const session = {
  user: { id: USER_ID, email: '', role: 'admin' },
  loading: false,
  desktopMode: true,
  establishSession: () => {},
  logout: async () => {},
};

function styleByTitle(title: string, opacity: number) {
  for (const dialog of document.querySelectorAll('[role="dialog"]')) {
    if (!(dialog instanceof HTMLElement)) continue;
    if (!dialog.textContent?.includes(title)) continue;
    dialog.style.animation = 'none';
    dialog.style.opacity = String(opacity);
  }
}

function HeroStage() {
  const frame = useCurrentFrame();
  const scene = sceneAt(frame);
  const phaseRef = useRef<'plan' | 'review'>('plan');
  const phase = frame >= 1000 ? 'review' : 'plan';
  if (phaseRef.current !== phase) {
    phaseRef.current = phase;
    client.setQueryData(
      ticketQueryKey(STORY_ID),
      phase === 'review' ? reviewCacheTicket : planCacheTicket,
    );
  }

  const columnIndex = Math.max(0, Math.min(7, Math.round(scene.column)));
  const status = BOARD_COLUMNS[columnIndex]!.status;
  const moving = scene.move.fromCol !== scene.move.toCol;
  const assignee = assigneeForColumn(moving ? scene.move.toCol : scene.column);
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
    document.documentElement.setAttribute('data-theme', 'dark');
    for (const img of document.querySelectorAll('img[alt="Coppice"]')) {
      if (img instanceof HTMLImageElement) {
        img.src = logoDark;
        img.srcset = logoDark;
      }
    }
    const pulse = scene.live ? 0.4 + 0.6 * (0.5 + 0.5 * Math.sin(frame / 9)) : 1;
    document.documentElement.style.setProperty('--hero-pulse', String(pulse));

    const sheet = document.querySelector('[aria-label="Ticket detail"]');
    if (sheet instanceof HTMLElement) {
      sheet.style.animation = 'none';
      sheet.style.transform = `translateX(${(1 - scene.drawer) * 72}%)`;
    }

    const approveButton = [...document.querySelectorAll('button')].find((button) =>
      (button.textContent ?? '').trim().startsWith('Approve'),
    );
    const plan = document.querySelector('[data-testid="pending-plan"]');
    const focus = scene.approve > 0.2 && approveButton instanceof HTMLElement ? approveButton : plan;
    if (focus instanceof HTMLElement && scene.drawer > 0.85) {
      const sheet = document.querySelector('[aria-label="Ticket detail"]');
      const nodes = sheet ? [...sheet.querySelectorAll('*')] : [];
      for (const node of nodes) {
        if (!(node instanceof HTMLElement)) continue;
        if (node.scrollHeight <= node.clientHeight + 24) continue;
        const delta = focus.getBoundingClientRect().top - node.getBoundingClientRect().top;
        const target = scene.approve > 0.2 ? 48 : 36;
        if (Math.abs(delta - target) > 8) node.scrollTop += delta - target;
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

    styleByTitle('Design options', scene.design);
    styleByTitle('Accept this ticket?', scene.accept);
    const veil = Math.max(scene.drawer, scene.design, scene.accept);
    for (const node of document.querySelectorAll('[data-state="open"]')) {
      if (!(node instanceof HTMLElement)) continue;
      if (!node.className.includes('inset-0')) continue;
      node.style.animation = 'none';
      node.style.opacity = String(veil);
    }
  });

  return (
    <>
      <HeroBoard scene={scene} story={story} others={supportingTickets} />
      {scene.drawer > 0.02 && (
        <TicketDrawer open ticketId={STORY_ID} onClose={() => {}} />
      )}
      {scene.design > 0.02 && (
        <DesignDialog design={designSet} scope={STORY_ID} onClose={() => {}} />
      )}
      {frame >= 1020 && (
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
      {scene.accept > 0.02 && (
        <AcceptTicketDialog ticketId={STORY_ID} open onClose={() => {}} />
      )}
      {scene.captions.map((caption) => (
        <p
          key={caption.text}
          className="hero-caption"
          style={{ opacity: caption.opacity, transform: 'translateX(-50%)' }}
        >
          {caption.text}
        </p>
      ))}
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
